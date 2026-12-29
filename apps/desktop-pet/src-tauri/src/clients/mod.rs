// A grant belongs to one client. The app keeps grants outside of world data.
// Registrations contain an opaque reference, never the HTTP bearer.
mod config;
pub mod local;
use crate::agents::{attach, SharedLinks};
use config::{entry, installed, location, patch, CLIENTS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, io::Write, os::unix::fs::OpenOptionsExt};
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{ipc::Channel, AppHandle, Manager, State};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize)]
pub struct Pair {
    pub id: String,
    fingerprint: String,
    name: String,
    managed: bool,
    play: bool,
    edit: bool,
    memory: bool,
}
impl Pair {
    fn new(name: &str) -> Self {
        Self {
            id: Uuid::new_v4().simple().to_string(),
            fingerprint: String::new(),
            name: name.into(),
            managed: true,
            play: true,
            edit: true,
            memory: false,
        }
    }
    fn key(&self) -> String {
        if self.managed {
            format!("native/{}", self.id)
        } else {
            self.fingerprint.clone()
        }
    }
    fn public(&self) -> Value {
        json!({"id":self.id,"name":self.name,"play":self.play,"edit":self.edit,"memory":self.memory,"managed":self.managed})
    }
}
struct Request {
    pair: Pair,
    created: Instant,
}
#[derive(Default)]
pub struct Invitations(Mutex<Option<Request>>);
impl Invitations {
    fn active(&self) -> std::sync::MutexGuard<'_, Option<Request>> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot
            .as_ref()
            .is_some_and(|r| r.created.elapsed() > Duration::from_secs(120))
        {
            *slot = None
        }
        slot
    }
}
pub fn invite(app: &AppHandle, body: &Value) -> Result<Value, (u16, &'static str)> {
    let name = body["name"].as_str().unwrap_or("").trim();
    if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
        return Err((400, "INVALID_NAME"));
    }
    let invitations = app.state::<Invitations>();
    let mut slot = invitations.active();
    if slot.is_some() {
        return Err((409, "PAIRING_PENDING"));
    }
    let mut pair = Pair::new(name);
    let token = Uuid::new_v4().simple().to_string();
    pair.fingerprint = crate::agents::fingerprint(&token);
    pair.managed = false;
    pair.edit = false;
    let code = &pair.id[..6];

    let response = json!({"code":code,"token":token,"status":"pending","expiresIn":120});
    *slot = Some(Request {
        pair,
        created: Instant::now(),
    });
    drop(slot);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.eval("window.dispatchEvent(new Event('voxlet-pair-request'))");
    }
    Ok(response)
}

static MUTATE: Mutex<()> = Mutex::new(());
fn registry(service: &str) -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("缺少主目录")?;
    Ok(home
        .join("Library/Application Support")
        .join(service)
        .join("connections.json"))
}
fn load(service: &str) -> Result<Vec<Pair>, String> {
    match fs::read(registry(service)?) {
        Ok(data) => serde_json::from_slice(&data).map_err(|_| "授权记录无法读取。".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}
fn save(service: &str, rows: &[Pair]) -> Result<(), String> {
    let path = registry(service)?;
    let temp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        f.write_all(&serde_json::to_vec(rows)?)?;
        f.sync_all()?;
        fs::rename(&temp, &path)
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(temp);
        return Err(e.to_string());
    }
    Ok(())
}
fn path(home: &std::path::Path, client: &str) -> Result<PathBuf, String> {
    if client == "Codex" {
        if let Some(dir) = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            return Ok(dir.join("config.toml"));
        }
    }
    location(home, client)
}
fn executable() -> Result<String, String> {
    std::env::current_exe()
        .map_err(|e| e.to_string())?
        .into_os_string()
        .into_string()
        .map_err(|_| "无法获取应用路径。".into())
}
fn register(home: &std::path::Path, service: &str, name: &str) -> Result<Pair, String> {
    if !CLIENTS.contains(&name) {
        return Err("未知客户端".into());
    }
    let _lock = MUTATE.lock().map_err(|_| "授权正在更新")?;
    let mut pairs = load(service)?;
    let existing = pairs.iter().find(|p| p.managed && p.name == name).cloned();
    let pair = existing.clone().unwrap_or_else(|| Pair::new(name));
    let cfg = entry(&executable()?, &pair.id);
    let file = path(home, name)?;
    if existing.is_none() {
        pairs.push(pair.clone());
        save(service, &pairs)?;
    }
    if let Err(e) = patch(
        &file,
        &pair,
        existing.as_ref().map(|p| p.id.as_str()),
        Some(&cfg),
    ) {
        if existing.is_none() {
            pairs.pop();
            save(service, &pairs)?;
        }
        return Err(e);
    }
    Ok(pair)
}
pub fn install_codex(service: &str) -> Result<(), String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("缺少主目录")?;
    register(&home, service, "Codex").map(|_| ())
}

