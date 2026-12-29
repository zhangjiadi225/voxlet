// One tool protocol for the loopback server and the optional stdio launcher.
// Keep tool discovery independent of the current save and client startup order.
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

const GUIDE: &str = include_str!("../../skills/voxlet-desktop/SKILL.md");
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
pub fn supports(version: &str) -> bool {
    VERSIONS.contains(&version)
}

fn tools() -> Value {
    let text = json!({"type":"string"});
    let rev = json!({"type":"integer","minimum":0});
    let op = json!({"type":"string","pattern":"^[A-Za-z0-9_.-]{1,64}$"});
    let mut list = Vec::new();
    let mut add = |name: &str, desc: &str, p: Value, required: &[&str]| {
        list.push(json!({"name":name,"description":desc,"inputSchema":{
            "type":"object","properties":p,"required":required,"additionalProperties":false
        }}))
    };
    add("observe","Read the accepted world, revision, current companion, available activities and daily state.",json!({}),&[]);
    add(
        "capabilities",
        "Read active permissions, creation support and the full command schema.",
        json!({}),
        &[],
    );
    add(
        "guide",
        "Read the bundled desktop creation skill before creating or editing.",
        json!({}),
        &[],
    );
    add("act","Perform one interaction or propose a change for desktop review. Encode command as one JSON string following capabilities.commandSpec. Reuse operationId only for identical retries.",json!({"operationId":op,"baseRevision":rev,"command":{"type":"string","description":"One JSON command, for example {\"op\":\"perform\",\"actor\":\"resident\",\"action\":\"spin\"}"}}),&["operationId","baseRevision","command"]);
    add("perform","Play one available companion action such as spin, fly or read. Temporary, never changes the design.",json!({"action":text,"baseRevision":rev,"operationId":op}),&["action","baseRevision","operationId"]);
    add(
        "activity",
        "Signal a brief task state only, never send chat text. Does not train habits.",
        json!({"state":{"type":"string","enum":["thinking","coding","creating","waiting","done","error","idle"]}}),
        &["state"],
    );
    add(
        "status",
        "Check an edit or resolve an uncertain receipt.",
        json!({"operationId":op}),
        &["operationId"],
    );
    add(
        "frame",
        "Inspect only your own pending preview after it is ready.",
        json!({"operationId":op}),
        &["operationId"],
    );
    add(
        "withdraw",
        "Withdraw your own pending edit.",
        json!({"operationId":op}),
        &["operationId"],
    );
    add(
        "source",
        "Get an accepted asset or place by revision and exactly one id.",
        json!({"revision":rev,"asset":text,"place":text}),
        &["revision"],
    );
    add(
        "recall",
        "With explicit memory access, find relevant local preferences or events.",
        json!({"query":text}),
        &["query"],
    );
    add(
        "remember",
        "Propose an explicit preference. Requires memory permission and separate desktop approval.",
        json!({"text":text,"operationId":op,"baseRevision":rev}),
        &["text", "operationId", "baseRevision"],
    );
    json!({"tools":list})
}

