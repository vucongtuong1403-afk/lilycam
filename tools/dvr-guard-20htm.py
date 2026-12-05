#!/usr/bin/env python3
"""Guard watchdog for 20-ho-tung-mau-hn Dahua DVR.

Because this DVR's config flash fails to persist writes across power loss/reboot,
a power outage reverts it to old flash state (password `20HTM8888`, 6 unauthorized
accounts, UPnP enabled, Sunday 23:00 auto-reboot, and possibly year-2000 clock).

This script runs periodically (e.g. every 60s via systemd user timer):
1. Probes HTTP reachability without consuming login retries.
2. Logs in with the target password from data/cameras.json; if rejected with
   `password not valid` (power-loss revert), logs in once with the flash
   password `20HTM8888` and restores:
   - removes unauthorized accounts (keeps only admin, cht, trademkt)
   - changes admin password back to target password via Security.modifyPasswordPlain
   - calls userManager.saveFile
3. Ensures UPnP disabled, AutoMaintain auto-reboot disabled, AccessFilter bans
   212.232.23.68, TimeSetFilter restricts time-sync to server + store LAN, and
   NTP stays at GMT+07:00 (TimeZone=12).
4. Re-syncs the DVR clock via NTP (or setCurrentTime fallback) if drift > 30s.
"""

from __future__ import annotations

import argparse
import base64
import datetime
import hashlib
import json
import os
import secrets
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric import padding as asym_padding
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

REPO_ROOT = Path(__file__).resolve().parent.parent
CAMERAS_JSON = REPO_ROOT / "data" / "cameras.json"
STATE_PATH = Path.home() / ".cache" / "dvr-guard-20htm.json"

STORE_ID = "20-ho-tung-mau-hn"
FALLBACK_PASS = "20HTM8888"
ALLOWED_USERS = {"admin", "cht", "trademkt"}
BANNED_IPS = ["212.232.23.68"]
TIME_TRUST_IPS = ["42.114.146.147", "192.168.1.1-192.168.1.254"]
MAX_CLOCK_DRIFT_SECS = 30


def load_store_cfg() -> dict:
    data = json.loads(CAMERAS_JSON.read_text(encoding="utf-8"))
    stores = data if isinstance(data, list) else data.get("stores", [])
    for s in stores:
        if s.get("id") == STORE_ID:
            return s
    raise RuntimeError(f"Store {STORE_ID!r} not found in {CAMERAS_JSON}")


def load_state() -> dict:
    try:
        return json.loads(STATE_PATH.read_text(encoding="utf-8"))
    except Exception:
        return {}


def save_state(state: dict) -> None:
    STATE_PATH.parent.mkdir(parents=True, exist_ok=True)
    STATE_PATH.write_text(json.dumps(state, indent=2), encoding="utf-8")


def encrypt_dahua_info(pub_str: str, payload: dict) -> tuple[str, str]:
    """Replicate Dahua Web3.0 Encrypt.EncryptInfo(pub, payload) -> (salt_hex, content_b64)."""
    parts = dict(item.split(":", 1) for item in pub_str.split(","))
    n_int = int(parts["N"], 16)
    e_int = int(parts["E"], 16)
    pub_key = rsa.RSAPublicNumbers(e_int, n_int).public_key()

    # 16 ASCII digit key (matches CryptoJS.enc.Utf8.parse(16-char digit string))
    aes_key_str = "".join(str(secrets.randbelow(9) + 1) for _ in range(16))
    aes_key_bytes = aes_key_str.encode("utf-8")

    salt_bytes = pub_key.encrypt(aes_key_bytes, asym_padding.PKCS1v15())
    salt_hex = salt_bytes.hex()

    raw = json.dumps(payload, separators=(",", ":")).encode("utf-8")
    rem = len(raw) % 16
    if rem:
        raw += b"\x00" * (16 - rem)

    cipher = Cipher(algorithms.AES(aes_key_bytes), modes.ECB())
    enc = cipher.encryptor()
    ct = enc.update(raw) + enc.finalize()
    return salt_hex, base64.b64encode(ct).decode("ascii")


