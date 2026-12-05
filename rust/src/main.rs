//! LilyCam — bản Rust. Cổng từ server.js (Node) sang axum + tokio.
//! Hành vi API giữ nguyên; xem PORTING.md để biết phần nào đã port.
mod auth;
mod dahua;
mod hls;
mod lark;
mod netsdk;

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Router,
};
use serde_json::{json, Value};
use std::{collections::HashMap, net::SocketAddr, path::PathBuf, sync::Arc};

use auth::Users;
use hls::Hls;

#[derive(Clone, Debug)]
pub struct Store {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub pass: String,
    pub cameras: u32,
    pub plan: Option<String>,
    pub verified: bool,
    pub note: Option<String>,
    pub channels: Option<Vec<u32>>,
    pub allowed_users: Option<Vec<String>>,
    /// Cổng RTSP (mặc định 554; một số đầu ghi dùng 3776/10554…).
    pub rtsp_port: u16,
    /// Cổng NetSDK dùng cho xem lại/cắt clip (mặc định 37777, KHÔNG phải cổng web).
    pub sdk_port: u16,
}

pub struct App {
    pub root: PathBuf,
    pub data: PathBuf,
    pub public: PathBuf,
    pub ffmpeg: PathBuf,
    pub stores: Vec<Store>,
    pub by_id: HashMap<String, Store>,
    /// Đọc/ghi được lúc chạy để đổi mật khẩu không cần khởi động lại.
    pub users: std::sync::RwLock<Users>,
    pub secret: Vec<u8>,
    pub hls: Arc<Hls>,
    pub snap: dahua::SnapCache,
    pub zones: lark::Zones,
    pub lark: lark::Lark,
    pub zones_path: PathBuf,
    pub codes: std::sync::Mutex<HashMap<String, Option<String>>>,
    /// Đếm số lần đăng nhập sai theo tài khoản (8 lần / 10 phút, như bản Node).
    pub login_attempts: std::sync::Mutex<HashMap<String, (u32, i64)>>,
    /// Bản ghi đã sửa qua hộp thoại "Sửa thông tin kết nối" (đè lên cameras.json trong RAM).
    pub overrides: std::sync::Mutex<HashMap<String, Store>>,
    /// Kết quả dò sức khỏe camera (nền 10 phút/lần).
    pub cam_health: std::sync::Mutex<Value>,
}

static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn uptime_secs() -> u64 {
    START.get_or_init(std::time::Instant::now).elapsed().as_secs()
}

/// Gọi ngay khi khởi động: nếu chỉ khởi tạo ở lần đọc /api/stats đầu tiên thì
/// uptimeSec luôn tính từ lúc có người mở trang, không phải từ lúc chạy.
fn mark_start() { START.get_or_init(std::time::Instant::now); }

/// Chờ Ctrl+C hoặc SIGTERM (systemd stop) để dọn phiên trước khi thoát.
async fn shutdown_signal() {
    use tokio::signal::unix::{signal, SignalKind};
    let mut term = signal(SignalKind::terminate()).expect("sigterm");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
}

fn read_json(path: &std::path::Path) -> Option<Value> {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok())
}

fn load_stores(path: &std::path::Path) -> Vec<Store> {
    let v = match read_json(path) { Some(v) => v, None => return Vec::new() };
    v.get("stores").and_then(|s| s.as_array()).map(|arr| {
        arr.iter().filter_map(|s| {
            Some(Store {
                id: s.get("id")?.as_str()?.to_string(),
                name: s.get("name")?.as_str().unwrap_or("").to_string(),
                unit: s.get("unit").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                host: s.get("host").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                port: s.get("port").and_then(|x| x.as_u64()).unwrap_or(80) as u16,
                user: s.get("user").and_then(|x| x.as_str()).unwrap_or("admin").to_string(),
                pass: s.get("pass").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                cameras: s.get("cameras").and_then(|x| x.as_u64()).unwrap_or(1) as u32,
                plan: s.get("plan").and_then(|x| x.as_str()).map(String::from),
                verified: s.get("verified").and_then(|x| x.as_bool()).unwrap_or(false),
                note: s.get("note").and_then(|x| x.as_str()).map(String::from),
                channels: s.get("activeChannels").and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|n| n.as_u64()).map(|n| n as u32).collect()),
                allowed_users: None,
                rtsp_port: s.get("rtspPort").and_then(|x| x.as_u64()).map(|n| n as u16).unwrap_or(554),
                sdk_port: s.get("sdkPort").and_then(|x| x.as_u64()).map(|n| n as u16).unwrap_or(37777),
            })
        }).collect()
    }).unwrap_or_default()
}

/// Đặt/đổi mật khẩu quản trị:  lilycam --set-password admin MatKhauMoi
fn set_password(data: &std::path::Path, user: &str, pass: &str) -> std::io::Result<()> {
    let path = data.join("users.json");
    let mut doc: Value = std::fs::read_to_string(&path).ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({ "users": [] }));
    let salt = format!("{:016x}{:016x}", rand::random::<u64>(), rand::random::<u64>());
    let params = scrypt::Params::new(14, 8, 1, 64).expect("scrypt params");
    let mut out = [0u8; 64];
    scrypt::scrypt(pass.as_bytes(), salt.as_bytes(), &params, &mut out).expect("scrypt");
    let hash: String = out.iter().map(|b| format!("{b:02x}")).collect();
    let users = doc.get_mut("users").and_then(|u| u.as_array_mut()).expect("users");
    // Đổi mật khẩu KHÔNG được xoá phạm vi xem (allowed) hay ngày tạo của tài khoản:
    // trước đây bản ghi bị thay bằng object mới nên linhcns/giangketoan mất giới hạn
    // và nhìn thấy toàn bộ 38 cơ sở sau mỗi lần đổi mật khẩu.
    let now_iso = crate::lark::iso_local(crate::lark::Dt::now());
    if let Some(existing) = users.iter_mut().find(|u| {
        u.get("username").and_then(|x| x.as_str()).map(|x| x.eq_ignore_ascii_case(user)).unwrap_or(false)
    }) {
        if let Some(o) = existing.as_object_mut() {
            o.insert("salt".into(), json!(salt));
            o.insert("hash".into(), json!(hash));
            o.entry("createdAt".to_string()).or_insert_with(|| json!(now_iso));
            o.insert("updatedAt".into(), json!(now_iso));
        }
    } else {
        users.push(json!({ "username": user, "salt": salt, "hash": hash, "createdAt": now_iso }));
    }
    std::fs::write(&path, serde_json::to_string_pretty(&doc).unwrap_or_default())?;
    println!("Đã đặt mật khẩu cho '{user}' trong {}", path.display());
    Ok(())
}

