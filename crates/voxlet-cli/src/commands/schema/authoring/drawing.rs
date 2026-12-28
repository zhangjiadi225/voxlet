use serde_json::{json, Value};

pub(super) fn request() -> Value {
    let file = json!({"type":"string","minLength":1,"description":"Local path under the working directory."});
    let cell = json!({"type":"integer","minimum":0,"maximum":65535});
    let ms = json!({"type":"integer","minimum":0,"maximum":u32::MAX});
    let track = json!({"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}});
    let mark = json!({"type":"object","required":["slot","mask","rgb"],"additionalProperties":false,
        "properties":{"slot":cell,"mask":file,"rgb":{"type":"array","minItems":3,"maxItems":3,
            "items":{"type":"integer","minimum":0,"maximum":255}}}});
    let guide = json!({"type":"object","required":["kind","cells"],"additionalProperties":false,
        "description":"Copy selected cells into a reference strip. Null leaves a blank slot. Marks tint selected pixels in populated slots.",
        "properties":{"kind":{"const":"guide"},"cells":{"type":"array","minItems":1,"items":{"oneOf":[cell,{"type":"null"}]}},
            "marks":{"type":"array","items":mark}}});
    let repair = json!({"type":"object","required":["kind","cell","patch","mask"],"additionalProperties":false,
        "description":"Copy a cell-sized RGBA8 PNG patch through an opaque black and white mask. White selects, black protects.",
        "properties":{"kind":{"const":"repair"},"cell":cell,"patch":file,"mask":file}});
    let event = json!({"type":"object","required":["name","time_ms"],"additionalProperties":false,
        "properties":{"name":{"type":"string"},"time_ms":ms}});
    let contact = json!({"type":"object","required":["anchor","first","last"],"additionalProperties":false,
        "description":"Measure a planted anchor over inclusive clip pose indices. Supply cumulative origin offsets for that interval.",
        "properties":{"anchor":{"type":"string"},"first":cell,"last":cell,"travel_px":track}});
    let clip = json!({"type":"object","required":["action","cells","edges_ms"],"additionalProperties":false,
        "properties":{"action":{"type":"string"},"cells":{"type":"array","minItems":1,"items":cell},
            "edges_ms":{"type":"array","minItems":2,"items":ms,"description":"One increasing start per pose from zero, then the exclusive end."},
            "looped":{"type":"boolean"},"anchors":{"type":"object","additionalProperties":track},
            "events":{"type":"array","items":event},"contacts":{"type":"array","items":contact}}});
    let share = json!({"type":"object","required":["kind","clips"],"additionalProperties":false,
        "description":"Export the selected cells and public clip metadata to atlas.png, animation.json and standalone index.html. Contact measurements stay in the response.",
        "properties":{"kind":{"const":"share"},"clips":{"type":"array","minItems":1,"items":clip}}});
    json!({"type":"object","additionalProperties":false,"required":["mode","sheet","grid","source_id","output","task"],
        "properties":{"mode":{"const":"drawing"},"sheet":file,
            "grid":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1,"maximum":65535}},
            "group":{"enum":["alpha","rgba"]},"source_id":{"type":"string","description":"From sprite_plan for the same PNG, grid and group."},
            "output":file,"task":{"oneOf":[guide,repair,share]}}})
}