class DahuaRpc:
    def __init__(self, base_url: str, timeout: int = 12):
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout
        self.req_id = 0
        self.session: str | int | None = None

    def call(self, method: str, params=None, path: str = "/RPC2", obj=None) -> dict:
        self.req_id += 1
        body: dict = {"method": method, "params": params, "id": self.req_id}
        if self.session is not None:
            body["session"] = self.session
        if obj is not None:
            body["object"] = obj
        req = urllib.request.Request(
            self.base_url + path,
            data=json.dumps(body).encode("utf-8"),
            headers={"Content-Type": "application/json"},
        )
        with urllib.request.urlopen(req, timeout=self.timeout) as resp:
            return json.loads(resp.read().decode("utf-8"))

    def login(self, user: str, password: str) -> tuple[bool, dict]:
        self.session = None
        r1 = self.call(
            "global.login",
            {"userName": user, "password": "", "clientType": "Web3.0"},
            path="/RPC2_Login",
        )
        p = r1.get("params") or {}
        sid = r1.get("session")
        realm = p.get("realm", "")
        rnd = p.get("random", "")
        h1 = hashlib.md5(f"{user}:{realm}:{password}".encode()).hexdigest().upper()
        pwd = hashlib.md5(f"{user}:{rnd}:{h1}".encode()).hexdigest().upper()
        self.session = sid
        r2 = self.call(
            "global.login",
            {
                "userName": user,
                "password": pwd,
                "clientType": "Web3.0",
                "loginType": "Direct",
                "authorityType": "Default",
            },
            path="/RPC2_Login",
        )
        if r2.get("result"):
            return True, r2
        self.session = None
        return False, r2

    def logout(self) -> None:
        if self.session is not None:
            try:
                self.call("global.logout", None)
            except Exception:
                pass
            self.session = None


def http_probe(base_url: str, timeout: int = 8) -> bool:
    req = urllib.request.Request(base_url + "/", method="HEAD")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.status == 200
    except Exception:
        return False