#[tokio::main]
async fn main() {
    mark_start();
    let root = std::env::var("LILYCAM_ROOT").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    let root = std::fs::canonicalize(&root).unwrap_or(root);
    let data = root.join("data");
    let public = root.join("public");
    // lark-cli đọc/ghi trạng thái đăng nhập ở $HOME/.lark-cli và $HOME/.local/share/lark-cli.
    // Docker đặt HOME=/app/data/lark-home (state riêng, không chung với project khác);
    // tạo sẵn thư mục để lần đăng nhập đầu tiên trên máy mới không lỗi "permission denied".
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for d in [home.join(".lark-cli"), home.join(".local").join("share").join("lark-cli")] {
            let _ = std::fs::create_dir_all(&d);
        }
    }

    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 2 && (args[1] == "--set-password" || args[1] == "--reset-password") {
        let user = if args.len() >= 3 { args[2].clone() } else { "admin".to_string() };
        let pass = if args[1] == "--reset-password" || args.len() < 4 {
            format!("Lily@{:08x}", rand::random::<u32>())
        } else {
            args[3].clone()
        };
        match set_password(&data, &user, &pass) {
            Ok(_) => {
                println!("  user: {user}");
                println!("  pass: {pass}");
            }
            Err(e) => eprintln!("Lỗi: {e}"),
        }
        return;
    }
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8790);
    let host: String = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into());

    let stores = load_stores(&data.join("cameras.json"));
    let by_id = stores.iter().map(|s| (s.id.clone(), s.clone())).collect();
    let users = {
        let mut u = Users::load(&data.join("users.json"));
        if u.list.is_empty() {
            // cài mới: tự tạo admin để không bị "không đăng nhập được"
            let pass = format!("Lily@{:08x}", rand::random::<u32>());
            if set_password(&data, "admin", &pass).is_ok() {
                println!("  Chưa có tài khoản — đã tạo 'admin', mật khẩu: {pass}");
                println!("  (đổi: ./lilycam --set-password admin MatKhauMoi)");
            }
            u = Users::load(&data.join("users.json"));
        }
        u
    };
    let secret = std::fs::read(data.join(".session-secret")).unwrap_or_else(|_| {
        let s: Vec<u8> = (0..48).map(|_| rand::random::<u8>()).collect();
        let path = data.join(".session-secret");
        let _ = std::fs::write(&path, &s);
        // chỉ chủ sở hữu đọc được
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        s
    });

    let ffmpeg = std::env::var("FFMPEG").map(PathBuf::from).unwrap_or_else(|_| root.join("bin/ffmpeg"));
    let helper = std::env::var("DAHUA_PB").map(PathBuf::from).unwrap_or_else(|_| root.join("bin/dahua-pb"));
    let sdk_lib = root.join("sdk/lib");
    let hls = Arc::new(Hls::new(ffmpeg.clone(), helper, sdk_lib, data.join("hls"), data.join("codecs.json")));
    let snap = dahua::SnapCache::new();
    let zones_path = data.join("zones.json");
    let zones = lark::Zones::load(&zones_path);
    let lark = lark::Lark::load(&data);

    let app = Arc::new(App { root, data, public, ffmpeg, stores, by_id, users: std::sync::RwLock::new(users), secret, hls, snap, zones, lark, zones_path, codes: Default::default(), login_attempts: Default::default(), overrides: Default::default(), cam_health: Default::default() });

    spawn_health(app.clone());
    {
        // Nạp sẵn danh mục trưởng bộ phận rồi kiểm tra xem cơ sở nào chưa gửi ảnh được,
        // để log lúc khởi động đã thấy ngay thay vì phải chờ người dùng bấm chụp.
        let app = app.clone();
        tokio::spawn(async move {
            app.lark.warm().await;
            if !app.lark.enabled { return; }
            let (mut ok, mut miss) = (0, Vec::new());
            for s in app.stores.iter() {
                if app.lark.chat_of(&s.id, &s.name).is_some() { ok += 1; }
                else { miss.push(format!("{} · {}", s.id, s.name)); }
            }
            println!("[lark] nhóm chat: {ok}/{} cơ sở", app.stores.len());
            if !miss.is_empty() { println!("[lark] chưa có nhóm chat: {}", miss.join(" | ")); }
        });
    }
    spawn_thermal(app.clone());
    spawn_reaper(app.clone());
    {
        // lark-cli có thể mất token bất cứ lúc nào (keychain/uid, token hết hạn) →
        // kiểm tra định kỳ để banner cảnh báo trên giao diện đúng, không im lặng.
        let app = app.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(900)).await;
                let _ = app.lark.check().await;
            }
        });
    }
    let router = Router::new()
        .route("/api/health", get(api_health))
        .route("/api/login", post(api_login))
        .route("/api/logout", post(api_logout))
        .route("/api/session", get(api_session))
        .route("/api/password", post(api_password))
        .route("/api/stores", get(api_stores))
        .route("/api/stats", get(api_stats))
        .route("/api/clip", get(api_clip))
        .route("/api/snap/{store}/{ch}", get(api_snap))
        .route("/api/meta/{store}/{ch}", get(api_meta))
        .route("/api/stream/{store}/{ch}", get(api_stream))
        .route("/api/ptz/{store}/{ch}", post(api_ptz))
        .route("/api/storecfg/{store}", get(api_storecfg))
        .route("/api/stores/{store}", put(api_store_put))
        .route("/api/stores", post(api_store_new))
        .route("/api/cameras/health", get(api_cam_health))
        .route("/api/cameras/health/{store}", get(api_cam_health_one))
        .route("/api/warm/{store}/{ch}", post(api_warm))
        .route("/api/release/{store}", post(api_release))
        .route("/api/sleep/{store}", post(api_sleep))
        .route("/api/probe/{store}", post(api_probe))
        .route("/api/dvr/{store}", get(api_dvr))
        .route("/api/pbcheck/{store}", get(api_pbcheck))
        .route("/api/records/{store}/{ch}", get(api_records))
        .route("/api/zones/{store}/{ch}", get(api_zone_get).post(api_zone_put))
        .route("/api/capture/status", get(api_capture_status))
        .route("/api/capture/options", get(api_capture_options))
        .route("/api/capture/check", post(api_capture_check))
        .route("/api/capture", post(api_capture))
        .route("/hls/{profile}/{store}/{ch}/{file}", get(api_hls))
        .fallback(get(static_or_404))
        // Một lần ghi nhận có thể kèm nhiều góc chụp (JPEG ~1500 px). Mặc định axum chỉ
        // nhận 2 MB nên 3–4 góc là bị chặn; nâng lên 24 MB.
        .layer(DefaultBodyLimit::max(24 * 1024 * 1024))
        .with_state(app.clone());

    let addr: SocketAddr = format!("{host}:{port}").parse().expect("địa chỉ không hợp lệ");
    println!("LilyCam (Rust) — http://localhost:{port}");
    println!("  Dữ liệu: {} cơ sở", app.stores.len());
    let listener = tokio::net::TcpListener::bind(addr).await.expect("không mở được cổng");
    let app_sig = app.clone();
    tokio::select! {
        _ = axum::serve(listener, router) => {}
        _ = shutdown_signal() => {
            println!("Đang tắt: đóng các phiên camera…");
            app_sig.hls.shutdown();
        }
    }
}

/* ------------------------------- tiện ích ------------------------------- */

/// Bắt buộc đăng nhập cho route đọc dữ liệu camera.
fn need_user(app: &App, headers: &HeaderMap) -> Result<String, Response> {
    app.user_of(headers).ok_or_else(|| err_res(StatusCode::UNAUTHORIZED, "Chưa đăng nhập"))
}

fn json_res(code: StatusCode, v: Value) -> Response {
    (code, [(header::CONTENT_TYPE, "application/json; charset=utf-8")], v.to_string()).into_response()
}

fn err_res(code: StatusCode, msg: &str) -> Response {
    json_res(code, json!({ "error": msg }))
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let p = part.trim();
        if let Some(v) = p.strip_prefix(&format!("{name}=")) {
            return Some(v.to_string());
        }
    }
    None
}

impl App {
    fn user_of(&self, headers: &HeaderMap) -> Option<String> {
        let tok = cookie_value(headers, "lilycam_sid")?;
        auth::verify_session(&tok, &self.secret)
    }
    fn store(&self, id: &str) -> Option<Store> {
        if let Ok(m) = self.overrides.lock() {
            if let Some(s) = m.get(id) { return Some(s.clone()); }
        }
        self.by_id.get(id).cloned()
    }
    fn is_allowed(&self, user: &str, store: &Store) -> bool {
        match &store.allowed_users {
            None => true,
            Some(list) => list.iter().any(|u| u == user),
        }
    }
    /// Phạm vi của tài khoản (trường "allowed" trong data/users.json). None = xem tất cả.
    fn scope_of(&self, user: &str) -> Option<auth::Allowed> {
        self.users.read().ok()?
            .list.iter()
            .find(|u| u.username.eq_ignore_ascii_case(user))
            .and_then(|u| u.allowed.clone())
    }
    /// Tài khoản có được xem cơ sở (và kênh, nếu có) này không.
    fn can_view(&self, user: &str, store_id: &str, ch: Option<u32>) -> bool {
        if let Some(s) = self.store(store_id) {
            if !self.is_allowed(user, &s) { return false; }
        }
        let sc = match self.scope_of(user) { Some(sc) => sc, None => return true };
        if !sc.stores.iter().any(|s| s == store_id) { return false; }
        match ch {
            None => true,
            Some(ch) => match sc.channels.get(store_id) {
                None => true,
                Some(list) => list.contains(&ch),
            },
        }
    }
}