fn result(data: Value) -> Value {
    if data["ok"] == true && data["mimeType"] == "image/png" {
        return json!({"content":[{"type":"image","mimeType":"image/png","data":data["data"]}]});
    }
    json!({"content":[{"type":"text","text":data.to_string()}],"isError":data["ok"]!=true})
}
fn call(params: &Value, send: impl Fn(Value) -> Value) -> Value {
    let name = params["name"].as_str().unwrap_or("");
    let mut args = params.get("arguments").cloned().unwrap_or(json!({}));
    if !args.is_object() {
        return result(json!({"error":"INVALID_ARGUMENTS"}));
    }
    match name {
        "guide" => {
            let caps = send(json!({"method":"capabilities"}));
            if caps["scopes"]["edit"] != true {
                return result(json!({"error":"CREATION_PERMISSION_REQUIRED"}));
            }
            return json!({"content":[{"type":"text","text":GUIDE}]});
        }
        "perform" | "remember" => {
            let key = if name == "perform" { "action" } else { "text" };
            let Some(field) = args.as_object_mut().unwrap().remove(key) else {
                return result(json!({"error":"INVALID_ARGUMENTS"}));
            };
            args["method"] = json!("act");
            args["command"] = if name == "perform" {
                json!({"op":"perform","actor":"resident","action":field})
            } else {
                json!({"op":"remember","text":field})
            };
        }
        "act" => {
            if let Some(s) = args["command"].as_str() {
                let Ok(command) = serde_json::from_str::<Value>(s) else {
                    return result(json!({"error":"INVALID_COMMAND_JSON"}));
                };
                args["command"] = command;
            }
            args["method"] = json!("act");
        }
        "observe" | "capabilities" | "recall" | "status" | "source" | "frame" | "withdraw"
        | "activity" => args["method"] = json!(name),
        _ => return result(json!({"error":"UNKNOWN_TOOL"})),
    }
    result(send(args))
}

pub fn rpc(req: &Value, send: impl Fn(Value) -> Value) -> Option<Value> {
    let id = &req["id"];
    let error = |code: i32, message: &str| {
        Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
    };
    if req["jsonrpc"] != "2.0" || !req.is_object() {
        return error(-32600, "Invalid request");
    }
    let Some(method) = req["method"].as_str() else {
        if req.get("result").is_some() || req.get("error").is_some() {
            return None;
        }
        return error(-32600, "Invalid request");
    };
    req.get("id")?;
    let params = &req["params"];
    let value = match method {
        "initialize" => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| supports(v))
                .unwrap_or(VERSIONS[0]);
            json!({"serverInfo":{"name":"voxlet-desktop","version":env!("CARGO_PKG_VERSION")},"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},"instructions":"Talk here. Observe first, check capabilities. For visual changes read guide. Keep the same dragon by omitting resident. Use activity for brief work cues. Edits and memories need desktop approval. Do not expose private notes or credentials."})
        }
        "ping" => json!({}),
        "tools/list" => tools(),
        "tools/call" => call(params, send),
        _ => return error(-32601, "Method not found"),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":value}))
}

// No shell, package manager or background daemon. Each call goes to the
// running desktop. A client that started first can still discover all tools.
#[cfg(target_os = "macos")]
pub fn stdio(service: &str) -> io::Result<()> {
    let id = std::env::var("VOXLET_LINK_ID").unwrap_or_default();
    let forward = |body: Value| {
        crate::clients::local::request(service, &id, body).unwrap_or_else(
            || json!({"ok":false,"error":"请打开 Voxlet，检查「连接与设置」中的授权。"}),
        )
    };
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(req) = serde_json::from_str::<Value>(&line?) else {
            writeln!(
                stdout,
                "{}",
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})
            )?;
            continue;
        };
        if req.get("id").is_none() {
            continue;
        }
        if req["method"] == "tools/list" {
            let _ = forward(json!({"method":"capabilities"}));
        }
        let reply = rpc(&req, forward);
        if let Some(reply) = reply {
            writeln!(stdout, "{reply}")?;
            stdout.flush()?
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mcp_public_schema_and_control() {
        let discover = rpc(
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
            |_| panic!(),
        )
        .unwrap();
        assert!(discover["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "act"));
        for (name, args) in [
            ("perform", json!({"action":"spin"})),
            (
                "act",
                json!({"command":"{\"op\":\"perform\",\"actor\":\"resident\",\"action\":\"spin\"}"}),
            ),
        ] {
            let r = call(&json!({"name":name,"arguments":args}), |b| {
                assert_eq!(b["command"]["op"], "perform");
                assert_eq!(b["method"], "act");
                json!({"ok":true})
            });
            assert_eq!(r["isError"], false);
        }
    }
}
