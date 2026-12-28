//! Optional scene-level staging for the same cast accepted by compose and MCP.
use serde_json::{json, Value};

pub(super) fn environment() -> Value {
    let ms = json!({"type":"integer","minimum":0,"maximum":u32::MAX});
    let ratio = json!({"type":"number","minimum":0,"maximum":1});
    let gain = json!({"type":"number","minimum":0,"maximum":8});
    let point = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}});
    let reveal = json!({"oneOf":[
        {"type":"object","required":["kind"],"additionalProperties":false,
            "properties":{"kind":{"const":"horizontal"}}},
        {"type":"object","required":["kind","from","to"],"additionalProperties":false,
            "properties":{"kind":{"const":"axis"},"from":point,"to":point}},
        {"type":"object","required":["kind","center","radius"],"additionalProperties":false,
            "properties":{"kind":{"const":"radial"},"center":point,"radius":{"type":"number","exclusiveMinimum":0.000001}}},
        {"type":"object","required":["kind","seed"],"additionalProperties":false,
            "properties":{"kind":{"const":"noise"},"seed":{"type":"integer","minimum":0,"maximum":u32::MAX}}},
        {"type":"object","required":["kind","size","values"],"additionalProperties":false,
            "description":"Row-major thresholds on the local XZ bounds, top row first. Supply width times height bytes.",
            "properties":{"kind":{"const":"mask"},"size":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1}},
                "values":{"type":"array","minItems":1,"items":{"type":"integer","minimum":0,"maximum":255}}}},
        {"type":"object","required":["kind","points"],"additionalProperties":false,
            "description":"Nearest position along a bind-space polyline, ordered by arc length.",
            "properties":{"kind":{"const":"path"},"points":{"type":"array","minItems":2,"maxItems":64,"items":point}}}
    ]});
    let surface = json!({"type":"object","additionalProperties":false,"required":["actor"],
        "properties":{"actor":{"type":"string"},"part":{"type":["string","null"],"description":"Bound rig bone. Omit for all surfaces of this actor."},
        "param":{"type":["string","null"],"description":"Resolved actor parameter overrides keyframed progress."},
        "trail":ratio,"reveal":reveal,
        "keys":{"type":"array","items":{"type":"object","required":["ms"],"additionalProperties":false,
            "properties":{"ms":ms,"progress":ratio,"glow":gain,"emission":gain,"flow":{"type":"number","description":"Phase in cycles."}}}}
    }});
    json!({"type":"object","properties":{"staging":{
        "type":"object","additionalProperties":false,
        "description":"Sample increasing keys on the scene clock. Zero duration holds the last key. Positive duration loops.",
        "properties":{"duration_ms":ms,
            "backdrop":{"type":["object","null"],"additionalProperties":false,"required":["actor","projection"],
                "properties":{"actor":{"type":"string","description":"Single-card actor."},"projection":{"enum":["screen","panorama"]}}},
            "lighting":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["ms","night"],
                "properties":{"ms":ms,"night":ratio,"intensity":gain}}},
            "surfaces":{"type":"array","items":surface}
        }
    }}})
}
