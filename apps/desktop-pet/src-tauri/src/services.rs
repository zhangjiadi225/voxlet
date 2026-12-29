//! Only the desktop settings panel can choose a provider. The agent protocol
//! has no network tool. Do not follow redirects or persist provider keys.
use serde_json::Value;
use std::time::Duration;
use tauri::Url;
use ureq::Agent;

#[tauri::command]
pub async fn companion_service(
    endpoint: String,
    route: String,
    key: String,
    body: Value,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || call(&endpoint, &route, &key, body))
        .await
        .map_err(|e| e.to_string())?
}

fn call(endpoint: &str, route: &str, key: &str, body: Value) -> Result<Value, String> {
    let mut url = Url::parse(endpoint).map_err(|_| "Invalid provider URL")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Use HTTPS or a loopback service".into());
    }
    let delete = route
        .strip_prefix("memories/")
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok());
    if !delete && !matches!(route, "memories" | "search") {
        return Err("Unsupported route".into());
    }
    url.set_path(&format!("{}/{}", url.path().trim_end_matches('/'), route));
    let config = Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(6)))
        .build();
    let agent: Agent = config.into();
    let response = if delete {
        let mut request = agent.delete(url.as_str());
        if !key.is_empty() {
            request = request.header("X-API-Key", key);
        }
        request.call()
    } else {
        let mut request = agent
            .post(url.as_str())
            .header("Content-Type", "application/json");
        if !key.is_empty() {
            request = request.header("X-API-Key", key);
        }
        request.send(body.to_string())
    };
    let mut response = response.map_err(|_| "Provider unavailable")?;
    if delete && (response.status().is_success() || response.status().as_u16() == 404) {
        return Ok(Value::Null);
    }
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let text = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_string()
        .map_err(|_| "Invalid provider response")?;
    serde_json::from_str(&text).map_err(|_| "Expected a JSON response".into())
}