/* -------------------------------- routes -------------------------------- */

async fn api_health(State(app): State<Arc<App>>) -> Response {
    json_res(StatusCode::OK, json!({ "ok": true, "stores": app.stores.len() }))
}

async fn api_login(State(app): State<Arc<App>>, headers: HeaderMap, body: String) -> Response {
    let v: Value = match serde_json::from_str(&body) { Ok(v) => v, Err(_) => return err_res(StatusCode::BAD_REQUEST, "JSON không hợp lệ") };
    let user = v.get("username").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let pass = v.get("password").and_then(|x| x.as_str()).unwrap_or("");
    let key = user.to_lowercase();
    let now = auth::now_ms();
    {
        let mut m = app.login_attempts.lock().unwrap_or_else(|e| e.into_inner());
        let e = m.entry(key.clone()).or_insert((0, now + 600_000));
        if e.1 < now { *e = (0, now + 600_000); }
        if e.0 >= 8 {
            return err_res(StatusCode::TOO_MANY_REQUESTS, "Tài khoản bị tạm khoá 10 phút do sai nhiều lần.");
        }
    }
    let ok_user = !user.is_empty() && app.users.read().map(|u| u.verify(&user, pass)).unwrap_or(false);
    if !ok_user {
        if let Ok(mut m) = app.login_attempts.lock() {
            if let Some(e) = m.get_mut(&key) { e.0 += 1; }
        }
        return err_res(StatusCode::UNAUTHORIZED, "Sai tên đăng nhập hoặc mật khẩu.");
    }
    if let Ok(mut m) = app.login_attempts.lock() { m.remove(&key); }
    let token = auth::issue_session(&user, &app.secret, 12 * 3600);
    let _ = headers;
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8".to_string()),
            (header::SET_COOKIE, format!("lilycam_sid={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=43200")),
        ],
        json!({ "user": user }).to_string(),
    ).into_response()
}

async fn api_logout() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8".to_string()),
            (header::SET_COOKIE, "lilycam_sid=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0".to_string()),
        ],
        "{\"ok\":true}".to_string(),
    ).into_response()
}

async fn api_session(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    match app.user_of(&headers) {
        Some(u) => json_res(StatusCode::OK, json!({ "user": u })),
        None => err_res(StatusCode::UNAUTHORIZED, "Chưa đăng nhập"),
    }
}

/// Đổi mật khẩu của chính tài khoản đang đăng nhập (hộp thoại "Đổi mật khẩu" trên web).
/// Bản Rust trước đây thiếu route này nên bấm đổi mật khẩu luôn ra 405.
async fn api_password(State(app): State<Arc<App>>, headers: HeaderMap, body: String) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    let v: Value = match serde_json::from_str(&body) { Ok(v) => v, Err(_) => return err_res(StatusCode::BAD_REQUEST, "JSON không hợp lệ") };
    let cur = v.get("current").and_then(|x| x.as_str()).unwrap_or("");
    let next = v.get("next").and_then(|x| x.as_str()).unwrap_or("");
    if next.chars().count() < 6 {
        return err_res(StatusCode::BAD_REQUEST, "Mật khẩu mới phải từ 6 ký tự.");
    }
    let ok = app.users.read().map(|u| u.verify(&user, cur)).unwrap_or(false);
    if !ok { return err_res(StatusCode::UNAUTHORIZED, "Mật khẩu hiện tại không đúng."); }
    if let Err(e) = set_password(&app.data, &user, next) {
        return err_res(StatusCode::INTERNAL_SERVER_ERROR, &format!("Không ghi được users.json: {e}"));
    }
    // nạp lại để mật khẩu mới có hiệu lực ngay, không phải khởi động lại dịch vụ
    if let Ok(mut u) = app.users.write() { *u = Users::load(&app.data.join("users.json")); }
    println!("[auth] {user} đổi mật khẩu");
    json_res(StatusCode::OK, json!({ "ok": true }))
}

async fn api_stores(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    let user = match app.user_of(&headers) { Some(u) => u, None => return err_res(StatusCode::UNAUTHORIZED, "Chưa đăng nhập") };
    let merged: Vec<Store> = app.stores.iter().filter_map(|s| app.store(&s.id)).collect();
    // Kết quả vòng quét nền (spawn_health) — trước đây luôn trả null nên sidebar hiện
    // "Chưa kiểm tra" mãi; nay trả trạng thái thật kèm thời điểm đo.
    let health = app.cam_health.lock().map(|m| m.clone()).unwrap_or(Value::Null);
    let updated = health.get("updatedAt").cloned().unwrap_or(Value::Null);
    let empty = Vec::new();
    let rows = health.get("stores").and_then(|x| x.as_array()).unwrap_or(&empty);
    let list: Vec<Value> = merged.iter().filter(|s| app.can_view(&user, &s.id, None)).map(|s| {
        let h = rows.iter().find(|r| r.get("id").and_then(|x| x.as_str()) == Some(s.id.as_str()));
        let online = match h.and_then(|r| r.get("ok")).and_then(|x| x.as_bool()) {
            Some(ok) => Value::Bool(ok),
            None => Value::Null,
        };
        json!({
            "id": s.id, "name": s.name, "unit": s.unit,
            "cameras": s.channels.as_ref().map(|c| c.len() as u32).unwrap_or(s.cameras),
            "channels": s.channels, "plan": s.plan, "verified": s.verified,
            "note": s.note, "online": online,
            "lastCheck": if online.is_null() { Value::Null } else { updated.clone() },
            "error": Value::Null,
        })
    }).collect();
    json_res(StatusCode::OK, json!({
        "user": user,
        "updatedAt": Value::Null,
        "source": "data/cameras.json",
        "hd": app.hls.enabled(),
        "netsdk": false,
        "stores": list,
    }))
}

fn rss_mb() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).map(|l| l.to_string()))
        .and_then(|l| l.split_whitespace().nth(1).and_then(|n| n.parse::<u64>().ok()))
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

async fn api_stats(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if app.user_of(&headers).is_none() { return err_res(StatusCode::UNAUTHORIZED, "Chưa đăng nhập"); }
    let up = uptime_secs();
    json_res(StatusCode::OK, json!({
        "uptimeSec": up,
        "nodeRssMB": rss_mb(),
        "stores": app.stores.len(),
        "hls": app.hls.stats(),
        "cpuPct": own_cpu_pct().map(|v| (v * 10.0).round() / 10.0),
        "cpuTempC": cpu_temp().map(|v| (v * 10.0).round() / 10.0),
        "netsdk": { "enabled": false },
    }))
}

async fn api_snap(State(app): State<Arc<App>>, headers: HeaderMap, Path((id, ch)): Path<(String, u32)>, Query(q): Query<HashMap<String, String>>) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    let store = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    if !app.can_view(&user, &store.id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền xem camera này"); }
    let fast = q.get("fast").map(|v| v == "1").unwrap_or(false);
    if fast {
        match app.snap.last_frame(&store.id, ch) {
            Some(buf) => return jpeg_response(buf),
            None => return (StatusCode::NO_CONTENT, [(header::CACHE_CONTROL, "no-store")], Body::empty()).into_response(),
        }
    }
    // pb=<epoch_sec>: ảnh từ bản ghi xem lại tại mốc đang chọn (không chụp realtime).
    if let Some(pb_raw) = q.get("pb") {
        let sec = match pb_raw.parse::<i64>() {
            Ok(s) if s > 0 => s,
            _ => return err_res(StatusCode::BAD_REQUEST, "Mốc xem lại không hợp lệ"),
        };
        return match app.hls.pb_frame(&store, ch, sec).await {
            Ok(buf) => jpeg_response(buf),
            Err(e) => {
                println!("[snap] {}/{} không lấy được ảnh xem lại ({sec}): {e}", store.id, ch);
                err_res(StatusCode::BAD_GATEWAY, &e)
            }
        };
    }
    // hq=1: ảnh NÉT cho biên bản sự cố — lấy khung từ luồng chính qua ffmpeg.
    // snapshot.cgi của Dahua cố định 352x288 nên ảnh cũ nhoè khi phóng to.
    if q.get("hq").map(|v| v == "1").unwrap_or(false) {
        let sub = q.get("sub").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0);
        return match app.hls.hq_frame(&store, ch, sub).await {
            Ok(buf) => jpeg_response(buf),
            Err(e) => {
                println!("[snap] {}/{} không lấy được ảnh nét: {e}", store.id, ch);
                err_res(StatusCode::BAD_GATEWAY, &e)
            }
        };
    }
    match app.snap.get(&store, ch).await {
        Ok(buf) => jpeg_response(buf),
        Err(e) => err_res(StatusCode::BAD_GATEWAY, &e),
    }
}

