//! Only approved grants get a revocable channel into the one running world.
//! No second simulation, raw packets, unauthenticated events or browser origins.
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Read,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};
use tauri::{ipc::Channel, AppHandle, Manager, State};
use tiny_http::{Header, Method, Request, Response, Server};
use uuid::Uuid;

pub fn fingerprint(token: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub fn address() -> &'static str {
    "127.0.0.1:4730"
}

#[derive(Default)]
pub struct Links {
    started: bool,
    channels: HashMap<String, (Channel<Value>, bool)>,
    pending: HashMap<String, mpsc::Sender<Value>>,
    #[cfg(target_os = "macos")]
    codex: Option<String>,
    #[cfg(target_os = "macos")]
    legacy_key: Option<String>,
    #[cfg(target_os = "macos")]
    listening: bool,
}
pub type SharedLinks = Arc<Mutex<Links>>;

// Consume the explicit launch request once, even if the webview is reloaded.
// A regular launch and subsequent trips back from the player grant nothing.
#[tauri::command]
pub fn take_codex_request() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static TAKEN: AtomicBool = AtomicBool::new(false);
    cfg!(target_os = "macos")
        && !TAKEN.swap(true, Ordering::Relaxed)
        && std::env::args_os().any(|arg| arg == "--pair-codex")
}