#[tauri::command]
pub fn desktop_clients(app: AppHandle) -> Result<Value, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let pairs = load(&app.config().identifier)?;
    let detected: Vec<_> = CLIENTS
        .iter()
        .filter(|name| installed(&home, name))
        .collect();
    let pending = app
        .state::<Invitations>()
        .active()
        .as_ref()
        .map(|r| json!({"name":r.pair.name,"id":r.pair.id,"code":&r.pair.id[..6]}));
    Ok(
        json!({"url":format!("http://{}/mcp",crate::agents::address()),"detected":detected,"links":pairs.iter().map(Pair::public).collect::<Vec<_>>(),"pending":pending}),
    )
}
#[tauri::command]
pub fn manage_client(
    app: AppHandle,
    links: State<'_, SharedLinks>,
    action: String,
    id: String,
    scope: Option<String>,
    enabled: Option<bool>,
) -> Result<Value, String> {
    let service = &app.config().identifier;
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    if action == "register" {
        return register(&home, service, &id).map(|p| p.public());
    }
    let _lock = MUTATE.lock().map_err(|_| "授权正在更新")?;
    let mut pairs = load(service)?;
    if action == "accept" || action == "decline" {
        let queue = app.state::<Invitations>();
        let mut pending = queue.active();
        let pair = pending
            .as_ref()
            .filter(|r| r.pair.id == id)
            .ok_or("连接请求已过期")?
            .pair
            .clone();
        if action == "accept" {
            pairs.push(pair.clone());
            save(service, &pairs)?;
        }
        *pending = None;
        return Ok(pair.public());
    }
    let index = pairs.iter().position(|p| p.id == id).ok_or("连接已撤销")?;
    let prior = pairs.remove(index);
    let mut pair = prior.clone();
    if action == "permissions" {
        let value = enabled.ok_or("请选择权限")?;
        match scope.as_deref() {
            Some("edit") => pair.edit = value,
            Some("memory") => pair.memory = value,
            Some("play") => pair.play = value,
            _ => return Err("未知权限".into()),
        }
        pairs.insert(index, pair.clone());
    } else if action != "remove" {
        return Err("未知操作".into());
    }
    save(service, &pairs)?;
    crate::agents::detach(&links, &prior.key());
    // A client file may have moved or been edited. Local revocation takes
    // precedence, even if its stale entry has to be removed manually.
    if action == "remove" && prior.managed {
        if let Err(message) = patch(&path(&home, &prior.name)?, &prior, Some(&prior.id), None) {
            return Ok(json!({"warning":format!("已撤销，客户端配置未清理。{message}")}));
        }
    }
    Ok(pair.public())
}

#[tauri::command]
pub fn bind_client(
    app: AppHandle,
    links: State<'_, SharedLinks>,
    id: String,
    channel: Channel<Value>,
    legacy: bool,
) -> Result<(), String> {
    let pair = load(&app.config().identifier)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("授权已撤销")?;
    attach(&links, &pair.key(), channel, pair.edit);
    if legacy && pair.managed && pair.name == "Codex" && !pair.memory {
        crate::agents::attach_legacy(&app, &links, &pair.key())?;
    }
    Ok(())
}