fn jpeg_response(buf: Vec<u8>) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "image/jpeg".to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        buf,
    ).into_response()
}

async fn api_meta(State(app): State<Arc<App>>, headers: HeaderMap, Path((id, ch)): Path<(String, u32)>) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    let store = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    if !app.can_view(&user, &store.id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền xem camera này"); }
    match app.snap.get(&store, ch).await {
        Ok(buf) => match jpeg::size(&buf) {
            Some((w, h)) => json_res(StatusCode::OK, json!({ "w": w, "h": h })),
            None => json_res(StatusCode::OK, json!({ "w": 4, "h": 3 })),
        },
        Err(_) => json_res(StatusCode::OK, json!({ "w": 4, "h": 3 })),
    }
}

async fn api_stream(State(app): State<Arc<App>>, headers: HeaderMap, Path((id, ch)): Path<(String, u32)>) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    let store = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    if !app.can_view(&user, &store.id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền xem camera này"); }
    match app.dahua_mjpeg(&store, ch).await {
        Ok(resp) => {
            let ct = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok())
                .unwrap_or("multipart/x-mixed-replace; boundary=myboundary").to_string();
            let body = Body::from_stream(resp.bytes_stream());
            (StatusCode::OK, [
                (header::CONTENT_TYPE, ct),
                (header::CACHE_CONTROL, "no-store, no-cache, must-revalidate".to_string()),
                (header::CONNECTION, "close".to_string()),
            ], body).into_response()
        }
        Err(e) => err_res(StatusCode::BAD_GATEWAY, &e),
    }
}

async fn api_hls(State(app): State<Arc<App>>, headers: HeaderMap, Path((profile, id, ch, file)): Path<(String, String, u32, String)>) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    let store = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    if !app.can_view(&user, &store.id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền xem camera này"); }
    if !file.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_') {
        return err_res(StatusCode::BAD_REQUEST, "Tên tệp không hợp lệ");
    }
    let valid = ["hd", "g2", "g4", "g6", "g8", "g10"];
    let is_pb = profile.starts_with("pb") && profile[2..].chars().all(|c| c.is_ascii_digit());
    if !valid.contains(&profile.as_str()) && !is_pb {
        return err_res(StatusCode::BAD_REQUEST, "Hồ sơ không hợp lệ");
    }
    match app.hls.playlist_file(&store, ch, &profile, &file).await {
        Some(bytes) => {
            let ct = if file.ends_with(".m3u8") { "application/vnd.apple.mpegurl" } else { "video/mp2t" };
            (StatusCode::OK, [(header::CONTENT_TYPE, ct.to_string()), (header::CACHE_CONTROL, "no-store".to_string())], bytes).into_response()
        }
        None => err_res(StatusCode::NOT_FOUND, "Chưa có"),
    }
}

async fn api_ptz(State(app): State<Arc<App>>, headers: HeaderMap, Path((id, ch)): Path<(String, u32)>, body: String) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    let store = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    if !app.can_view(&user, &store.id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền điều khiển camera này"); }
    let v: Value = serde_json::from_str(&body).unwrap_or(json!({}));
    let code = v.get("code").and_then(|x| x.as_str()).unwrap_or("");
    let action = v.get("action").and_then(|x| x.as_str()).unwrap_or("start");
    let speed = v.get("speed").and_then(|x| x.as_u64()).unwrap_or(4);
    match dahua::ptz(&store, ch, code, action, speed).await {
        Ok(out) => json_res(StatusCode::OK, json!({ "ok": true, "result": out })),
        Err(e) => json_res(StatusCode::BAD_GATEWAY, json!({ "error": e })),
    }
}

/// Cập nhật thông tin kết nối của một cơ sở — ghi cameras.json + RAM.
async fn api_store_put(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>, body: String) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    let mut s = match app.store(&id) { Some(s) => s, None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    if let Some(h) = v.get("host").and_then(|x| x.as_str()) { s.host = h.trim().to_string(); }
    if let Some(p) = v.get("port") { if let Some(n) = p.as_u64().or_else(|| p.as_str().and_then(|t| t.parse().ok())) { s.port = n as u16; } }
    if let Some(u) = v.get("user").and_then(|x| x.as_str()) { s.user = u.trim().to_string(); }
    if let Some(pw) = v.get("pass").and_then(|x| x.as_str()) { s.pass = pw.to_string(); }
    if let Some(c) = v.get("cameras") { if let Some(n) = c.as_u64().or_else(|| c.as_str().and_then(|t| t.parse().ok())) { s.cameras = n as u32; } }
    let path = app.data.join("cameras.json");
    if let Some(mut doc) = read_json(&path) {
        if let Some(arr) = doc.get_mut("stores").and_then(|x| x.as_array_mut()) {
            for item in arr.iter_mut() {
                if item.get("id").and_then(|x| x.as_str()) == Some(s.id.as_str()) {
                    item["host"] = json!(s.host);
                    item["port"] = json!(s.port);
                    item["user"] = json!(s.user);
                    item["pass"] = json!(s.pass);
                    item["cameras"] = json!(s.cameras);
                }
            }
        }
        if let Ok(text) = serde_json::to_string_pretty(&doc) { let _ = std::fs::write(&path, text); }
    }
    app.hls.clear_auth_fail(&s.id);
    app.hls.unblock_store(&s.id);
    if let Ok(mut m) = app.overrides.lock() { m.insert(s.id.clone(), s); }
    json_res(StatusCode::OK, json!({ "ok": true }))
}

async fn api_warm(State(app): State<Arc<App>>, headers: HeaderMap, Path((id, ch)): Path<(String, u32)>) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    let s = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    if !app.can_view(&user, &s.id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền xem camera này"); }
    app.hls.warm(&s, ch).await;
    json_res(StatusCode::OK, json!({ "ok": true }))
}