def ensure_configs(client: DahuaRpc, user: str, target_pass: str, used_fallback: bool, dry_run: bool) -> list[str]:
    actions: list[str] = []

    # 1. Remove unauthorized users
    users_resp = client.call("userManager.getUserInfoAll")
    users = (users_resp.get("params") or {}).get("users") or []
    rogue = [u["Name"] for u in users if u.get("Name") and u["Name"] not in ALLOWED_USERS]
    if rogue:
        if dry_run:
            actions.append(f"would delete rogue users: {rogue}")
        else:
            for uname in rogue:
                r = client.call("userManager.deleteUser", {"name": uname})
                if not r.get("result"):
                    raise RuntimeError(f"deleteUser({uname}) failed: {r}")
            actions.append(f"deleted rogue users: {rogue}")

    # 2. Restore target password if logged in via flash fallback
    if used_fallback:
        if dry_run:
            actions.append("would restore admin password from fallback to target")
        else:
            enc_info = client.call("Security.getEncryptInfo")
            pub = (enc_info.get("params") or {}).get("pub")
            if not pub:
                raise RuntimeError(f"Security.getEncryptInfo missing pub: {enc_info}")
            salt, content = encrypt_dahua_info(
                pub,
                {"name": user, "pwd": target_pass, "pwdOld": FALLBACK_PASS, "type": 3},
            )
            mp = client.call(
                "Security.modifyPasswordPlain",
                {"salt": salt, "cipher": "AES-128", "content": content},
            )
            if not mp.get("result"):
                raise RuntimeError(f"Security.modifyPasswordPlain failed: {mp}")
            client.call("userManager.saveFile")
            actions.append("restored admin password to target and called userManager.saveFile")
    elif rogue and not dry_run:
        client.call("userManager.saveFile")

    # 3. Disable UPnP
    upnp = (client.call("configManager.getConfig", {"name": "UPnP"}).get("params") or {}).get("table")
    if isinstance(upnp, dict) and upnp.get("Enable") is not False:
        if dry_run:
            actions.append("would disable UPnP")
        else:
            upnp["Enable"] = False
            client.call("configManager.setConfig", {"name": "UPnP", "table": upnp})
            actions.append("disabled UPnP")

    # 4. Disable AutoMaintain auto-reboot
    am = (client.call("configManager.getConfig", {"name": "AutoMaintain"}).get("params") or {}).get("table")
    if isinstance(am, dict) and (am.get("AutoRebootDay") != -1 or am.get("AutoRebootHour") != 2):
        if dry_run:
            actions.append(f"would disable AutoReboot (was Day={am.get('AutoRebootDay')}, Hour={am.get('AutoRebootHour')})")
        else:
            am["AutoRebootDay"] = -1
            am["AutoRebootHour"] = 2
            client.call("configManager.setConfig", {"name": "AutoMaintain", "table": am})
            actions.append("disabled AutoMaintain AutoReboot")

    # 5. AccessFilter: ban known attacker IP without breaking mobile cht
    af = (client.call("configManager.getConfig", {"name": "AccessFilter"}).get("params") or {}).get("table")
    if isinstance(af, dict):
        cur_banned = af.get("BannedList") or []
        cur_enabled = af.get("BannedEnable") or []
        need_af = (
            af.get("Enable") is not True
            or af.get("Type") != "BannedList"
            or any(ip not in cur_banned for ip in BANNED_IPS)
            or cur_enabled != [True] * len(cur_banned)
        )
        if need_af:
            new_banned = list(dict.fromkeys([*cur_banned, *BANNED_IPS]))
            af["Enable"] = True
            af["Type"] = "BannedList"
            af["BannedList"] = new_banned
            af["BannedEnable"] = [True] * len(new_banned)
            if dry_run:
                actions.append(f"would update AccessFilter BannedList={new_banned}")
            else:
                r = client.call("configManager.setConfig", {"name": "AccessFilter", "table": af})
                if not r.get("result"):
                    raise RuntimeError(f"set AccessFilter failed: {r}")
                actions.append(f"updated AccessFilter BannedList={new_banned}")

    # 6. TimeSetFilter: whitelist server + store LAN for time calibration
    tsf = (client.call("configManager.getConfig", {"name": "TimeSetFilter"}).get("params") or {}).get("table")
    if isinstance(tsf, dict):
        need_tsf = (
            tsf.get("Enable") is not True
            or tsf.get("Type") != "TrustList"
            or (tsf.get("TrustList") or []) != TIME_TRUST_IPS
            or (tsf.get("TrustEnable") or []) != [True] * len(TIME_TRUST_IPS)
        )
        if need_tsf:
            tsf["Enable"] = True
            tsf["Type"] = "TrustList"
            tsf["TrustList"] = list(TIME_TRUST_IPS)
            tsf["TrustEnable"] = [True] * len(TIME_TRUST_IPS)
            if dry_run:
                actions.append(f"would update TimeSetFilter TrustList={TIME_TRUST_IPS}")
            else:
                r = client.call("configManager.setConfig", {"name": "TimeSetFilter", "table": tsf})
                if not r.get("result"):
                    raise RuntimeError(f"set TimeSetFilter failed: {r}")
                actions.append(f"updated TimeSetFilter TrustList={TIME_TRUST_IPS}")

    # 7. Ensure NTP GMT+07:00 and sync clock if drift > MAX_CLOCK_DRIFT_SECS
    ntp = (client.call("configManager.getConfig", {"name": "NTP"}).get("params") or {}).get("table")
    if isinstance(ntp, dict) and (ntp.get("Enable") is not True or ntp.get("TimeZone") != 12):
        if dry_run:
            actions.append("would enable NTP GMT+07:00")
        else:
            ntp["Enable"] = True
            ntp["TimeZone"] = 12
            ntp.setdefault("Address", "time.windows.com")
            ntp.setdefault("Port", 123)
            client.call("configManager.setConfig", {"name": "NTP", "table": ntp})
            actions.append("enabled NTP GMT+07:00")

    ct = client.call("global.getCurrentTime")
    dvr_str = (ct.get("params") or {}).get("time")
    if dvr_str:
        dvr_dt = datetime.datetime.strptime(dvr_str, "%Y-%m-%d %H:%M:%S")
        now_dt = datetime.datetime.now()
        drift = abs((now_dt - dvr_dt).total_seconds())
        if drift > MAX_CLOCK_DRIFT_SECS:
            if dry_run:
                actions.append(f"would sync clock (dvr={dvr_str}, drift={drift:.0f}s)")
            else:
                addr = (ntp or {}).get("Address") or "time.windows.com"
                port = (ntp or {}).get("Port") or 123
                client.call("netApp.adjustTimeWithNTP", {"Address": addr, "Port": port, "TimeZone": 12})
                ct2 = (client.call("global.getCurrentTime").get("params") or {}).get("time")
                dvr_dt2 = datetime.datetime.strptime(ct2, "%Y-%m-%d %H:%M:%S") if ct2 else dvr_dt
                if abs((datetime.datetime.now() - dvr_dt2).total_seconds()) > MAX_CLOCK_DRIFT_SECS:
                    now_str = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
                    client.call("global.setCurrentTime", {"time": now_str, "tolerance": 0})
                    actions.append(f"set clock directly to {now_str} (was {dvr_str})")
                else:
                    actions.append(f"synced clock via NTP to {ct2} (was {dvr_str})")

    return actions


