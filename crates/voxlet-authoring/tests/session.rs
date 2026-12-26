use serde_json::{json, Value};
use voxlet_authoring::portable::{Output, Session};
use voxlet_compiler::entity::Document;

fn step(session: &mut Session, value: Value) -> Result<Output, String> {
    session.execute(serde_json::from_value(value).unwrap())
}

fn start(review: bool) -> (Session, String) {
    let source = json!({
        "schema_version":2,"entity_id":"sail","display_name":"帆 🟢",
        "parts":{"flag":{"role":"cloth"}},
        "actions":{"wind":{"beats_ms":[0,100,200],"angles_deg":{"flag":[0,5,0]}}},
        "representations":{"small":{"kind":"pixels","canvas":[12,12],"palette":{"x":"#ffeecc"},
            "layers":[{"part":"flag","offset":[2,3],"frames":[["xx","xx"]]}]},
            "solid":{"kind":"surface","spacing":1,"nodes":{"flag":{"axis":[0,1,0],"patches":{
                "front":{"shape":{"kind":"plane","size":[2,2]},"material":{"rgb":[220,180,90]}}
            }}}}}
    });
    let mut s = Session::default();
    let raw = source.to_string();
    let split = raw.find("帆").unwrap();
    let first = json!({"op":"append","sequence":0,"text":&raw[..split]});
    let last = json!({"op":"append","sequence":1,"text":&raw[split..]});
    assert!(step(&mut s, last.clone()).is_err());
    assert!(step(
        &mut s,
        json!({"op":"append","sequence":0,"text":"a","block":"../bad"})
    )
    .is_err());
    step(&mut s, first.clone()).unwrap();
    assert!(step(&mut s, first).is_err());
    assert!(step(&mut s, json!({"op":"open"})).is_err());
    assert_eq!(
        step(&mut s, last).unwrap().result["received_bytes"],
        raw.len()
    );
    assert!(step(&mut s, json!({"op":"open","revision":"stale"})).is_err());
    let result = step(
        &mut s,
        json!({"op":"open","policy":{"rules":{"visible":{
        "kind":"visible","rep":"small","action":"wind","part":"flag","min_pixels":1
    }},"visual_review":review}}),
    )
    .unwrap()
    .result;
    assert!(step(&mut s, json!({"op":"open"})).is_err());
    (s, result["revision"].as_str().unwrap().into())
}

fn shift(base: &str, x: i32) -> Value {
    json!({"op":"trial","base_revision":base,"changes":[{"rep":"small","ops":[
        {"part":"flag","op":"shift_layer","action":"wind","beat":1,"delta_px":[x,0]}
    ]}]})
}

#[test]
fn rejects_stale_steps_replays_and_exports_the_exact_accepted_generation() {
    let (mut s, base) = start(false);
    assert!(step(&mut s, shift("stale", 2)).is_err());
    let query = |r: &str| json!({"op":"query","revision":r,"request":{"op":"checks"}});
    let initial = step(&mut s, query(&base)).unwrap().result;
    let rejected = step(&mut s, shift(&base, 14)).unwrap().result;
    let bad = &rejected["candidate_revision"];
    assert_eq!(rejected["trial"]["eligible"], false);
    assert!(step(
        &mut s,
        json!({"op":"accept","base_revision":base,"candidate_revision":bad})
    )
    .is_err());
    assert_eq!(step(&mut s, query(&base)).unwrap().result, initial);
    assert!(step(&mut s, shift(&base, 1)).is_err());
    assert!(step(&mut s, json!({"op":"discard","candidate_revision":base})).is_err());
    step(&mut s, json!({"op":"discard","candidate_revision":bad})).unwrap();
    let changed = step(&mut s, shift(&base, 1)).unwrap().result;
    let candidate = changed["candidate_revision"].as_str().unwrap();
    assert_eq!(changed["trial"]["eligible"], true);
    assert_eq!(
        changed["trial"]["work"]["reused_representations"],
        json!(["solid"])
    );
    assert!(changed.get("candidate").is_none());
    let before = step(&mut s, query(candidate)).unwrap().result;
    assert!(step(
        &mut s,
        json!({"op":"accept","base_revision":"stale","candidate_revision":candidate})
    )
    .is_err());
    let accept = json!({"op":"accept","base_revision":base,"candidate_revision":candidate});
    let accepted = step(&mut s, accept.clone()).unwrap().result;
    assert_eq!(accepted["revision"], candidate);
    assert_eq!(
        accepted["work"]["rebuilt_representations"],
        json!(["small", "solid"])
    );
    assert!(step(&mut s, accept).is_err());
    assert!(step(&mut s, query(&base)).is_err());
    assert_eq!(step(&mut s, query(candidate)).unwrap().result, before);
    let export = step(&mut s, json!({"op":"export","revision":candidate})).unwrap();
    let source = &export.files[&format!("sources/{candidate}.json")];
    let restored: Document = serde_json::from_slice(source).unwrap();
    assert_eq!(export.files, restored.archive(None).unwrap().files);
    assert_eq!(
        export.result["checks"]["artifacts"],
        before["evidence"]["artifacts"]
    );
    let repair = step(
        &mut s,
        json!({"op":"repair","base_revision":candidate,"budget":1}),
    )
    .unwrap();
    assert!(repair.result["candidate_revision"].is_null());
    assert!(step(&mut s, shift(candidate, 1)).is_ok());
}

#[test]
fn review_cannot_be_bypassed_and_session_scene_checks_pin_the_source() {
    let (mut s, base) = start(true);
    let changed = step(&mut s, shift(&base, 1)).unwrap().result;
    let rev = &changed["candidate_revision"];
    assert_eq!(changed["trial"]["eligible"], true);
    assert_eq!(changed["requires_visual_review"], true);
    assert!(step(
        &mut s,
        json!({"op":"accept","base_revision":base,"candidate_revision":rev})
    )
    .is_err());
    for rep in ["small", "solid"] {
        let mut request = json!({"op":"scene","directory":"unit","revision":rev,"cast":{
           "id":"pair","assets":{"unit":{"directory":"unit","rep":rep,"revision":rev}},
           "actors":{"a":{"asset":"unit","position":[14,0,0]},"b":{"asset":"unit","position":[-14,0,0]}}
        },"inspection":{"times_ms":[0,100]}});
        let observed = step(&mut s, request.clone()).unwrap();
        assert!(observed.files.is_empty());
        assert_eq!(
            observed.result["inspection"]["samples"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        request["export"] = json!(true);
        assert_eq!(step(&mut s, request.clone()).unwrap().files.len(), 3);
        request["cast"]["assets"]["unit"]["require_approved"] = json!(true);
        assert!(step(&mut s, request.clone()).is_err());
        request["cast"]["assets"]["unit"]["require_approved"] = json!(false);
        request["cast"]["assets"]["unit"]["revision"] = json!(base);
        assert!(step(&mut s, request).is_err());
    }
}
