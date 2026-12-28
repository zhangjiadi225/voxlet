use serde_json::{json, Value};

pub(super) fn schema() -> Value {
    let xyz = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}});
    let source = json!({"type":"object","additionalProperties":false,"required":["part"],
        "properties":{"part":{"type":"string"},"anchor":{"type":"string"},"offset":xyz},
        "description":"Source anchor (default pivot) plus an offset in source-part coordinates."});
    let radius =
        json!({"type":"number","exclusiveMinimum":0,"description":"In target-local units."});
    let param = json!({"type":"string","description":"Name of a declared action-writable scalar covering [0,1]."});
    json!({
        "type":"object",
        "description":"Surface representation to motion links. The compiler bakes each clip independently.",
        "additionalProperties":{"type":"array","minItems":1,"items":{"oneOf":[
            {"type":"object","additionalProperties":false,"required":["kind","source","target"],
             "properties":{"kind":{"const":"follow"},"source":source,"target":{"type":"string"},
                "target_anchor":{"type":"string"}},
             "description":"Translate the target to align its anchor (default pivot) to source."},
            {"type":"object","additionalProperties":false,"required":["kind","source","target","radius","param"],
             "properties":{"kind":{"const":"contact"},"source":source,"target":{"type":"string"},
                "target_anchor":{"type":"string"},"radius":radius,"falloff":{"type":"number","minimum":0},"param":param},
             "description":"Current proximity. One inside radius, fading linearly across optional falloff."},
            {"type":"object","additionalProperties":false,"required":["kind","source","target","path","radius","param"],
             "properties":{"kind":{"const":"trace"},"source":source,"target":{"type":"string"},
                "path":{"type":"array","minItems":2,"maxItems":64,"items":xyz},"radius":radius,"param":param},
             "description":"Accumulated arc-length fraction along ordered target-local points, starting at the first point."}
        ]}}
    })
}

#[cfg(test)]
#[test]
fn link_schema_matches_tagged_source_types() {
    use voxlet_compiler::entity::MotionLink;
    let root = super::live_source_schema();
    let links =
        &root["properties"]["actions"]["additionalProperties"]["properties"]["motion_links"];
    let variants = links["additionalProperties"]["items"]["oneOf"]
        .as_array()
        .unwrap();
    assert_eq!(variants.len(), 3);
    for branch in variants {
        let mut link = json!({"kind":branch["properties"]["kind"]["const"],"source":{"part":"a"},"target":"b"});
        for (k, v) in [
            ("radius", json!(1)),
            ("param", json!("p")),
            ("path", json!([[0, 0, 0], [1, 0, 0]])),
        ] {
            if branch["properties"].get(k).is_some() {
                link[k] = v;
            }
        }
        serde_json::from_value::<MotionLink>(link.clone()).unwrap();
        for field in branch["required"].as_array().unwrap() {
            let mut missing = link.clone();
            missing
                .as_object_mut()
                .unwrap()
                .remove(field.as_str().unwrap());
            assert!(serde_json::from_value::<MotionLink>(missing).is_err());
        }
    }
}
