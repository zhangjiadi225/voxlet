//! JSON reply builder for interactive `voxlet rig-edit` sessions.

use serde::Serialize;
use serde_json::{Map, Number, Value};
use voxlet_sim::particle_rig::editing::source_color;

use super::protocol::Request;
use super::session::Session;

/// Builds a successful NDJSON reply payload from the current live editor and history state.
pub(super) fn make(s: &Session, req: &Request) -> Result<Value, String> {
    let actor = s.editor.actor();
    let rig = actor.rig();
    let time = Number::from_f64(s.editor.time())
        .ok_or_else(|| "failed serializing time: non-finite editor time".to_string())?;
    let wind = Number::from_f64(f64::from(s.driver.wind()))
        .ok_or_else(|| "failed serializing wind: non-finite driver wind".to_string())?;
    let blink = Number::from_f64(f64::from(s.driver.blink()))
        .ok_or_else(|| "failed serializing blink: non-finite driver blink".to_string())?;
    let mood = match s.driver.mood() {
        Some(name) => Value::String(name.to_string()),
        None => Value::Null,
    };

    let selection = match s.selection.as_ref() {
        None => Value::Null,
        Some(key) => {
            let rgba = source_color(actor, key)?;
            let projection = actor.project(key)?;
            let mut entry = Map::new();
            entry.insert("key".into(), to_value(key, "selection key")?);
            entry.insert("rgba".into(), to_value(rgba, "selection rgba")?);
            entry.insert(
                "projection".into(),
                to_value(projection, "selection projection")?,
            );
            Value::Object(entry)
        }
    };

    let mut map = Map::new();
    map.insert("ok".into(), Value::Bool(true));
    map.insert("asset".into(), Value::String(rig.asset().to_string()));
    map.insert("base".into(), Value::Number(Number::from(s.base)));
    map.insert("time".into(), Value::Number(time));
    map.insert("wind".into(), Value::Number(wind));
    map.insert("blink".into(), Value::Number(blink));
    map.insert("mood".into(), mood);
    map.insert("can_undo".into(), Value::Bool(s.history.can_undo()));
    map.insert("can_redo".into(), Value::Bool(s.history.can_redo()));
    map.insert("layers".into(), to_value(s.editor.layers(), "layers")?);
    map.insert("controls".into(), to_value(actor.controls(), "controls")?);
    map.insert("selection".into(), selection);

    match req {
        Request::Describe => {
            map.insert("size".into(), to_value(rig.size(), "size")?);
            map.insert("parts".into(), to_value(&s.parts, "parts")?);
            map.insert("channels".into(), to_value(rig.channels(), "channels")?);
            map.insert("presets".into(), to_value(rig.preset_names(), "presets")?);
        }
        Request::Locate { xy } => {
            let hit = actor.locate(*xy)?;
            map.insert("hit".into(), to_value(hit, "hit")?);
        }
        Request::Project { key } => {
            let projection = actor.project(key)?;
            map.insert("hit".into(), to_value(projection, "projection")?);
        }
        _ => {}
    }

    Ok(Value::Object(map))
}

fn to_value<T: Serialize>(value: T, label: &str) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| format!("failed serializing {label}: {e}"))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use serde_json::json;
    use voxlet_sim::particle_rig::{Intent, Rig, Values};

    use super::*;

    fn test_session() -> Session {
        let spec = json!({
            "asset": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "size": [4, 4],
            "local": [0, 0, 4, 4],
            "step": 1,
            "parts": ["", "body"],
            "channels": {
                "pose_x": [-1.0, 1.0],
                "blink_l": [0.0, 1.0],
                "blink_r": [0.0, 1.0]
            },
            "fields": [],
            "overlays": [],
            "presets": {
                "happy": { "pose_x": 0.8 },
                "calm": { "pose_x": -0.4 }
            },
            "visemes": {},
            "springs": []
        });
        let spec_bytes = serde_json::to_vec(&spec).expect("serialize test spec");
        let mut bytes = Vec::with_capacity(12 + spec_bytes.len() + 4 * 4 * 6);
        bytes.extend_from_slice(b"VXLRIG01");
        bytes.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&spec_bytes);
        bytes.extend_from_slice(&[255u8; 4 * 4 * 4]);
        for _ in 0..(4 * 4) {
            bytes.extend_from_slice(&1u16.to_le_bytes());
        }
        let rig = Arc::new(Rig::decode(&bytes).expect("decode test rig"));
        Session::new(rig, PathBuf::from("unused"), "0000000000000000".into())
    }

    #[test]
    fn describe_and_state_include_driver_fields_and_presets() {
        let mut session = test_session();

        let desc = make(&session, &Request::Describe).expect("describe reply");
        assert_eq!(desc["wind"], json!(0.0));
        assert_eq!(desc["blink"], json!(0.0));
        assert_eq!(desc["mood"], json!(""));
        assert_eq!(desc["presets"], json!(["calm", "happy"]));
        assert!(desc.get("render_id").is_none());

        let mut weights = Values::new();
        weights.insert("happy".into(), 1.0);
        session
            .driver
            .set(Intent {
                weights,
                ..Intent::default()
            })
            .expect("set happy preset");
        session.driver.set_wind(0.5).expect("set wind");
        session.driver.set_blink(0.75).expect("set blink");

        let matched = make(&session, &Request::State).expect("state reply with preset");
        assert_eq!(matched["wind"], json!(0.5));
        assert_eq!(matched["blink"], json!(0.75));
        assert_eq!(matched["mood"], json!("happy"));
        assert!(matched.get("presets").is_none());
        assert!(matched.get("render_id").is_none());

        let mut controls = Values::new();
        controls.insert("pose_x".into(), 0.25);
        session
            .driver
            .set(Intent {
                controls,
                ..Intent::default()
            })
            .expect("set mixed pose");
        session.driver.set_wind(-0.25).expect("set negative wind");
        session.driver.set_blink(0.0).expect("release blink");

        let mixed = make(&session, &Request::State).expect("state reply with mixed mood");
        assert!(mixed["mood"].is_null());
        assert_eq!(mixed["wind"], json!(-0.25));
        assert_eq!(mixed["blink"], json!(0.0));
    }
}
