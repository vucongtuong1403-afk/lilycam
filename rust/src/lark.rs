//! Giám sát tháng (Lark Base) + vùng cảnh báo.
use crate::App;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Zones { path: PathBuf, map: Mutex<HashMap<String, Value>> }

impl Zones {
    pub fn load(path: &Path) -> Zones {
        let map = std::fs::read_to_string(path).ok()
            .and_then(|s| serde_json::from_str::<HashMap<String, Value>>(&s).ok())
            .unwrap_or_default();
        Zones { path: path.to_path_buf(), map: Mutex::new(map) }
    }
    pub fn get(&self, store: &str, ch: u32) -> Value {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).get(&format!("{store}:{ch}")).cloned().unwrap_or(Value::Null)
    }
    pub fn put(&self, _path: &Path, store: &str, ch: u32, v: &Value) -> Value {
        let cols = v.get("cols").and_then(|x| x.as_u64()).unwrap_or(16).clamp(1, 64);
        let rows = v.get("rows").and_then(|x| x.as_u64()).unwrap_or(9).clamp(1, 64);
        let max = cols * rows;
        let mut cells: Vec<u64> = v.get("cells").and_then(|x| x.as_array()).map(|a| {
            a.iter().filter_map(|n| n.as_u64()).filter(|n| *n < max).collect()
        }).unwrap_or_default();
        cells.sort_unstable();
        cells.dedup();
        let zone = json!({ "cols": cols, "rows": rows, "cells": cells, "updatedAt": iso_local(Dt::now()) });
        self.map.lock().unwrap_or_else(|e| e.into_inner()).insert(format!("{store}:{ch}"), zone.clone());
        if let Ok(s) = serde_json::to_string_pretty(&*self.map.lock().unwrap_or_else(|e| e.into_inner())) {
            let _ = std::fs::write(&self.path, s);
        }
        zone
    }
}

#[derive(Clone, Copy)]
pub struct Dt { pub y: i32, pub m: u32, pub d: u32, pub hh: u32, pub mm: u32, pub ss: u32 }

impl Dt {
    pub fn from_secs(secs: i64) -> Dt {
        let secs = (secs + 7 * 3600) as u64;
        let days = secs / 86400;
        let rem = secs % 86400;
        let (y, m, d) = civil_from_days(days as i64);
        Dt { y, m, d, hh: (rem / 3600) as u32, mm: ((rem % 3600) / 60) as u32, ss: (rem % 60) as u32 }
    }

    pub fn now() -> Dt {
        let secs = (crate::auth::now_ms() / 1000 + 7 * 3600) as u64; // Asia/Saigon, không cần DST
        let days = secs / 86400;
        let rem = secs % 86400;
        let (y, m, d) = civil_from_days(days as i64);
        Dt { y, m, d, hh: (rem / 3600) as u32, mm: ((rem % 3600) / 60) as u32, ss: (rem % 60) as u32 }
    }
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((y + if m <= 2 { 1 } else { 0 }) as i32, m, d)
}

pub fn iso_local(d: Dt) -> String {
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", d.y, d.m, d.d, d.hh, d.mm, d.ss)
}

