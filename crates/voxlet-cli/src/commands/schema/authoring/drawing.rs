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

pub(super) fn tile() -> Value {
    json!({"type":"object","required":["png"],"additionalProperties":false,
        "properties":{"png":{"type":"string","contentEncoding":"base64","contentMediaType":"image/png",
          "description":"Static RGBA8 PNG with sRGB or no profile."},
          "origin":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":65535}}}})
}

pub(super) fn extend_edits(schema: &mut Value) {
    let id = json!({"type":"string","minLength":1});
    let rgb = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":0,"maximum":255}});
    let operations = schema["properties"]["op"]["enum"].as_array_mut().unwrap();
    operations.extend([json!("edit_drawing"), json!("recolor_patch")]);
    let rules = schema["allOf"].as_array_mut().unwrap();
    rules.push(json!({"if":{"properties":{"op":{"const":"edit_drawing"}}},"then":{
        "description":"Live layer only. Copy a held drawing or use __rest at beat 0 for the static source. Existing named actions retain their old drawings on a rest edit. Read expected_tile from layer keys and frames. Loop endpoints stay paired. Source RGB edits preserve alpha.",
        "required":["op","part","action","beat","expected_tile","tile","change"],"additionalProperties":false,
        "properties":{"op":{"const":"edit_drawing"},"part":id,"action":id,"beat":{"type":"integer","minimum":0},
            "expected_tile":id,"tile":id,"change":{"oneOf":[
              {"type":"object","required":["kind","from","to"],"additionalProperties":false,
                "properties":{"kind":{"const":"recolor"},"from":rgb,"to":rgb}},
              {"type":"object","required":["kind","drawing"],"additionalProperties":false,
                "properties":{"kind":{"const":"replace"},"drawing":tile()}}
            ]}},
        "examples":[{"op":"edit_drawing","part":"bar","action":"swing","beat":1,"expected_tile":"a","tile":"blue",
            "change":{"kind":"recolor","from":[30,60,90],"to":[20,90,230]}}]
    }}));
    rules.push(json!({"if":{"properties":{"op":{"const":"recolor_patch"}}},"then":{
        "description":"Surface only. Set the base RGB of one named patch and all its explicit point materials. Preserve metallic, emission, existing strokes and, unless supplied, roughness.",
        "required":["op","part","patch","rgb"],"additionalProperties":false,
        "properties":{"op":{"const":"recolor_patch"},"part":id,"patch":id,"rgb":rgb,
            "roughness":{"type":"number","minimum":0,"maximum":1}},
        "examples":[{"op":"recolor_patch","part":"bar","patch":"rod","rgb":[28,47,90],"roughness":0.8}]
    }}));
}

#[test]
fn source_edit_examples_compile_and_obey_color_locks() {
    use voxlet_compiler::entity::{Document, Edit, Lock};
    let schema = super::edit_operation();
    for (op, rep, source) in [
        ("edit_drawing", "front", super::live_source_example()),
        ("recolor_patch", "solid", super::source_example()),
    ] {
        let mut doc: Document = serde_json::from_value(source).unwrap();
        let rule = schema["allOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|rule| rule["if"]["properties"]["op"]["const"] == op)
            .unwrap();
        let edit: Edit = serde_json::from_value(rule["then"]["examples"][0].clone()).unwrap();
        assert!(schema["properties"]["op"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!(op)));
        let next = doc.edited(rep, std::slice::from_ref(&edit)).unwrap();
        assert_ne!(doc.revision().unwrap(), next.revision().unwrap());
        doc.parts.get_mut("bar").unwrap().locked.insert(Lock::Color);
        assert!(doc.edited(rep, &[edit]).unwrap_err().contains("locked"));
    }
}
