//! Describe the source change without claiming that an action, policy rule
//! or camera has exercised it. Only a subsequent playback query can do that.
use super::Task;
use serde_json::{json, Value};
use voxlet_compiler::entity::{Document, MotionLink};

pub(super) fn describe(task: &Task, doc: &Document) -> Result<Value, String> {
    match task {
        Task::Form { input } => Ok(input.target.as_ref().ok_or("missing form binding")?.scope()),
        Task::Warp { input } => {
            let d = input.drawing.as_ref().ok_or("missing drawing scope")?;
            Ok(
                json!({"basis":"source_only","rep":d.rep,"part":d.part,"action":d.action,"tile":d.tile}),
            )
        }
        Task::Loft {
            attach: Some(a), ..
        } => Ok(json!({
            "basis":"source_only","rep":a.rep,"part":a.part,"patch":a.patch
        })),
        Task::Deform { input } => {
            let target = &input.target;
            let mut result =
                json!({"basis":"source_only","rep":target.rep,"part":target.part,"binding":null});
            let Some(binding) = &input.binding else {
                return Ok(result);
            };
            let param = &binding.param;
            let spec = doc.params.get(param).ok_or("missing bound scalar")?;
            let mut keyed = 0usize;
            let mut directed = 0usize;
            let mut first = None;
            let mut linked = 0usize;
            let mut first_link = None;
            for (name, action) in &doc.actions {
                if let Some(keys) = action.param_tracks.get(param) {
                    keyed += 1;
                    let toward = |value| {
                        if binding.end > spec.default_value {
                            value > spec.default_value
                        } else {
                            value < spec.default_value
                        }
                    };
                    if let Some(key) = keys.iter().find(|key| toward(key.value)) {
                        directed += 1;
                        first.get_or_insert((name, key.ms, key.value));
                    }
                }
                let drives = action.motion_links.get(&target.rep).is_some_and(|links|links.iter().any(|link| {
                    matches!(link, MotionLink::Contact{param:p,..}|MotionLink::Trace{param:p,..} if p==param)
                }));
                if drives {
                    linked += 1;
                    first_link.get_or_insert(name);
                }
            }
            result["binding"] = json!({
                "param":param,"start":spec.default_value,"end":binding.end,
                "allow_host":spec.allow_host,"allow_action":spec.allow_action,
                "keyed_actions":keyed,"actions_toward_end":directed,
                "first_key_toward_end":first.map(|(action,ms,value)|json!({"action":action,"ms":ms,"value":value})),
                "linked_actions":linked,"first_linked_action":first_link
            });
            Ok(result)
        }
        _ => Err("missing shape edit scope".into()),
    }
}