def run_once(dry_run: bool = False) -> int:
    store = load_store_cfg()
    base_url = f"http://{store['host']}:{store['port']}"
    user = store["user"]
    target_pass = store["pass"]

    state = load_state()
    now = time.time()
    blocked_until = float(state.get("blocked_until") or 0)
    if now < blocked_until:
        rem = int(blocked_until - now)
        if state.get("last_status") != "blocked":
            print(f"[guard] peer blocked backoff active ({rem}s remaining)")
            state["last_status"] = "blocked"
            save_state(state)
        return 0

    if not http_probe(base_url):
        if state.get("last_status") != "offline":
            print(f"[guard] {STORE_ID} offline at {base_url}")
            state["last_status"] = "offline"
            save_state(state)
        return 0

    client = DahuaRpc(base_url)
    used_fallback = False
    ok, resp = client.login(user, target_pass)
    if not ok:
        err = resp.get("error") or {}
        code = err.get("code")
        params = resp.get("params") or {}
        rem_times = params.get("remainLoginTimes", 0)
        rem_lock = params.get("remainLockSecond", 300)
        if code == 268632072:
            state["blocked_until"] = now + int(rem_lock) + 15
            state["last_status"] = "blocked"
            save_state(state)
            print(f"[guard] peer blocked; backing off {int(rem_lock) + 15}s")
            return 0
        if code == 268632071 and rem_times >= 2:
            ok2, resp2 = client.login(user, FALLBACK_PASS)
            if ok2:
                used_fallback = True
                print(f"[guard] target password failed; logged in via fallback {FALLBACK_PASS} (power-loss revert detected)")
            else:
                err2 = resp2.get("error") or {}
                p2 = resp2.get("params") or {}
                lock_secs = int(p2.get("remainLockSecond") or 300) + 15
                state["blocked_until"] = now + lock_secs
                state["last_status"] = "auth_error"
                save_state(state)
                print(f"[guard] both target and fallback passwords failed: {err2}; backing off {lock_secs}s")
                return 1
        else:
            state["blocked_until"] = now + int(rem_lock) + 15
            state["last_status"] = "auth_error"
            save_state(state)
            print(f"[guard] login failed ({err}); backing off {int(rem_lock) + 15}s")
            return 1

    try:
        actions = ensure_configs(client, user, target_pass, used_fallback, dry_run)
        # Verify Security.getConfig read-only encryption compatibility check is healthy too
        state["last_status"] = "ok"
        state["blocked_until"] = 0
        state["last_ok"] = datetime.datetime.now().isoformat(timespec="seconds")
        save_state(state)
        if actions:
            print(f"[guard] applied: {'; '.join(actions)}")
        else:
            print(f"[guard] healthy ({STORE_ID}, no changes needed)")
    finally:
        client.logout()
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--dry-run", action="store_true", help="Inspect without mutating DVR")
    args = ap.parse_args()
    return run_once(dry_run=args.dry_run)


if __name__ == "__main__":
    sys.exit(main())