async fn api_release(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    if app.store(&id).is_none() { return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này"); }
    let keep = q.get("keep").and_then(|v| v.parse::<u32>().ok());
    app.hls.release(&id, keep);
    json_res(StatusCode::OK, json!({ "ok": true }))
}

/// Cho cơ sở đi ngủ: đóng mọi phiên (lưới, HD, xem lại) để dồn tài nguyên cho cơ sở khác.
async fn api_sleep(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    if app.store(&id).is_none() { return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này"); }
    app.hls.sleep_store(&id);
    json_res(StatusCode::OK, json!({ "ok": true }))
}

async fn api_probe(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    let s = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    let t0 = std::time::Instant::now();
    match dahua::snapshot(&s, 1).await {
        Ok(_) => {
            // Người dùng bấm "Thử lại" thành công thì mở cổng cho các phiên xem ngay,
            // không phải chờ vòng quét nền 15 phút.
            app.hls.unblock_store(&s.id);
            json_res(StatusCode::OK, json!({ "ok": true, "ms": t0.elapsed().as_millis() as u64 }))
        }
        Err(e) => json_res(StatusCode::OK, json!({ "ok": false, "ms": t0.elapsed().as_millis() as u64, "error": e })),
    }
}

async fn api_dvr(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    let s = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    if s.host.is_empty() { return err_res(StatusCode::NOT_FOUND, "Cơ sở chưa có địa chỉ"); }
    (
        StatusCode::FOUND,
        [(header::LOCATION, format!("http://{}:{}/", s.host, s.port)), (header::CACHE_CONTROL, "no-store".to_string())],
        String::new(),
    ).into_response()
}

async fn api_storecfg(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    let s = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    json_res(StatusCode::OK, json!({ "host": s.host, "port": s.port, "user": s.user, "pass": s.pass, "cameras": s.cameras }))
}

/// Kiểm tra nhanh đầu ghi có mở được RTSP playback (/cam/playback) không.
async fn api_pbcheck(State(app): State<Arc<App>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    let s = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    let supported = hls::rtsp_playback_supported(&app.ffmpeg, &s).await;
    json_res(StatusCode::OK, json!({ "supported": supported, "engine": if supported { "rtsp" } else { "netsdk" } }))
}

/// Danh sách đoạn có bản ghi trong 1 ngày (qua helper NetSDK bin/dahua-pb).
async fn api_records(State(app): State<Arc<App>>, headers: HeaderMap, Path((id, ch)): Path<(String, u32)>, Query(q): Query<HashMap<String, String>>) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    let store = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    if !app.can_view(&user, &store.id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền xem camera này"); }
    let day = q.get("date").cloned().unwrap_or_default();
    let parts: Vec<i64> = day.split('-').filter_map(|p| p.parse::<i64>().ok()).collect();
    if day.len() != 10 || parts.len() != 3 {
        return err_res(StatusCode::BAD_REQUEST, "Ngày không hợp lệ");
    }
    let start = days_from_civil(parts[0] as i32, parts[1] as u32, parts[2] as u32) * 86400 - 7 * 3600;
    let end = start + 86400;
    let segs = app.list_records(&store, ch, start, end).await;
    json_res(StatusCode::OK, json!({ "segments": segs }))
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

impl App {
    /// Gọi helper NetSDK 2 lần (bản ghi thường + bản ghi sự kiện) rồi gộp khoảng.
    async fn list_records(&self, store: &Store, ch: u32, start: i64, end: i64) -> Vec<Value> {
        let helper = self.root.join("bin/dahua-pb");
        if !helper.exists() { return Vec::new(); }
        let mut all: Vec<(i64, i64)> = Vec::new();
        for ftype in [0, 2] {
            // Helper nói chuyện bằng giao thức NetSDK trên cổng 37777, KHÔNG phải cổng web;
            // kênh cũng đánh từ 0 nên phải đổi như lúc mở phiên phát.
            let out = tokio::process::Command::new(&helper)
                .args([store.host.as_str(), &store.sdk_port.max(1).to_string(), &store.user, &store.pass,
                    &netsdk::sdk_channel(ch).to_string(), &start.to_string(), &end.to_string(), "5"])
                .env("PB_LIST", "1")
                .env("PB_LIST_TYPE", ftype.to_string())
                .env("LD_LIBRARY_PATH", self.root.join("sdk/lib"))
                .stdin(std::process::Stdio::null())
                .output();
            if let Ok(Ok(o)) = tokio::time::timeout(std::time::Duration::from_secs(25), out).await {
                let txt = String::from_utf8_lossy(&o.stdout);
                if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(txt.trim()) {
                    for v in arr {
                        if let (Some(s), Some(e)) = (v.get("s").and_then(|x| x.as_i64()), v.get("e").and_then(|x| x.as_i64())) {
                            if e > s { all.push((s, e)); }
                        }
                    }
                }
            }
        }
        all.sort_by_key(|(s, _)| *s);
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for (s, e) in all {
            match merged.last_mut() {
                Some(last) if s <= last.1 + 5 => last.1 = last.1.max(e),
                _ => merged.push((s, e)),
            }
        }
        merged.into_iter().map(|(s, e)| json!({ "s": s, "e": e })).collect()
    }
}

async fn api_zone_get(State(app): State<Arc<App>>, headers: HeaderMap, Path((id, ch)): Path<(String, u32)>) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    if !app.can_view(&user, &id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền xem camera này"); }
    json_res(StatusCode::OK, app.zones.get(&id, ch))
}

async fn api_zone_put(State(app): State<Arc<App>>, headers: HeaderMap, Path((id, ch)): Path<(String, u32)>, body: String) -> Response {
    let user = match need_user(&app, &headers) { Ok(u) => u, Err(r) => return r };
    if !app.can_view(&user, &id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền sửa vùng này"); }
    let v: Value = serde_json::from_str(&body).unwrap_or(json!({}));
    let z = app.zones.put(&app.zones_path, &id, ch, &v);
    json_res(StatusCode::OK, z)
}

async fn api_capture_status(State(app): State<Arc<App>>) -> Response {
    json_res(StatusCode::OK, json!({
        "enabled": app.lark.enabled,
        "week": lark::week_of_month(chrono_like_now()),
        "stores": app.lark.chat_count(),
        "base": app.lark.base_url,
        // trạng thái lark-cli: để giao diện cảnh báo sớm "ảnh sẽ KHÔNG lên base"
        "health": app.lark.health(),
    }))
}

/// Kiểm tra lại lark-cli theo yêu cầu (nút "Kiểm tra lại" trên banner cảnh báo).
async fn api_capture_check(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    let ok = app.lark.check().await;
    json_res(StatusCode::OK, json!({ "ok": ok, "health": app.lark.health() }))
}

fn chrono_like_now() -> lark::Dt { lark::Dt::now() }

async fn api_capture_options(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    json_res(StatusCode::OK, app.lark.options().await)
}

async fn api_capture(State(app): State<Arc<App>>, headers: HeaderMap, body: String) -> Response {
    if let Err(r) = need_user(&app, &headers) { return r; }
    json_res(StatusCode::OK, app.lark.capture(&app, &body).await)
}

async fn static_or_404(State(app): State<Arc<App>>, req: axum::extract::Request) -> Response {
    let path = req.uri().path();
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let file = app.public.join(rel);
    let file = match std::fs::canonicalize(&file) {
        Ok(f) => f,
        Err(_) => return (StatusCode::NOT_FOUND, "404").into_response(),
    };
    if !file.starts_with(&app.public) { return (StatusCode::NOT_FOUND, "404").into_response(); }
    match std::fs::read(&file) {
        Ok(buf) => {
            let mime = match file.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html; charset=utf-8",
                Some("css") => "text/css; charset=utf-8",
                Some("js") => "text/javascript; charset=utf-8",
                Some("json") => "application/json; charset=utf-8",
                Some("svg") => "image/svg+xml",
                Some("png") => "image/png",
                Some("ico") => "image/x-icon",
                Some("woff2") => "font/woff2",
                _ => "application/octet-stream",
            };
            (StatusCode::OK, [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "public, max-age=300")], buf).into_response()
        }
        Err(_) => (StatusCode::NOT_FOUND, "404").into_response(),
    }
}

mod jpeg {
    pub fn size(buf: &[u8]) -> Option<(u32, u32)> {
        let mut i = 2usize;
        while i + 9 < buf.len() {
            if buf[i] != 0xFF { i += 1; continue; }
            let m = buf[i + 1];
            if (0xC0..=0xCF).contains(&m) && m != 0xC4 && m != 0xC8 && m != 0xCC {
                let h = ((buf[i + 5] as u32) << 8) | buf[i + 6] as u32;
                let w = ((buf[i + 7] as u32) << 8) | buf[i + 8] as u32;
                return Some((w, h));
            }
            let len = ((buf[i + 2] as usize) << 8) | buf[i + 3] as usize;
            i += 2 + len;
        }
        None
    }
}

impl App {
    async fn dahua_mjpeg(&self, store: &Store, ch: u32) -> Result<reqwest::Response, String> {
        dahua::mjpeg(store, ch).await
    }
}

/// Cắt clip bản ghi thành MP4 1080p và trả về dạng tải xuống.
async fn api_clip(State(app): State<Arc<App>>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    if app.user_of(&headers).is_none() {
        return err_res(StatusCode::UNAUTHORIZED, "Chưa đăng nhập");
    }
    let id = q.get("store").cloned().unwrap_or_default();
    let store = match app.store(&id) { Some(s) => s.clone(), None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    let ch: u32 = q.get("ch").and_then(|v| v.parse().ok()).unwrap_or(1);
    {
        let user = app.user_of(&headers).unwrap_or_default();
        if !app.can_view(&user, &store.id, Some(ch)) { return err_res(StatusCode::FORBIDDEN, "Không có quyền xem camera này"); }
    }
    let from: i64 = q.get("from").and_then(|v| v.parse().ok()).unwrap_or(0);
    let to: i64 = q.get("to").and_then(|v| v.parse().ok()).unwrap_or(0);
    if from <= 0 || to <= from {
        return err_res(StatusCode::BAD_REQUEST, "Khung giờ không hợp lệ");
    }
    let dur = (to - from).min(1800);
    let path = match app.hls.clip(&store, ch, from, dur).await {
        Some(p) => p,
        None => return err_res(StatusCode::INTERNAL_SERVER_ERROR, "Không cắt được clip (không có bản ghi hoặc đầu ghi bận)"),
    };
    let bytes = match tokio::fs::read(&path).await { Ok(b) => b, Err(_) => Vec::new() };
    if let Some(dir) = path.parent() { let _ = tokio::fs::remove_dir_all(dir).await; }
    if bytes.is_empty() {
        return err_res(StatusCode::INTERNAL_SERVER_ERROR, "File clip rỗng");
    }
    let name = format!("{}-CAM{}-{}.mp4", store.id, ch, from);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "video/mp4".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        axum::body::Bytes::from(bytes),
    ).into_response()
}


/// Kết quả một lần thử mở luồng RTSP của một kênh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    /// Có khung hình → kênh sống.
    Ok,
    /// ffmpeg bị 401/Unauthorized: sai mật khẩu hoặc tài khoản đang bị khoá.
    AuthFail,
    /// Không mở được vì lý do khác (mất điện, mất mạng, kênh trống, codec lạ).
    Dead,
}

/// Mở thử 1 kênh RTSP, lấy 1 khung hình → coi như kênh "sống".
/// Thử cổng RTSP trước; không vào được (bị chặn 554) thì thử RTSP-trong-HTTP qua cổng web.
/// Gặp 401 thì DỪNG NGAY, không thử kiểu truyền còn lại: mỗi lần đăng nhập sai lại đẩy
/// đầu ghi Dahua tới ngưỡng khoá tài khoản (5 lần sai = khoá 300 s, có khi 1800 s).
async fn probe_rtsp(ffmpeg: &std::path::Path, s: &Store, ch: u32) -> Probe {
    if s.host.trim().is_empty() { return Probe::Dead; }
    let url = format!("rtsp://{}:{}@{}:{}/cam/realmonitor?channel={}&subtype=0", s.user, s.pass, s.host, s.rtsp_port, ch);
    let url_http = format!("rtsp://{}:{}@{}:{}/cam/realmonitor?channel={}&subtype=0", s.user, s.pass, s.host, s.port, ch);
    // Đầu ghi bị chặn cổng RTSP thì đi thẳng RTSP-qua-HTTP, khỏi chờ 16 s vô ích.
    let order: [(&String, &str); 2] = if crate::hls::tcp_open(&s.host, s.rtsp_port, 3000) {
        [(&url, "tcp"), (&url_http, "http")]
    } else {
        [(&url_http, "http"), (&url, "tcp")]
    };
    for (u, transport) in order {
        match try_rtsp(ffmpeg, u, transport, 18).await {
            Probe::Ok => return Probe::Ok,
            Probe::AuthFail => return Probe::AuthFail,
            Probe::Dead => {}
        }
    }
    Probe::Dead
}

/// Như probe_rtsp nhưng có App: khi gặp 401 thì đếm số lần sai liên tiếp và chỉ cho
/// cơ sở nghỉ khi đã đủ ngưỡng (AUTH_STRIKES, mặc định 2) → một lần trục trặc không
/// làm cả lưới báo "Không có tín hiệu" suốt 30 phút.
async fn probe_rtsp_app(app: &Arc<App>, s: &Store, ch: u32) -> Probe {
    let r = probe_rtsp(&app.ffmpeg, s, ch).await;
    match r {
        Probe::Ok => { app.hls.clear_auth_fail(&s.id); Probe::Ok }
        Probe::AuthFail => {
            // RTSP trả 401 KHÔNG đồng nghĩa sai mật khẩu: Dahua cũng trả 401 khi đầu ghi
            // đang bận, đã chạm trần phiên, hoặc kênh vừa bị đóng. Hỏi thêm một câu
            // Digest cho chắc rồi mới tính là một lần sai — nếu không, một lần quá tải
            // làm cả lưới nghỉ 30 phút oan (đã xảy ra với lily-home).
            match crate::dahua::auth_state(s).await {
                crate::dahua::AuthState::Rejected => { app.hls.add_auth_strike(&s.id); Probe::AuthFail }
                _ => Probe::Dead,
            }
        }
        Probe::Dead => Probe::Dead,
    }
}

/// Lấy 1 khung hình từ URL RTSP với kiểu truyền cho trước. Đọc stderr để phân biệt
/// "401 Unauthorized" (sai mật khẩu/khoá) với lỗi kết nối — dựa vào chuỗi lỗi của
/// tầng HTTP như trước là đoán mò, vì lỗi mạng cũng có thể chứa "401".
async fn try_rtsp(ffmpeg: &std::path::Path, url: &str, transport: &str, secs: u64) -> Probe {
    let mut cmd = tokio::process::Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-rtsp_transport", transport, "-timeout", "6000000",
            "-i", url, "-frames:v", "1", "-f", "null", "-"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut c = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return Probe::Dead,
    };
    // stderr phải đọc song song với wait, nếu không ffmpeg chặn khi pipe đầy.
    let mut err = String::new();
    let reader = c.stderr.take().map(|mut s| tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = tokio::io::AsyncReadExt::read_to_end(&mut s, &mut buf).await;
        String::from_utf8_lossy(&buf).to_string()
    }));
    let status = match tokio::time::timeout(std::time::Duration::from_secs(secs), c.wait()).await {
        Ok(Ok(st)) => Some(st),
        _ => { let _ = c.start_kill(); None }
    };
    if let Some(h) = reader { if let Ok(t) = h.await { err.push_str(&t); } }
    if status.map(|s| s.success()).unwrap_or(false) { return Probe::Ok; }
    let low = err.to_lowercase();
    if low.contains("401") || low.contains("unauthorized") || low.contains("authorization failed") {
        Probe::AuthFail
    } else {
        Probe::Dead
    }
}