pub fn week_of_month(d: Dt) -> u32 {
    let days = days_from_civil(d.y, d.m, d.d);
    let weekday = ((days + 4).rem_euclid(7)) as i64; // 0 = Thứ Hai
    let monday = days - weekday;
    let thu = civil_from_days(monday + 3);
    ((thu.2 - 1) / 7) + 1
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Danh mục mặc định (dùng khi chưa kết nối được Lark) — khớp bảng Giám sát tháng.
const DEFAULT_CATEGORIES: [&str; 17] = [
    "QUY TRÌNH KIỂM TRA CHẤT LƯỢNG SẢN PHẨM", "VỆ SINH 5S", "PHIẾU NHẬP MẮT", "VPAGE",
    "TÁC PHONG LÀM VIỆC", "HÓA ĐƠN BÁN LẺ", "PHIẾU NHÁP CHUYỂN KHO",
    "HOẠT ĐỘNG MỞ/ĐÓNG CỬA HÀNG", "VẬN HÀNH KHO", "4C", "CHECK ẢNH VỆ SINH THEO CA",
    "ĐỒNG PHỤC", "BPGS TEST", "TUÂN THỦ QUY TRÌNH ĐỒNG BỘ SẢN PHẢM",
    "QUY TRÌNH ĐỒNG BỘ SẢN PHẢM", "TUÂN THỦ QUY ĐỊNH PHÒNG ĂN", "TEST",
];
/// Bảng "Danh mục trưởng bộ phận" trong base — nguồn tên cơ sở → nhóm chat + CHT.
const DEFAULT_DIR_TABLE: &str = "tbl0QTtu2Ne6UUa9";

const DEFAULT_ITEMS: [&str; 10] = [
    "BÃI ĐỂ XE", "KHO HÀNG", "THU NGÂN", "CƠ SỞ VẬT CHẤT", "KHU VỰC ĐO KHÁM",
    "KHU VỰC CẮT MẮT", "WC", "DIỆN MẠO CỬA HÀNG", "TRƯNG BÀY", "KHÔNG GIAN",
];

pub struct Lark {
    pub enabled: bool,
    cli: PathBuf,
    base_token: String,
    table_id: String,
    pub base_url: Option<String>,
    photo_field: String,
    view_for: HashMap<String, String>,
    fallback_view: Option<String>,
    chat: HashMap<String, String>,
    cht: HashMap<String, String>,
    /// store id → chat_id (nhóm chat của cơ sở trong bảng Giám sát tháng)
    chat_by_id: HashMap<String, String>,
    /// store id → open_id cửa hàng trưởng
    cht_by_id: HashMap<String, String>,
    /// chat_id → open_id người chịu trách nhiệm, học từ các dòng đã có trong bảng
    cht_by_chat: Mutex<HashMap<String, String>>,
    /// tên cơ sở (đã bỏ dấu) → chat_id, học từ bảng "Danh mục trưởng bộ phận"
    chat_by_name: Mutex<HashMap<String, String>>,
    /// tên cơ sở (đã bỏ dấu) → open_id cửa hàng trưởng, học từ cùng bảng đó
    cht_by_name: Mutex<HashMap<String, String>>,
    /// bảng danh mục (tuỳ chọn): tên cơ sở, chat_id, người chịu trách nhiệm
    dir_table: String,
    dir_at: Mutex<Option<Instant>>,
    options: Mutex<Option<(Instant, Value)>>,
    /// Trạng thái lark-cli lần kiểm tra gần nhất — để giao diện cảnh báo sớm
    /// thay vì chỉ hiện toast 2,6 giây rồi người dùng tưởng ảnh đã lên base.
    health: Mutex<Health>,
}

/// Kết quả lần gọi lark-cli gần nhất.
#[derive(Default)]
struct Health {
    checked: bool,
    ok: bool,
    msg: String,
    at: Option<Instant>,
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>()
        .to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn loose(s: &str) -> String {
    norm(s).replace(['(', ')'], " ").chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

impl Lark {
    pub fn load(data: &Path) -> Lark {
        let cfg: Value = std::fs::read_to_string(data.join("lark.json")).ok()
            .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        // Đường dẫn lark-cli: ưu tiên cấu hình, nhưng data/lark.json hay bị copy nguyên
        // đường dẫn của máy này sang container (…/bin/lark-cli) nên phải dò thêm vài chỗ.
        let mut cli = cfg.get("cli").and_then(|x| x.as_str()).map(PathBuf::from).unwrap_or_default();
        if !cli.as_os_str().is_empty() && !cli.exists() {
            let mut cands: Vec<PathBuf> = vec![PathBuf::from("/app/bin/lark-cli")];
            if let Some(root) = data.parent() { cands.push(root.join("bin/lark-cli")); }
            if let Ok(p) = std::env::var("LARK_CLI") { cands.push(PathBuf::from(p)); }
            if let Some(hit) = cands.into_iter().find(|p| p.exists()) {
                println!("[lark] không thấy {} — dùng {}", cli.display(), hit.display());
                cli = hit;
            }
        }
        let views: Value = std::fs::read_to_string(data.join("lark-views.json")).ok()
            .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        let mut view_for = HashMap::new();
        if let Some(map) = views.get("views").and_then(|v| v.as_object()) {
            for (k, v) in map { if let Some(s) = v.as_str() { view_for.insert(k.clone(), s.to_string()); } }
        }
        let fallback_view = views.get("fallback").and_then(|v| v.as_str()).map(String::from);
        let mut chat = HashMap::new();
        let mut cht = HashMap::new();
        if let Ok(raw) = std::fs::read_to_string(data.join("dm.ndjson")) {
            for line in raw.lines() {
                if let Ok(v) = serde_json::from_str::<Value>(line) {
                    let name = norm(v.get("Tên cơ sở").and_then(|x| x.as_str()).unwrap_or(""));
                    if name.is_empty() { continue; }
                    if let Some(id) = v.get("chat_id").and_then(|x| x.as_str()) {
                        chat.insert(name.clone(), id.to_string());
                    }
                    // cửa hàng trưởng: phần tử có "CHT" trong tên ở danh sách tài khoản
                    if let Some(acc) = v.get("Account đã được cấp quyền xử lý").and_then(|x| x.as_array()) {
                        for a in acc {
                            let who = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
                            if who.to_uppercase().contains("CHT") {
                                if let Some(id) = a.get("id").and_then(|x| x.as_str()) {
                                    cht.insert(name.clone(), id.to_string());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        // danh mục cơ sở đầy đủ (5S) có cht_id cho gần như mọi cơ sở — ưu tiên hơn dm.ndjson
        if let Ok(raw) = std::fs::read_to_string(data.join("stores.json")) {
            if let Ok(arr) = serde_json::from_str::<Value>(&raw) {
                if let Some(list) = arr.as_array() {
                    for s in list {
                        let ten = s.get("ten").and_then(|x| x.as_str()).unwrap_or("");
                        if ten.is_empty() { continue; }
                        let n = norm(ten);
                        if let Some(id) = s.get("cht_id").and_then(|x| x.as_str()) {
                            if !id.is_empty() {
                                cht.insert(n.clone(), id.to_string());
                                cht.insert(loose(ten), id.to_string());
                            }
                        } else if let Some(cid) = s.get("chat_id").and_then(|x| x.as_str()) {
                            if !cid.is_empty() { chat.insert(n.clone(), cid.to_string()); }
                        }
                    }
                }
            }
        }
        // Bản đồ cơ sở → nhóm chat / cửa hàng trưởng, sinh bởi  lilycam --refresh-lark
        // (khoá là id cơ sở trong cameras.json nên không phụ thuộc cách đặt tên).
        let mut chat_by_id = HashMap::new();
        let mut cht_by_id = HashMap::new();
        if let Ok(raw) = std::fs::read_to_string(data.join("lark-chats.json")) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                for (key, field) in [("chats", &mut chat_by_id), ("cht", &mut cht_by_id)] {
                    if let Some(map) = v.get(key).and_then(|x| x.as_object()) {
                        for (k, val) in map {
                            if let Some(s) = val.as_str() { if !s.is_empty() { field.insert(k.clone(), s.to_string()); } }
                        }
                    }
                }
            }
        }
        Lark {
            enabled: !cli.as_os_str().is_empty() && cli.exists(),
            cli,
            base_token: cfg.get("base_token").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            table_id: cfg.get("table_id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            base_url: cfg.get("base_url").and_then(|x| x.as_str()).map(String::from),
            photo_field: cfg.get("photo_field").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            view_for, fallback_view, chat, cht, chat_by_id, cht_by_id,
            cht_by_chat: Mutex::new(HashMap::new()),
            chat_by_name: Mutex::new(HashMap::new()),
            cht_by_name: Mutex::new(HashMap::new()),
            dir_table: cfg.get("dir_table").and_then(|x| x.as_str()).unwrap_or(DEFAULT_DIR_TABLE).to_string(),
            dir_at: Mutex::new(None),
            options: Mutex::new(None),
            health: Mutex::new(Health::default()),
        }
    }

    /// Ghi lại kết quả gọi lark-cli để giao diện hiện cảnh báo thay vì im lặng.
    pub fn note_health(&self, ok: bool, msg: &str) {
        if let Ok(mut h) = self.health.lock() {
            h.checked = true;
            h.ok = ok;
            h.msg = msg.to_string();
            h.at = Some(Instant::now());
        }
    }

    /// Trạng thái gửi ảnh: đã kiểm tra chưa, lark-cli có dùng được không, vì sao.
    pub fn health(&self) -> Value {
        let h = self.health.lock().unwrap_or_else(|e| e.into_inner());
        json!({
            "checked": h.checked,
            "ok": h.ok,
            "message": h.msg,
            "ageSec": h.at.map(|t| t.elapsed().as_secs()).unwrap_or(0),
        })
    }

    /// Hỏi lark-cli xem còn đăng nhập được không (rẻ: 1 record).
    pub async fn check(&self) -> bool {
        if !self.enabled {
            self.note_health(false, "chưa cấu hình lark-cli");
            return false;
        }
        let v = self.run(vec!["base".into(), "+record-list".into(), "--base-token".into(), self.base_token.clone(),
            "--table-id".into(), self.table_id.clone(), "--limit".into(), "1".into(), "--format".into(), "json".into(),
            "--as".into(), "user".into()], Duration::from_secs(60)).await;
        match v {
            Ok(v) if v.get("ok").and_then(|x| x.as_bool()) == Some(true) => {
                self.note_health(true, "");
                true
            }
            Ok(v) => {
                let msg = v.get("error").and_then(|e| e.get("message").or_else(|| e.get("subtype")))
                    .and_then(|m| m.as_str()).unwrap_or("không rõ").to_string();
                println!("[lark] ⚠ lark-cli chưa đăng nhập ({msg}) — ảnh sẽ KHÔNG lên Giám sát tháng");
                self.note_health(false, &msg);
                false
            }
            Err(e) => {
                println!("[lark] ⚠ lark-cli lỗi: {e} — ảnh sẽ KHÔNG lên Giám sát tháng");
                self.note_health(false, &e);
                false
            }
        }
    }

    pub fn chat_count(&self) -> usize {
        let learned = self.chat_by_name.lock().map(|m| m.len() / 2).unwrap_or(0);
        self.chat_by_id.len().max(self.chat.len()).max(learned)
    }

    /// Nhóm chat của cơ sở: ưu tiên bản đồ theo id (lark-chats.json), rồi danh mục
    /// trưởng bộ phận trên Lark, cuối cùng là dm.ndjson/stores.json.
    pub fn chat_of(&self, store_id: &str, name: &str) -> Option<String> {
        self.chat_by_id.get(store_id).cloned()
            .or_else(|| self.chat_by_name.lock().ok().and_then(|m|
                m.get(&norm(name)).cloned().or_else(|| m.get(&loose(name)).cloned())))
            .or_else(|| self.chat.get(&norm(name)).cloned())
            .or_else(|| self.chat.get(&loose(name)).cloned())
    }

    /// Open ID của cửa hàng trưởng: ưu tiên bản đồ theo id, rồi danh mục trưởng bộ phận
    /// trên Lark, rồi dm.ndjson/stores.json, cuối cùng là học từ các dòng đã có trong bảng.
    pub async fn cht_of(&self, store_id: &str, name: &str) -> Option<String> {
        if let Some(id) = self.cht_by_id.get(store_id).cloned() {
            return Some(id);
        }
        if let Some(id) = self.cht.get(&norm(name)).cloned().or_else(|| self.cht.get(&loose(name)).cloned()) {
            return Some(id);
        }
        self.learn_cht().await;
        if let Some(id) = self.cht_by_name.lock().ok().and_then(|m|
            m.get(&norm(name)).cloned().or_else(|| m.get(&loose(name)).cloned()))
        {
            return Some(id);
        }
        let chat = self.chat_of(store_id, name)?;
        self.cht_by_chat.lock().ok()?.get(&chat).cloned()
    }

    /// Nạp sẵn danh mục (gọi lúc khởi động để lần chụp ảnh đầu tiên không phải chờ).
    pub async fn warm(&self) {
        if !self.enabled { return; }
        // kiểm tra sớm: lark-cli có đăng nhập được không (container chạy uid 1000
        // nên rất dễ mất ~/.lark-cli → chụp ảnh sẽ không lên base mà không báo gì)
        self.check().await;
        self.learn_cht().await;
    }

    /// Học bảng "Danh mục trưởng bộ phận": tên cơ sở → nhóm chat và người chịu trách nhiệm.
    /// Bảng này là nguồn đúng nhất vì nó có cả cột chat_id lẫn tài khoản cửa hàng trưởng,
    /// nên cơ sở mới thêm (như 25 Xuân La) cũng gửi ảnh được mà không phải sửa data/.
    async fn learn_cht(&self) {
        {
            let at = self.dir_at.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = *at { if t.elapsed() < Duration::from_secs(3600) { return; } }
        }
        let v = self.run(vec!["base".into(), "+record-list".into(), "--base-token".into(), self.base_token.clone(),
            "--table-id".into(), self.dir_table.clone(), "--limit".into(), "200".into(), "--format".into(), "json".into()],
            Duration::from_secs(90)).await;
        if let Ok(v) = v {
            if let (Some(ids), Some(rows)) = (
                // cột theo tên field; "fields" là danh sách tên, "field_id_list" là id
                v.pointer("/data/fields").and_then(|x| x.as_array())
                    .or_else(|| v.pointer("/data/field_id_list").and_then(|x| x.as_array())),
                v.pointer("/data/data").and_then(|x| x.as_array()),
            ) {
                let names: Vec<String> = ids.iter().filter_map(|x| x.as_str()).map(String::from).collect();
                let col = |n: &str| names.iter().position(|x| x == n);
                let (i_name, i_chat, i_owner) =
                    (col("Tên cơ sở"), col("chat_id"), col("Account đã được cấp quyền xử lý"));
                let mut by_name = HashMap::new();
                let mut owner_by_name = HashMap::new();
                let mut owner_by_chat = HashMap::new();
                for row in rows {
                    let name = i_name.and_then(|i| row.get(i)).and_then(|x| x.as_str()).unwrap_or("");
                    if name.is_empty() || name == "null" { continue; }
                    let chat = i_chat.and_then(|i| row.get(i)).and_then(|x| x.as_str()).unwrap_or("");
                    if chat.is_empty() { continue; }
                    by_name.insert(norm(name), chat.to_string());
                    by_name.insert(loose(name), chat.to_string());
                    // ưu tiên tài khoản có chữ "CHT" (cửa hàng trưởng), bỏ qua GSMB/GSMN/HCNS.
                    // Cơ sở chưa khai cửa hàng trưởng thì lấy tài khoản đầu tiên được cấp
                    // quyền xử lý, để ảnh gửi lên vẫn có người chịu trách nhiệm.
                    let accounts: Vec<(&str, bool)> = i_owner.and_then(|i| row.get(i)).and_then(|x| x.as_array())
                        .map(|acc| acc.iter().filter_map(|a| {
                            let id = a.get("id").and_then(|x| x.as_str())?;
                            let who = a.get("name").and_then(|x| x.as_str()).unwrap_or("").to_uppercase();
                            let is_cht = who.split(|c: char| !c.is_alphanumeric()).any(|w| w == "CHT");
                            Some((id, is_cht))
                        }).collect()).unwrap_or_default();
                    let owner = accounts.iter().find(|(_, cht)| *cht).or_else(|| accounts.first());
                    if let Some((o, is_cht)) = owner {
                        owner_by_chat.entry(chat.to_string()).or_insert(o.to_string());
                        if *is_cht {
                            owner_by_name.insert(norm(name), o.to_string());
                            owner_by_name.insert(loose(name), o.to_string());
                        }
                    }
                }
                let (n_chat, n_cht) = (by_name.len(), owner_by_name.len());
                if let Ok(mut m) = self.chat_by_name.lock() { *m = by_name; }
                if let Ok(mut m) = self.cht_by_name.lock() { *m = owner_by_name; }
                if let Ok(mut m) = self.cht_by_chat.lock() { *m = owner_by_chat; }
                println!("[lark] danh mục {} — {} tên cơ sở có nhóm chat, {} có cửa hàng trưởng", self.dir_table, n_chat / 2, n_cht / 2);
            }
        }
        if let Ok(mut at) = self.dir_at.lock() { *at = Some(Instant::now()); }
    }

    pub fn view_of(&self, store: &str) -> Option<String> {
        self.view_for.get(store).cloned().or_else(|| self.fallback_view.clone())
    }

    async fn run(&self, args: Vec<String>, timeout: Duration) -> Result<Value, String> {
        let mut cmd = tokio::process::Command::new(&self.cli);
        cmd.args(&args).env("XDG_RUNTIME_DIR", "/run/user/1000")
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let fut = cmd.output();
        let out = tokio::time::timeout(timeout, fut).await.map_err(|_| "lark-cli quá thời gian chờ".to_string())?
            .map_err(|e| e.to_string())?;
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        for text in [stdout, stderr] {
            let t = text.trim();
            if t.starts_with('{') {
                if let Ok(v) = serde_json::from_str::<Value>(t) { return Ok(v); }
            }
        }
        Err("lark-cli không trả JSON".to_string())
    }

    pub async fn options(&self) -> Value {
        if let Ok(m) = self.options.lock() {
            if let Some((t, v)) = &*m { if t.elapsed() < Duration::from_secs(3600) { return v.clone(); } }
        }
        let v = self.run(vec!["base".into(), "+field-list".into(), "--base-token".into(), self.base_token.clone(),
            "--table-id".into(), self.table_id.clone(), "--format".into(), "json".into()], Duration::from_secs(60)).await;
        let mut cats = Vec::new();
        let mut items = Vec::new();
        if let Ok(v) = &v {
            if let Some(fields) = v.get("data").and_then(|d| d.get("fields")).and_then(|f| f.as_array()) {
                for f in fields {
                    let name = f.get("name").and_then(|x| x.as_str()).unwrap_or("");
                    let opts: Vec<String> = f.get("options").and_then(|o| o.as_array())
                        .map(|a| a.iter().filter_map(|o| o.get("name").and_then(|n| n.as_str()).map(String::from)).collect())
                        .unwrap_or_default();
                    if name == "DANH MỤC SỰ CỐ" { cats = opts.clone(); }
                    if name == "HẠNG MỤC 5S" { items = opts; }
                }
            }
        }
        // Không lấy được từ Lark (máy mới chưa cấu hình base / chưa đăng nhập lark-cli)
        // → dùng danh mục mặc định để hộp thoại vẫn chọn được
        let mut cats = cats;
        let mut items = items;
        if cats.is_empty() {
            cats = DEFAULT_CATEGORIES.iter().map(|s| s.to_string()).collect();
        }
        if items.is_empty() {
            items = DEFAULT_ITEMS.iter().map(|s| s.to_string()).collect();
        }
        cats.dedup();
        let out = json!({ "categories": cats, "items": items });
        if let Ok(mut m) = self.options.lock() { *m = Some((Instant::now(), out.clone())); }
        out
    }

    pub async fn capture(&self, app: &App, body: &str) -> Value {
        let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let store_id = v.get("store").and_then(|x| x.as_str()).unwrap_or("");
        let ch = v.get("ch").and_then(|x| x.as_u64()).unwrap_or(0);
        let img = v.get("image").and_then(|x| x.as_str()).unwrap_or("");
        let store = match app.store(store_id) { Some(s) => s.clone(), None => return json!({ "error": "Không có cơ sở này" }) };
        if !(1..=64).contains(&ch) { return json!({ "ok": false, "error": "Kênh không hợp lệ" }); }
        // Một lần ghi nhận có thể kèm nhiều góc chụp (images). Không gửi images thì
        // dùng ảnh đơn như trước — client cũ vẫn chạy được.
        let mut shots: Vec<(u64, Vec<u8>)> = Vec::new();
        if let Some(list) = v.get("images").and_then(|x| x.as_array()) {
            for it in list {
                let c = it.get("ch").and_then(|x| x.as_u64()).unwrap_or(ch);
                let s = it.get("image").and_then(|x| x.as_str()).unwrap_or("");
                let b64 = s.split_once("base64,").map(|(_, b)| b).unwrap_or("");
                let buf = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64).unwrap_or_default();
                if buf.len() >= 1024 && (1..=64).contains(&c) { shots.push((c, buf)); }
            }
        }
        if shots.is_empty() {
            let b64 = img.split_once("base64,").map(|(_, b)| b).unwrap_or("");
            let buf = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64).unwrap_or_default();
            if buf.len() < 1024 { return json!({ "ok": false, "error": "Ảnh không hợp lệ (chỉ nhận JPEG)" }); }
            shots.push((ch, buf));
        }
        let now = Dt::now();
        let day = format!("{:04}-{:02}-{:02}", now.y, now.m, now.d);
        let dir = app.data.join("captures").join(&day);
        let _ = std::fs::create_dir_all(&dir);
        let slug = store.id.replace(|c: char| !c.is_alphanumeric() && c != '-', "_");
        let mut files: Vec<std::path::PathBuf> = Vec::new();
        for (i, (c, buf)) in shots.iter().enumerate() {
            // nhiều góc chụp cùng giây thì thêm hậu tố -2, -3… để không ghi đè
            let suffix = if i == 0 { String::new() } else { format!("-{}", i + 1) };
            let name = format!("{}-cam{}-{:02}{:02}{:02}{}.jpg", slug, c, now.hh, now.mm, now.ss, suffix);
            let file = dir.join(&name);
            match std::fs::write(&file, buf) {
                Ok(_) => files.push(file),
                Err(_) => return json!({ "ok": false, "error": "Không lưu được ảnh" }),
            }
        }
        let name = files.first().map(|f| f.file_name().unwrap_or_default().to_string_lossy().to_string()).unwrap_or_default();

        let week = week_of_month(now);
        let mut fields = serde_json::Map::new();
        fields.insert("TUẦN".into(), json!([format!("Tuần {week}")]));
        fields.insert("THỜI GIAN GHI NHẬN".into(), json!(iso_local(now)));
        // nạp danh mục trưởng bộ phận trước để cơ sở mới (chưa có trong data/) vẫn tìm được nhóm chat
        self.learn_cht().await;
        match self.chat_of(&store.id, &store.name) {
            Some(chat) => { fields.insert("CƠ SỞ".into(), json!([{ "id": chat }])); }
            // thiếu nhóm chat thì bỏ trống cột CƠ SỞ chứ không chặn ảnh — nhưng ghi log để bổ sung
            None => println!("[capture] chưa có nhóm chat cho {} · {}", store.id, store.name),
        }
        // chỉ tự gắn cửa hàng trưởng khi danh mục là lỗi 5S hoặc 4C
        let cat = v.get("category").and_then(|x| x.as_str()).unwrap_or("").trim().to_uppercase();
        let is_5s_or_4c = cat.contains("5S") || cat == "4C";
        // lỗi KHÁC 5S/4C: nhắc trưởng bộ phận ghi tên người chịu trách nhiệm vào nhận xét GSV
        if !is_5s_or_4c {
            fields.insert("NHẬN XÉT CỦA GIÁM SÁT VIÊN".into(),
                json!("Trưởng bộ phận note tên người chịu trách nhiệm"));
        }
        let mut cht_hit = None;
        if is_5s_or_4c {
            if let Some(cht) = self.cht_of(&store.id, &store.name).await {
                cht_hit = Some(cht.clone());
                fields.insert("NGƯỜI CHỊU TRÁCH NHIỆM".into(), json!([{ "id": cht }]));
            }
        }
        println!("[capture] {} · {} · cat='{}' · cht={:?}", store.id, store.name, cat,
            cht_hit.as_deref().map(|c| &c[..c.len().min(12)]));
        if let Some(d) = v.get("desc").and_then(|x| x.as_str()) { if !d.is_empty() { fields.insert("MÔ TẢ SỰ CỐ".into(), json!(d)); } }
        if let Some(c) = v.get("category").and_then(|x| x.as_str()) { if !c.is_empty() { fields.insert("DANH MỤC SỰ CỐ".into(), json!([c])); } }
        if let Some(i) = v.get("item").and_then(|x| x.as_str()) { if !i.is_empty() { fields.insert("HẠNG MỤC 5S".into(), json!([i])); } }
        // người dùng tự bấm "Gửi sự cố"/tích "Đã gửi sự cố" — web không đụng vào

        let payload = json!({ "create_records": [fields] }).to_string();
        let tmp = std::env::temp_dir().join(format!("lilycam-lark-{}.json", std::process::id()));
        let _ = std::fs::write(&tmp, payload);
        let res = self.run(vec!["base".into(), "+record-batch-create".into(), "--base-token".into(), self.base_token.clone(),
            "--table-id".into(), self.table_id.clone(), "--json".into(), format!("@{}", tmp.display()), "--as".into(), "user".into()],
            Duration::from_secs(90)).await;
        let _ = std::fs::remove_file(&tmp);
        if let Err(e) = &res {
            println!("[capture] lark-cli lỗi: {e}");
            self.note_health(false, e);
        } else if let Ok(v) = &res {
            if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
                self.note_health(true, "");
            }
        }
        let record_id = res.as_ref().ok()
            .and_then(|v| v.get("data")).and_then(|d| d.get("record_id_list")).and_then(|l| l.as_array())
            .and_then(|l| l.first()).and_then(|x| x.as_str()).map(String::from);
        if record_id.is_none() {
            println!("[capture] không tạo được record: {}", res.as_ref().map(|v| v.to_string()).unwrap_or_default());
        }
        let record_id = match record_id {
            Some(r) => r,
            None => {
                // đưa lý do thật về giao diện để người dùng biết vì sao ảnh không lên base
                let why = res.as_ref().ok()
                    .and_then(|v| v.get("error"))
                    .and_then(|e| e.get("message").or_else(|| e.get("subtype")).and_then(|m| m.as_str()))
                    .unwrap_or("lark-cli không trả về record id");
                println!("[capture] chưa gửi được Lark: {why}");
                self.note_health(false, why);
                return json!({ "ok": true, "saved": format!("{day}/{name}"), "week": week, "recordId": null,
                    "url": self.base_url.clone().map(|b| format!("{b}?table={}", self.table_id)),
                    "warning": format!("Chưa gửi được lên Lark ({why})") });
            }
        };
        // Đính nhiều góc chụp trong MỘT lần upload: lark-cli nhận --file lặp lại và
        // gộp hết vào cùng ô "HÌNH ẢNH SỰ CỐ".
        let mut up = vec!["base".to_string(), "+record-upload-attachment".to_string(),
            "--base-token".to_string(), self.base_token.clone(),
            "--table-id".to_string(), self.table_id.clone(), "--record-id".to_string(), record_id.clone(),
            "--field-id".to_string(), self.photo_field.clone()];
        for f in &files { up.push("--file".to_string()); up.push(f.to_string_lossy().to_string()); }
        up.push("--as".to_string());
        up.push("user".to_string());
        let _ = self.run(up, Duration::from_secs(120 * files.len().max(1) as u64)).await;
        let url = self.base_url.as_ref().map(|b| match self.view_of(&store.id) {
            Some(v) => format!("{b}?table={}&view={v}", self.table_id),
            None => format!("{b}?table={}", self.table_id),
        });
        json!({ "ok": true, "saved": format!("{day}/{name}"), "week": week, "recordId": record_id, "url": url, "warning": Value::Null })
    }
}
