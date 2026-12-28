use super::SchemaDoc;
use serde_json::{json, Value};

pub(super) const PLANES: SchemaDoc = SchemaDoc {
    kind: "planes",
    summary: "Reviewed planes and the local segmentation and inpainting provider contract",
    used_by: "voxlet entity segment art.png --parts planes.json --inpaint <executable> --id study --out target/study",
    schema,
    example: || json!({
        "protocol":"voxlet.planes/1",
        "parts":[
            {"id":"wall","role":"background"},
            {"id":"gate","role":"door","mask":"gate.png"}
        ],
        "targets":{"wall":"gate.png"}
    }),
};

fn schema() -> Value {
    let file = json!({"type":"string","minLength":1,"description":"Aligned PNG relative to the request directory. The HTTP adapter substitutes base64 PNG bytes."});
    let protocol = json!({"const":"voxlet.planes/1"});
    let targets = json!({"type":"object","minProperties":1,"additionalProperties":file,
        "description":"Part ID to write mask. White selects a missing pixel. Never overlap known pixels on that same layer."});
    let mut part = json!({"type":"object","required":["id","role"],"additionalProperties":false,
    "properties":{
        "id":{"type":"string","minLength":1},"role":{"type":"string"},"parent":{"type":"string"},
        "mask":file,"image":file,"channel":{"enum":["luma","alpha"],"default":"luma"},
        "pivot":{"type":"array","items":{"type":"number","minimum":0},"minItems":2,"maxItems":2},
        "tile_size":{"type":"integer","minimum":1,"maximum":65535}
    }});
    let parts = |item: &Value| {
        json!({"type":"array","minItems":1,"items":item,
        "description":"Back to front. A part with only a target uses the source outside that target."})
    };
    let manifest = json!({"type":"object","required":["protocol","parts","targets"],"additionalProperties":false,
        "properties":{"protocol":protocol,"parts":parts(&part),"targets":targets}});
    part["required"] = json!(["id", "role", "mask"]);
    let request = json!({"type":"object","required":["protocol","stage","source","size","options"],"additionalProperties":false,
        "properties":{"protocol":protocol,"stage":{"enum":["segment","inpaint"]},"source":file,
            "size":{"type":"array","items":{"type":"integer","minimum":1,"maximum":65535},"minItems":2,"maxItems":2},
            "options":{},"parts":parts(&part),"targets":targets},
        "if":{"properties":{"stage":{"const":"inpaint"}}},"then":{"required":["parts"]},
        "else":{"not":{"anyOf":[{"required":["parts"]},{"required":["targets"]}]}}});
    part["properties"].as_object_mut().unwrap().remove("image");
    json!({
        "$schema":"https://json-schema.org/draft/2020-12/schema","title":"voxlet.planes/1",
        "$defs":{
            "manifest":manifest,"request":request,
            "segmentReply":{"type":"object","required":["protocol","parts"],"additionalProperties":false,
                "properties":{"protocol":protocol,"parts":parts(&part),"targets":targets}},
            "inpaintReply":{"type":"object","required":["protocol","fills"],"additionalProperties":false,
                "properties":{"protocol":protocol,"fills":{"type":"object","additionalProperties":file}}}
        },
        "anyOf":[{"$ref":"#/$defs/manifest"},{"$ref":"#/$defs/request"},
            {"$ref":"#/$defs/segmentReply"},{"$ref":"#/$defs/inpaintReply"}]
    })
}