/// Vòng nền: mỗi 10 phút dò kênh đầu của từng cơ sở để biết online/offline.
fn spawn_health(app: Arc<App>) {
    tokio::spawn(async move {
        loop {
            let mut items = Vec::new();
            for chunk in app.stores.chunks(6) {
                let mut handles = Vec::new();
                for s in chunk {
                    let ff = app.ffmpeg.clone();
                    let app_hls = app.hls.clone();
                    let st = app.store(&s.id).unwrap_or_else(|| s.clone());
                    handles.push(tokio::spawn(async move {
                        // thử kênh đầu; nếu chết thử thêm 2 kênh kế (kênh 1 có thể bị tắt)
                        let list: Vec<u32> = st.channels.clone().unwrap_or_else(|| (1..=st.cameras.max(1)).collect());
                        let mut ch = list.first().copied().unwrap_or(1);
                        let mut ok = false;
                        // Đang trong thời gian nghỉ vì sai mật khẩu: bỏ qua hẳn cơ sở này.
                        // (Dahua khoá tài khoản 300 s sau 5 lần sai — thử nhiều là tự khoá.)
                        if app_hls.auth_blocked(&st.id) {
                            return json!({ "id": st.id, "name": st.name, "ch": ch, "ok": false,
                                "auth": true, "why": "Đang tạm nghỉ vì sai mật khẩu (tự thử lại sau 30 phút)",
                                "at": crate::auth::now_ms() });
                        }
                        // 4 kênh đầu: nhiều đầu ghi tắt kênh 1–2 nhưng các kênh sau vẫn sống.
                        // Gặp 401 thì dừng cả vòng ngay — thử tiếp chỉ tổ khoá tài khoản.
                        // Biết kênh nào sống rồi thì thử đúng kênh đó trước: mỗi lần thử là
                        // một lần đăng nhập RTSP, giảm được thì đầu ghi bớt bị khoá.
                        let known = app_hls.known_alive(&st.id);
                        let mut cands: Vec<u32> = Vec::new();
                        if let Some(k) = known { if list.contains(&k) { cands.push(k); } }
                        for c in list.iter().take(4) { if !cands.contains(c) { cands.push(*c); } }
                        for cand in cands.iter().take(4) {
                            match probe_rtsp(&ff, &st, *cand).await {
                                Probe::Ok => { ch = *cand; ok = true; break; }
                                // 401 ở đây chưa đủ kết luận (xem khối Digest bên dưới):
                                // dừng thử tiếp nhưng vẫn để Digest quyết định.
                                Probe::AuthFail => break,
                                Probe::Dead => {}
                            }
                        }
                        let mut why = "";
                        // Hỏi thẳng đầu ghi bằng Digest khi không ra hình: phân biệt
                        // "sai mật khẩu" với "kênh trống / đầu ghi bận". Chỉ nhánh từ chối
                        // xác thực mới được phép chặn phiên và cộng lần sai.
                        let digest = if st.host.trim().is_empty() {
                            crate::dahua::AuthState::Unreachable
                        } else {
                            crate::dahua::auth_state(&st).await
                        };
                        if ok {
                            app_hls.unblock_store(&st.id);
                            app_hls.clear_auth_fail(&st.id);
                            app_hls.set_alive_channel(&st.id, ch);
                        } else if digest == crate::dahua::AuthState::Ok {
                            // Mật khẩu vẫn đúng: cơ sở còn sống, chỉ là kênh thử chưa có
                            // hình. Không chặn phiên (nếu không cả lưới báo "Không có
                            // tín hiệu" 3 phút — đã xảy ra với lily-home).
                            app_hls.unblock_store(&st.id);
                            app_hls.clear_auth_fail(&st.id);
                            why = "Mật khẩu đúng nhưng chưa lấy được hình (kênh trống / đầu ghi bận)";
                        } else if st.host.trim().is_empty() {
                            app_hls.block_store(&st.id);
                            why = "Chưa có DDNS/địa chỉ (chỉ có số serial)";
                        } else if digest == crate::dahua::AuthState::Rejected {
                            app_hls.block_store(&st.id);
                            if app_hls.add_auth_strike(&st.id) {
                                why = "Sai mật khẩu hoặc đầu ghi đang khoá tài khoản";
                            } else {
                                why = "Đầu ghi từ chối đăng nhập — sẽ thử lại ở vòng sau";
                            }
                        } else {
                            app_hls.block_store(&st.id);
                            why = "Không kết nối được (mất điện / mất mạng / đổi IP)";
                        }
                        json!({ "id": st.id, "name": st.name, "ch": ch, "ok": ok, "why": why,
                            "at": crate::auth::now_ms() })
                    }));
                }
                for h in handles {
                    if let Ok(v) = h.await { items.push(v); }
                }
            }
            if let Ok(mut m) = app.cam_health.lock() {
                *m = json!({ "updatedAt": crate::auth::now_ms(), "stores": items });
            }
            println!("[health] quét xong {} cơ sở", app.stores.len());
            tokio::time::sleep(std::time::Duration::from_secs(900)).await;
        }
    });
}

