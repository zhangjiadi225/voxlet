//! Discovery schema shared by the CLI and MCP. Live bindings and combined
//! draw budgets still require the checks performed by the renderer.
use serde_json::{json, Value};

fn vector(length: usize) -> Value {
    json!({"type":"array","items":{"type":"number"},"minItems":length,"maxItems":length})
}

fn track_kind() -> Value {
    let n = json!({"type":"number"});
    let pos = json!({"type":"number","exclusiveMinimum":0});
    let count = json!({"type":"integer","minimum":1});
    let unit = json!({"type":"number","minimum":0,"maximum":1});
    let v = vector(3);
    let source = json!({"type":"object","required":["kind"],"properties":{
        "kind":{"enum":["point","line","plane","model"]},"end":v,"u":v,"v":v,
        "asset":{"type":"string","description":"ID of a particle surface in the loaded scene."}
    }});
    json!({"type":"object","required":["kind"],"properties":{
        "kind":{"enum":["shadow","glow","beam","trail","burst","shockwave","field","preset"]},
        "motion":{"enum":["eclipse","transit","wind","ripple","sand","levitate","scan","breathe"]},
        "from":unit,"to":{"anyOf":[{"$ref":"#/$defs/anchor"},unit,{"type":"null"}],
            "description":"A phase for preset, an anchor for beam or field."},
        "source":source,"targetModel":{"type":["string","null"]},
        "count":count,"seed":{"type":"integer","minimum":0,"maximum":4294967295u32},
        "cycles":count,"ease":{"enum":["linear","smooth","in","out"]},
        "size":pos,"endSize":{"type":["number","null"]},"endColor":{"type":["integer","null"]},
        "endAlpha":{"type":["number","null"]},"material":{"enum":["disc","pixel","mist"]},
        "velocity":v,"acceleration":v,"wind":v,"curve":v,"flow":{"type":"boolean"},
        "spread":n,"turbulence":n,"attraction":n,"vortex":n,"stagger":unit,"release":unit,
        "glow":n,"width":pos,"length":pos,"radius":pos,"height":n,"light":v,"groundZ":n,
        "falloff":n,"historyMs":count,"breakDistance":pos
    }})
}

fn lighting() -> Value {
    let emitter = json!({"type":"object","required":["kind","count","colors"],"properties":{
        "kind":{"enum":["filaments","dust","rim","shell","streaks","release","fan","stars","gather"]},
        "count":{"type":"integer","minimum":1},"seed":{"type":"integer"},"samples":{"type":"integer"},
        "gain":{"type":"number"},"colors":{"type":"array","items":vector(3)},"controls":vector(4)
    }});
    let n = json!({"type":"number"});
    let flare = json!({"type":"object","required":["center","color","rays","glow"],"properties":{
        "center":vector(2),"color":vector(3),"rays":{"type":"array","items":vector(4),"maxItems":6},
        "glow":{"type":"array","items":vector(2),"minItems":2,"maxItems":2}
    }});
    let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":vector(3)});
    let atmosphere = json!({"type":"object","required":["intensity","power","gradient","horizon","cloud","penumbra","accents"],
        "properties":{"intensity":n,"power":n,"gradient":pair,"horizon":vector(3),"cloud":vector(3),"penumbra":pair,
            "accents":{"type":"array","minItems":3,"maxItems":3,"items":vector(3)}}});
    json!({"type":"object","required":["time","emitters"],"properties":{
        "time":n,"center":vector(2),"radius":n,"angle":n,"tilt":n,"stretch":n,"flatten":n,"collapse":n,
        "emitters":{"type":"array","items":emitter,"maxItems":8},"atmosphere":atmosphere,
        "flares":{"type":"array","items":flare,"maxItems":4}
    }})
}

pub(super) fn schema() -> Value {
    let anchor = json!({"type":"object","oneOf":[{"required":["world"]},{"required":["actor"]}],
        "properties":{"world":vector(3),"actor":{"type":"string"},"bone":{"type":"string"},
            "socket":{"type":"string"},"offset":vector(3)}});
    let ms = json!({"type":"integer","minimum":0});
    let unit = json!({"type":"number","minimum":0,"maximum":1});
    let track = json!({"type":"object","required":["durationMs","at","color","effect"],"properties":{
        "delayMs":ms,"durationMs":{"type":"integer","minimum":1},"fadeInMs":ms,"fadeOutMs":ms,
        "at":{"$ref":"#/$defs/anchor"},"color":{"type":"integer","minimum":0,"maximum":0xffffffu32},
        "alpha":unit,"depth":{"type":["number","null"],"minimum":0,"maximum":1},"effect":track_kind()
    }});
    let n = json!({"type":"number"});
    let grade = json!({"type":["object","null"],"properties":{
        "contrast":n,"saturation":n,"brightness":n,"sepia":unit,"crop":vector(4),
        "feather":vector(4),"frameFeather":vector(4),
        "shadows":{"type":"array","maxItems":3,"items":vector(3),"description":"[sigma in pixels, packed RGB, opacity]"}
    }});
    let field = json!({"type":["object","null"],"properties":{
        "tracks":{"type":"array","items":vector(7)},"anchors":{"type":"array","items":vector(2)},
        "diffusion":{"type":"array","items":vector(2),"maxItems":6},"referenceHeight":n,"response":n
    }});
    json!({"$schema":"https://json-schema.org/draft/2020-12/schema","title":"VoxletEffectCommandArray",
    "$defs":{"anchor":anchor},"type":"array","items":{"type":"object","required":["op"],"properties":{
        "op":{"enum":["play","cancel","clock","clear","grade","lightField","lightSample"]},
        "id":{"type":"string"},"startMs":ms,"timeMs":{"type":["integer","null"],"minimum":0},
        "grade":grade,"field":field,"sample":lighting(),"tracks":{"type":"array","minItems":1,"items":track}
    }}})
}
