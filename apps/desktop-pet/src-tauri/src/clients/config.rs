// Only patch our own registration. Reject damaged files or someone else's
// server using the same alias, and retain a private copy before replacing it.
use super::Pair;
use serde_json::{json, Value};
use std::{
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use toml_edit::{value, Array, DocumentMut, Item, Table};
use uuid::Uuid;

const NAME: &str = "voxlet-desktop";
pub const CLIENTS: [&str; 3] = ["Codex", "Claude", "Cursor"];

pub fn location(home: &Path, name: &str) -> Result<PathBuf, String> {
    Ok(match name {
        "Codex" => home.join(".codex/config.toml"),
        "Claude" => home.join("Library/Application Support/Claude/claude_desktop_config.json"),
        "Cursor" => home.join(".cursor/mcp.json"),
        _ => return Err("不支持该客户端".into()),
    })
}

pub fn installed(home: &Path, name: &str) -> bool {
    let apps = match name {
        "Codex" => &["Codex.app", "ChatGPT.app"][..],
        "Cursor" => &["Cursor.app"][..],
        "Claude" => &["Claude.app"][..],
        _ => return false,
    };
    location(home, name).is_ok_and(|p| p.exists())
        || apps.iter().any(|file| {
            Path::new("/Applications").join(file).exists()
                || home.join("Applications").join(file).exists()
        })
}

pub fn entry(exe: &str, id: &str) -> Value {
    json!({"command":exe,"args":["--mcp"],"env":{"VOXLET_LINK_ID":id}})
}

fn managed(
    command: &str,
    first: &str,
    second: &str,
    id: Option<&str>,
    prior: Option<&str>,
) -> bool {
    (command.ends_with("/voxlet-desktop-pet") && first == "--mcp" && id.is_some() && id == prior)
        || ((command == "node" || command.ends_with("/node"))
            && first.ends_with("/Voxlet Desktop Pet.app/Contents/Resources/desktop-mcp.mjs")
            && second == "--codex")
}

fn update(
    original: &str,
    pair: &Pair,
    prior: Option<&str>,
    new: Option<&Value>,
) -> Result<String, String> {
    let conflict = "同名工具并非此应用创建。原配置已保留。";
    if pair.name == "Codex" {
        let mut config = original
            .parse::<DocumentMut>()
            .map_err(|_| "Codex 配置无法解析，已保留原文件。")?;
        if new.is_none() && !config.contains_key("mcp_servers") {
            return Ok(original.into());
        }
        let mut parent = Table::new();
        parent.set_implicit(true);
        let servers = config
            .entry("mcp_servers")
            .or_insert(Item::Table(parent))
            .as_table_like_mut()
            .ok_or(conflict)?;
        if let Some(old) = servers.get(NAME) {
            let args = old.get("args").and_then(Item::as_array);
            let arg = |n| {
                args.and_then(|a| a.get(n))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
            };
            let id = old
                .get("env")
                .and_then(|e| e.get("VOXLET_LINK_ID"))
                .and_then(Item::as_str);
            if !managed(
                old.get("command").and_then(Item::as_str).unwrap_or(""),
                arg(0),
                arg(1),
                id,
                prior,
            ) {
                return Err(conflict.into());
            }
        }
        if let Some(v) = new {
            let t = servers
                .entry(NAME)
                .or_insert(Item::Table(Table::new()))
                .as_table_like_mut()
                .ok_or(conflict)?;
            let mut args = Array::new();
            args.push("--mcp");
            t.insert("command", value(v["command"].as_str().unwrap()));
            t.insert("args", value(args));
            let env = t
                .entry("env")
                .or_insert(Item::Table(Table::new()))
                .as_table_like_mut()
                .ok_or(conflict)?;
            for (k, x) in v["env"].as_object().unwrap() {
                env.insert(k, value(x.as_str().unwrap()));
            }
        } else {
            servers.remove(NAME);
        }
        Ok(config.to_string())
    } else {
        let mut config: Value = if original.is_empty() {
            json!({})
        } else {
            serde_json::from_str(original).map_err(|_| "配置无法解析，已保留原文件。")?
        };
        let servers = config
            .as_object_mut()
            .ok_or(conflict)?
            .entry("mcpServers")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or(conflict)?;
        if let Some(old) = servers.get(NAME) {
            if !managed(
                old["command"].as_str().unwrap_or(""),
                old["args"][0].as_str().unwrap_or(""),
                old["args"][1].as_str().unwrap_or(""),
                old["env"]["VOXLET_LINK_ID"].as_str(),
                prior,
            ) {
                return Err(conflict.into());
            }
        }
        if let Some(v) = new {
            let target = servers.entry(NAME).or_insert_with(|| json!({}));
            target["command"] = v["command"].clone();
            target["args"] = v["args"].clone();
            let env = target
                .as_object_mut()
                .ok_or(conflict)?
                .entry("env")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or(conflict)?;
            env.insert("VOXLET_LINK_ID".into(), v["env"]["VOXLET_LINK_ID"].clone());
        } else {
            servers.remove(NAME);
        }
        Ok(serde_json::to_string_pretty(&config).unwrap() + "\n")
    }
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => fs::read_to_string(path)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => Err("客户端配置路径不可写或为链接，已保留原文件。".into()),
    }
}
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
pub fn patch(
    path: &Path,
    pair: &Pair,
    prior: Option<&str>,
    new: Option<&Value>,
) -> Result<(), String> {
    let old = read(path)?;
    if old.is_none() && new.is_none() {
        return Ok(());
    }
    let next = update(old.as_deref().unwrap_or(""), pair, prior, new)?;
    if old.as_ref() == Some(&next) {
        return Ok(());
    }
    let parent = path.parent().ok_or("缺少配置目录")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let file = parent.join(format!(".voxlet-{}.tmp", Uuid::new_v4()));
    let result = (|| {
        write_private(&file, next.as_bytes()).map_err(|e| e.to_string())?;
        if let Some(orig) = &old {
            let backup = path.with_extension("before-voxlet.bak");
            if !backup.exists() {
                write_private(&backup, orig.as_bytes()).map_err(|e| e.to_string())?;
            }
        }
        if read(path)? != old {
            return Err("客户端正在更新配置，请重试。".into());
        }
        fs::rename(&file, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(file);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrade_session_adapter_once_without_changing_other_tools() {
        let pair = Pair::new("Codex");
        let old = r#"# existing
[mcp_servers.voxlet-desktop]
command = "/test/bin/node"
args = ["/Applications/Voxlet Desktop Pet.app/Contents/Resources/desktop-mcp.mjs", "--codex"]
startup_timeout_sec = 10
[mcp_servers.voxlet-desktop.env]
EXTRA = "custom"
[mcp_servers.other]
command = "other"
"#;
        let cfg = entry(
            "/Applications/Voxlet Desktop Pet.app/Contents/MacOS/voxlet-desktop-pet",
            &pair.id,
        );
        let new = update(old, &pair, None, Some(&cfg)).unwrap();
        let doc = new.parse::<DocumentMut>().unwrap();
        let server = &doc["mcp_servers"][NAME];
        assert_eq!(server["args"][0].as_str(), Some("--mcp"));
        assert_eq!(
            server["env"]["VOXLET_LINK_ID"].as_str(),
            Some(pair.id.as_str())
        );
        assert_eq!(server["env"]["EXTRA"].as_str(), Some("custom"));
        assert_eq!(server["startup_timeout_sec"].as_integer(), Some(10));
        assert_eq!(
            doc["mcp_servers"]["other"]["command"].as_str(),
            Some("other")
        );
        assert_eq!(
            new,
            update(&new, &pair, Some(&pair.id), Some(&cfg)).unwrap()
        );
        assert!(update(
            &old.replace("--codex", "--unknown"),
            &pair,
            None,
            Some(&cfg)
        )
        .is_err());
    }
    #[test]
    fn registration_preserves_other_clients_and_refuses_collisions() {
        for name in CLIENTS {
            let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
            let file = location(&dir, name).unwrap();
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let old = if name == "Codex" {
                "# keep\n[mcp_servers.other]\ncommand = 'other'\n"
            } else {
                r#"{"theme":"other","mcpServers":{"some":{"command":"other"}}}"#
            };
            fs::write(&file, old).unwrap();
            let pair = Pair::new(name);
            let e = entry(
                "/Applications/Voxlet Desktop Pet.app/Contents/MacOS/voxlet-desktop-pet",
                &pair.id,
            );
            patch(&file, &pair, None, Some(&e)).unwrap();
            let text = fs::read_to_string(&file).unwrap();
            assert!(text.contains("other") && text.contains(&pair.id));
            assert!(patch(&file, &pair, Some("unrelated"), Some(&e)).is_err());
            patch(&file, &pair, Some(&pair.id), Some(&e)).unwrap();
            assert_eq!(text, fs::read_to_string(&file).unwrap());
            patch(&file, &pair, Some(&pair.id), None).unwrap();
            assert!(!fs::read_to_string(&file).unwrap().contains(&pair.id));
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