/// "1,3,5-8" → [1,3,5,6,7,8]
fn parse_channels(spec: &str) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for part in spec.split(',') {
        let p = part.trim();
        if p.is_empty() { continue; }
        if let Some((a, b)) = p.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                for n in a..=b.min(a + 63) { out.push(n); }
            }
        } else if let Ok(n) = p.parse::<u32>() { out.push(n); }
    }
    out.sort_unstable();
    out.dedup();
    out.retain(|n| *n > 0 && *n <= 64);
    out
}

fn slugify(name: &str) -> String {
    let mut s = String::new();
    let mut dash = false;
    for ch in name.chars() {
        let c = ch.to_lowercase().next().unwrap_or(' ');
        if c.is_ascii_alphanumeric() { s.push(c); dash = false; }
        else if !dash && !s.is_empty() { s.push('-'); dash = true; }
    }
    while s.ends_with('-') { s.pop(); }
    if s.is_empty() { "co-so-moi".into() } else { s }
}

async fn api_cam_health(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if app.user_of(&headers).is_none() {
        return err_res(StatusCode::UNAUTHORIZED, "Chưa đăng nhập");
    }
    let doc = app.cam_health.lock().map(|m| m.clone()).unwrap_or(Value::Null);
    json_res(StatusCode::OK, doc)
}

/// Quét sâu toàn bộ kênh của 1 cơ sở (bấm nút "Quét kênh").
async fn api_cam_health_one(State(app): State<Arc<App>>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    if app.user_of(&headers).is_none() {
        return err_res(StatusCode::UNAUTHORIZED, "Chưa đăng nhập");
    }
    let s = match app.store(&id) { Some(s) => s, None => return err_res(StatusCode::NOT_FOUND, "Không có cơ sở này") };
    let chans = s.channels.clone().unwrap_or_else(|| (1..=s.cameras.max(1)).collect::<Vec<u32>>());
    // Người dùng chủ động bấm "Quét kênh" → xoá cờ nghỉ để thử lại ngay từ đầu.
    app.hls.clear_auth_fail(&s.id);
    let mut out = Vec::new();
    let mut rejected = false;
    for ch in chans {
        let r = probe_rtsp_app(&app, &s, ch).await;
        let ok = r == Probe::Ok;
        out.push(json!({ "ch": ch, "ok": ok }));
        // Sai mật khẩu/khoá: các kênh còn lại chắc chắn cũng hỏng, dừng luôn cho khỏi
        // cộng thêm lần đăng nhập sai (mỗi lần sai đẩy đầu ghi tới ngưỡng khoá).
        if r == Probe::AuthFail || app.hls.auth_blocked(&s.id) { rejected = true; break; }
    }
    json_res(StatusCode::OK, json!({ "id": s.id, "name": s.name, "port": s.port,
        "authFailed": rejected, "channels": out }))
}

/// Thêm đầu ghi mới (dải kênh "1,3,5-8"); chỉ lưu kênh thật sự có hình.
async fn api_store_new(State(app): State<Arc<App>>, headers: HeaderMap, body: String) -> Response {
    if app.user_of(&headers).is_none() {
        return err_res(StatusCode::UNAUTHORIZED, "Chưa đăng nhập");
    }
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let host = v.get("host").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let user = v.get("user").and_then(|x| x.as_str()).unwrap_or("admin").trim().to_string();
    let pass = v.get("pass").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let unit = v.get("unit").and_then(|x| x.as_str()).unwrap_or("Cửa hàng").trim().to_string();
    let region = v.get("region").and_then(|x| x.as_str()).unwrap_or("Bắc").trim().to_string();
    let port = v.get("port").and_then(|p| p.as_u64().or_else(|| p.as_str().and_then(|t| t.parse().ok()))).unwrap_or(80) as u16;
    let spec = v.get("channels").and_then(|x| x.as_str()).unwrap_or("1-8");
    if name.len() < 3 { return err_res(StatusCode::BAD_REQUEST, "Tên cơ sở quá ngắn"); }
    if host.is_empty() || pass.is_empty() { return err_res(StatusCode::BAD_REQUEST, "Thiếu host hoặc mật khẩu"); }
    let channels = parse_channels(spec);
    if channels.is_empty() { return err_res(StatusCode::BAD_REQUEST, "Dải kênh không hợp lệ (ví dụ: 1-8 hoặc 1,3,5-8)"); }
    let id = v.get("id").and_then(|x| x.as_str()).map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()).unwrap_or_else(|| slugify(&name));

    let probe_store = Store { id: id.clone(), name: name.clone(), unit: unit.clone(), host: host.clone(),
        port, user: user.clone(), pass: pass.clone(), cameras: channels.len() as u32,
        plan: None, verified: true, note: None, channels: Some(channels.clone()), allowed_users: None,
        rtsp_port: v.get("rtspPort").and_then(|x| x.as_u64()).map(|n| n as u16).unwrap_or(554),
        sdk_port: v.get("sdkPort").and_then(|x| x.as_u64()).map(|n| n as u16).unwrap_or(37777) };
    let mut live: Vec<u32> = Vec::new();
    for ch in channels.iter() {
        if probe_rtsp(&app.ffmpeg, &probe_store, *ch).await == Probe::Ok { live.push(*ch); }
    }
    if live.is_empty() {
        return err_res(StatusCode::BAD_REQUEST, "Không kênh nào có tín hiệu — kiểm tra host / tài khoản / mật khẩu");
    }

    let path = app.data.join("cameras.json");
    let mut doc = read_json(&path).unwrap_or_else(|| json!({ "stores": [] }));
    if !doc.get("stores").map(|x| x.is_array()).unwrap_or(false) { doc["stores"] = json!([]); }
    if let Some(arr) = doc.get("stores").and_then(|x| x.as_array()) {
        if arr.iter().any(|it| it.get("id").and_then(|x| x.as_str()) == Some(id.as_str())) {
            return err_res(StatusCode::CONFLICT, "Mã cơ sở này đã tồn tại");
        }
    }
    if let Some(arr) = doc.get_mut("stores").and_then(|x| x.as_array_mut()) {
        arr.push(json!({
            "id": id, "name": name, "unit": unit, "region": region,
            "host": host, "port": port, "user": user, "pass": pass,
            "cameras": live.len(), "activeChannels": live.clone()
        }));
    }
    if let Ok(text) = serde_json::to_string_pretty(&doc) { let _ = std::fs::write(&path, text); }
    println!("[stores] thêm {id} · {name} · {} kênh", live.len());
    // khởi động lại tiến trình để nạp danh sách mới (Docker tự bật lại)
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        std::process::exit(0);
    });
    json_res(StatusCode::OK, json!({ "ok": true, "id": id, "channels": live, "restarting": true }))
}