// A local user can opt in to sharing this session with the installed
// adapter. Keep the bearer in memory, out of process arguments and config.
#[cfg(target_os = "macos")]
fn listen_for_codex(app: &AppHandle, links: SharedLinks) -> Result<(), String> {
    use std::fs;
    use std::io::Write;
    use std::os::unix::{
        fs::{DirBuilderExt, FileTypeExt, PermissionsExt},
        net::UnixListener,
    };

    let cache = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    let dir = cache.join("codex");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)
        .map_err(|e| e.to_string())?;
    let meta = fs::symlink_metadata(&dir).map_err(|e| e.to_string())?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err("Codex pairing needs a private directory".into());
    }
    let path = dir.join("session.sock");
    // We already own the loopback port. A prior app exit may leave a socket
    // node here, but never replace a normal file or a link.
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_socket()) {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    let listener = UnixListener::bind(path).map_err(|e| e.to_string())?;
    thread::spawn(move || {
        for mut client in listener.incoming().flatten() {
            let token = links.lock().ok().and_then(|state| state.codex.clone());
            if let Some(token) = token {
                let _ = client.write_all(token.as_bytes());
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub fn connect_agent(
    app: AppHandle,
    links: State<'_, SharedLinks>,
    channel: Channel<Value>,
    edit: bool,
) -> Result<Value, String> {
    start_agent_service(app, links.clone())?;
    let token = Uuid::new_v4().simple().to_string();
    let mut state = links.lock().map_err(|_| "Agent state unavailable")?;
    state.channels.insert(fingerprint(&token), (channel, edit));
    Ok(json!({"token":token,"url":format!("http://{}/mcp",address())}))
}

#[tauri::command]
pub fn disconnect_agent(links: State<'_, SharedLinks>, token: Option<String>) {
    let mut state = links.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(target_os = "macos")]
    if token.is_none() {
        state.codex = None;
        state.legacy_key = None;
    }
    if let Some(token) = token {
        state.channels.remove(&fingerprint(&token));
    } else {
        state.channels.clear();
        state.pending.clear();
    }
}

#[tauri::command]
pub fn answer_agent(links: State<'_, SharedLinks>, id: String, result: Value) {
    if let Some(reply) = links
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pending
        .remove(&id)
    {
        let _ = reply.send(result);
    }
}

#[cfg(target_os = "macos")]
pub fn attach(links: &SharedLinks, token: &str, channel: Channel<Value>, edit: bool) {
    links
        .lock()
        .unwrap()
        .channels
        .insert(token.to_string(), (channel, edit));
}
#[cfg(target_os = "macos")]
pub fn attach_legacy(app: &AppHandle, links: &SharedLinks, token: &str) -> Result<(), String> {
    let mut state = links.lock().unwrap();
    if !state.listening {
        listen_for_codex(app, links.clone())?;
        state.listening = true;
    }
    state.codex = Some(Uuid::new_v4().simple().to_string());
    state.legacy_key = Some(token.into());
    Ok(())
}
#[cfg(target_os = "macos")]
pub fn detach(links: &SharedLinks, token: &str) {
    let mut state = links.lock().unwrap();
    if state.legacy_key.as_deref() == Some(token) {
        state.codex = None;
        state.legacy_key = None
    }
    state.channels.remove(token);
}
#[tauri::command]
pub fn start_agent_service(app: AppHandle, links: State<'_, SharedLinks>) -> Result<(), String> {
    let mut state = links.lock().map_err(|_| "Agent state unavailable")?;
    if state.started {
        return Ok(());
    }
    let server =
        Arc::new(Server::http(address()).map_err(|e| format!("本地 MCP 服务无法启动。{e}"))?);
    #[cfg(target_os = "macos")]
    crate::clients::local::listen(&app.config().identifier, links.inner().clone())?;
    for _ in 0..4 {
        let server = server.clone();
        let shared = links.inner().clone();
        let app = app.clone();
        thread::spawn(move || {
            for mut req in server.incoming_requests() {
                let (status, data) = dispatch(&mut req, &shared, &app)
                    .unwrap_or_else(|(status, e)| (status, json!({"ok":false,"error":e})));
                let mut response = Response::from_string(if status == 202 {
                    String::new()
                } else {
                    data.to_string()
                })
                .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
                .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
                .with_status_code(status);
                if status == 405 {
                    response.add_header(Header::from_bytes("Allow", "POST").unwrap());
                }
                let _ = req.respond(response);
            }
        });
    }
    state.started = true;
    Ok(())
}

type HttpResult = Result<(u16, Value), (u16, &'static str)>;
fn dispatch(request: &mut Request, links: &SharedLinks, _app: &AppHandle) -> HttpResult {
    let headers = request.headers();
    if headers
        .iter()
        .any(|h| h.field.equiv("Origin") || h.field.equiv("Sec-Fetch-Site"))
        || !headers
            .iter()
            .any(|h| h.field.equiv("Host") && h.value.as_str() == address())
    {
        return Err((403, "INVALID_ORIGIN"));
    }
    let path = request.url().to_owned();
    if request.method() == &Method::Get && path == "/.well-known/voxlet-desktop.json" {
        let mut info = json!({
            "name":"voxlet-desktop","version":1,"transport":"streamable-http",
            "url":format!("http://{}/mcp",address()),"auth":"bearer",
            "instructions":"Request a temporary link from the desktop user."
        });
        if cfg!(target_os = "macos") {
            info["pair"] = json!("/v1/pair");
            info["instructions"]=json!("POST a JSON name to /v1/pair. Keep token private and match code on desktop within 120 seconds. Only approved clients can call tools.");
        }
        return Ok((200, info));
    }
    let mcp = path == "/mcp";
    let invite = cfg!(target_os = "macos") && path == "/v1/pair";
    let composition = path == "/v1/compose";
    if !(mcp || invite || composition || path == "/v1/world") {
        return Err((404, "NOT_FOUND"));
    }
    if request.method() != &Method::Post {
        return Err((405, "METHOD_NOT_ALLOWED"));
    }
    if mcp
        && headers.iter().any(|h| {
            h.field.equiv("MCP-Protocol-Version") && !crate::mcp::supports(h.value.as_str())
        })
    {
        return Err((400, "UNSUPPORTED_PROTOCOL_VERSION"));
    }
    if (mcp || invite)
        && !headers.iter().any(|h| {
            h.field.equiv("Content-Type")
                && h.value
                    .as_str()
                    .split(';')
                    .next()
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"))
        })
    {
        return Err((415, "EXPECTED_JSON"));
    }
    let token = headers
        .iter()
        .find(|h| h.field.equiv("Authorization"))
        .and_then(|h| h.value.as_str().strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned();
    let mut key = fingerprint(&token);
    #[cfg(target_os = "macos")]
    {
        let guard = links.lock().unwrap();
        if guard.codex.as_ref() == Some(&token) {
            if let Some(legacy) = &guard.legacy_key {
                key = legacy.clone();
            }
        }
    }
    let token = key;
    let access = links.lock().unwrap().channels.get(&token).map(|c| c.1);
    if !mcp && !invite && access.is_none() {
        return Err((401, "UNAUTHORIZED"));
    }
    if composition && access != Some(true) {
        return Err((403, "FORBIDDEN"));
    }
    // JSON string escaping in the MCP envelope can double the document size.
    let limit = if mcp && access == Some(true) {
        34 * 1024 * 1024
    } else if composition {
        16 * 1024 * 1024
    } else {
        16384
    };
    if request.body_length().is_some_and(|n| n == 0 || n > limit) {
        return Err((413, "INVALID_SIZE"));
    }
    let mut buffer = Vec::new();
    request
        .as_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut buffer)
        .map_err(|_| (400, "BAD_REQUEST"))?;
    if buffer.len() > limit {
        return Err((413, "INVALID_SIZE"));
    }
    let body: Value = serde_json::from_slice(&buffer).map_err(|_| (400, "INVALID_JSON"))?;
    #[cfg(target_os = "macos")]
    if invite {
        return crate::clients::invite(_app, &body).map(|v| (200, v));
    }
    if mcp {
        if body["method"] == "tools/call" && access.is_none() {
            return Err((401, "PAIRING_REQUIRED"));
        }
        if body["method"] == "tools/list" && access.is_some() {
            let _ = send(links, &token, json!({"method":"capabilities"}));
        }
        return Ok(
            match crate::mcp::rpc(&body, |command| {
                send(links, &token, command).unwrap_or_else(|(_, e)| json!({"ok":false,"error":e}))
            }) {
                Some(v) => (200, v),
                None => (202, Value::Null),
            },
        );
    }
    if composition && (body["method"] != "act" || body["command"]["op"] != "compose") {
        return Err((400, "EXPECTED_COMPOSE"));
    }
    send(links, &token, body).map(|v| (200, v))
}

pub fn send(links: &SharedLinks, token: &str, body: Value) -> Result<Value, (u16, &'static str)> {
    let state = || links.lock().unwrap_or_else(|e| e.into_inner());
    let (channel, edit) = state()
        .channels
        .get(token)
        .cloned()
        .ok_or((401, "UNAUTHORIZED"))?;
    let large = body["method"] == "act" && body["command"]["op"] == "compose";
    if large && !edit {
        return Err((403, "FORBIDDEN"));
    }
    let limit = if large { 16 * 1024 * 1024 } else { 16384 };
    if body.to_string().len() > limit {
        return Err((413, "INVALID_SIZE"));
    }
    let id = Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel();
    state().pending.insert(id.clone(), tx);
    let sent = channel.send(json!({"id":id,"body":body}));
    let result = sent
        .ok()
        .and_then(|_| rx.recv_timeout(Duration::from_secs(15)).ok());
    let mut current = state();
    current.pending.remove(&id);
    if !current.channels.contains_key(token) {
        return Err((401, "REVOKED"));
    }
    result.ok_or((504, "NO_RECEIPT"))
}