/// Đọc nhiệt độ CPU (millidegree → °C). None nếu máy không có cảm biến.
fn cpu_temp() -> Option<f32> {
    // Nhiệt độ "package" của CPU: trên Intel là temp1 (Package id 0) của coretemp.
    // Trước đây lấy MAX của mọi cảm biến nên chỉ cần một core nhảy 93 °C trong 1 giây
    // là watchdog tưởng máy quá nhiệt và đóng gần hết phiên (đo lại ngay sau đó chỉ 60 °C).
    let mut package: Option<f32> = None;
    let mut best: Option<f32> = None;
    if let Ok(rd) = std::fs::read_dir("/sys/class/hwmon") {
        for e in rd.flatten() {
            let dir = e.path();
            let name = std::fs::read_to_string(dir.join("name")).unwrap_or_default();
            let n = name.trim().to_lowercase();
            // ưu tiên cảm biến package/core của CPU
            if !(n.contains("coretemp") || n.contains("k10temp") || n.contains("zenpower") || n.contains("cpu")) {
                continue;
            }
            if let Ok(t) = std::fs::read_to_string(dir.join("temp1_input")) {
                if let Ok(v) = t.trim().parse::<f32>() {
                    let c = v / 1000.0;
                    if c > 1.0 { package = Some(package.map_or(c, |b: f32| b.max(c))); }
                }
            }
            if let Ok(rd2) = std::fs::read_dir(&dir) {
                for f in rd2.flatten() {
                    let p = f.path();
                    let fname = p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    if fname.starts_with("temp") && fname.ends_with("_input") {
                        if let Ok(t) = std::fs::read_to_string(&p) {
                            if let Ok(v) = t.trim().parse::<f32>() {
                                let c = v / 1000.0;
                                if c > 1.0 { best = Some(best.map_or(c, |b: f32| b.max(c))); }
                            }
                        }
                    }
                }
            }
        }
    }
    if package.is_some() { return package; }
    if best.is_none() {
        for i in 0..8 {
            let p = format!("/sys/class/thermal/thermal_zone{i}/temp");
            if let Ok(t) = std::fs::read_to_string(&p) {
                if let Ok(v) = t.trim().parse::<f32>() {
                    let c = v / 1000.0;
                    if c > 20.0 { best = Some(best.map_or(c, |b: f32| b.max(c))); }
                }
            }
        }
    }
    best
}

/// CPU time (micro giây) mà chính tiến trình này đã dùng, đọc từ cgroup.
/// Dùng để biết máy nóng là do LilyCam hay do ứng dụng khác.
fn own_cpu_usec() -> Option<u64> {
    std::fs::read_to_string("/sys/fs/cgroup/cpu.stat")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("usage_usec ").and_then(|v| v.trim().parse::<u64>().ok()))
        })
        .or_else(|| {
            std::fs::read_to_string("/sys/fs/cgroup/cpuacct/cpuacct.usage")
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(|ns| ns / 1000)
        })
}

/// Mẫu CPU trước đó (usec, thời điểm, % đã tính), để tính % CPU của chính LilyCam.
static CPU_SAMPLE: std::sync::Mutex<Option<(u64, std::time::Instant, f32)>> = std::sync::Mutex::new(None);

/// % CPU (1 lõi = 100 %) mà LilyCam đã dùng. Cửa sổ dưới 3 giây thì trả lại số cũ,
/// vì vài giây đầu sau khi khởi động (hoặc ngay sau khi mở phiên) cho số nhảy loạn.
fn own_cpu_pct() -> Option<f32> {
    let cur = own_cpu_usec()?;
    let now = std::time::Instant::now();
    let mut g = CPU_SAMPLE.lock().ok()?;
    let mut res = g.map(|(_, _, last)| last);
    if let Some((p, at, _)) = *g {
        let dt = now.duration_since(at).as_micros().max(1) as f64;
        if dt >= 3_000_000.0 {
            if cur >= p {
                res = Some(((cur - p) as f64 * 100.0 / dt) as f32);
            }
            *g = Some((cur, now, res.unwrap_or(0.0)));
        }
    } else {
        *g = Some((cur, now, 0.0));
    }
    res
}

/// Canh nhiệt: CPU nóng quá thì đóng bớt phiên camera (không ai xem thì không encode).
fn spawn_thermal(app: Arc<App>) {
    let hot = std::env::var("TEMP_HOT").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(90.0);
    let crit = std::env::var("TEMP_CRIT").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(92.0);
    let cool = std::env::var("TEMP_COOL").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(75.0);
    // Ngưỡng tải của chính LilyCam: dưới mức này thì đóng phiên camera cũng không làm máy nguội,
    // vì nhiệt đến từ ứng dụng khác (trình duyệt, DSH…). 150 % = 1,5 lõi.
    let own_hot = std::env::var("TEMP_OWN_CPU").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(150.0);
    tokio::spawn(async move {
        // Đòi 3 mẫu liên tiếp (30 s) mới hành động, và mỗi lần chỉ cắt một nửa số phiên.
        // Trước đây 1 mẫu là cắt thẳng về 2 phiên: một spike 1 giây của một core cũng
        // đủ đóng 16/18 phiên, người dùng mở lại → churn → CPU/GPU vọt → lại spike.
        let mut hits = 0usize;
        let mut last_trim: Option<std::time::Instant> = None;
        let _ = own_cpu_pct(); // mồi mẫu đầu để lần sau tính được chênh lệch
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            let own_pct = own_cpu_pct().unwrap_or(0.0);
            let t = match cpu_temp() { Some(t) => t, None => continue };
            let n = app.hls.count();
            if t >= hot {
                hits += 1;
            } else {
                hits = 0;
                if t <= cool { continue; }
            }
            // Nóng do ứng dụng khác: chỉ cắt khi thật sự nguy hiểm (≥ TEMP_CRIT).
            if hits >= 3 && n > 2 && (own_pct >= own_hot || t >= crit) {
                if last_trim.map_or(true, |x: std::time::Instant| x.elapsed() > std::time::Duration::from_secs(60)) {
                    let keep = (n / 2).max(2);
                    app.hls.trim_to(keep);
                    last_trim = Some(std::time::Instant::now());
                    hits = 0;
                    println!("[thermal] {t:.0}°C ≥ {hot:.0}°C (30 s), LilyCam dùng {own_pct:.0}% CPU → giảm còn {keep} phiên");
                }
            }
        }
    });
}

/// Dọn phiên định kỳ — không phụ thuộc việc có người gọi API.
fn spawn_reaper(app: Arc<App>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            app.hls.sweep();
        }
    });
}
