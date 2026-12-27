//! Hand off the same editable input accepted by the native craft-pixel command.
use crate::commands::write_once;
use serde_json::{json, Value};
use std::{fs, path::Path};
use voxlet_compiler::{load_pixel_grid_recipe, PixelGridRecipe};

pub(super) fn input_schema() -> Value {
    let source = crate::commands::schema::pixel_grid_schema();
    let mut props = source["properties"].clone();
    props["world_height_voxels"]["minimum"] = json!(4);
    props["fps"]["minimum"] = json!(0.5);
    props["clips"]["items"]["properties"]["fps"]["minimum"] = json!(0.5);
    props["read_recipe_path"] = json!({"type":"string","minLength":1,
        "description":"Supply only this argument to read a local .json pixel-grid source as recipe."});
    props["out_recipe_path"] = json!({"type":"string","minLength":1,
        "description":"Keep an editable .json with resolved defaults. Use new paths for both source and optional .vxc. Exact retries are allowed."});
    props["out_vxc_path"] =
        json!({"type":"string","description":"Destination for the compiled .vxc bundle."});
    props["load_into_session"] = json!({"type":"boolean","default":true,
        "description":"Load the compiled scene for inspection with voxlet_render_view."});
    json!({"type":"object","additionalProperties":false,"properties":props,
        "if":{"required":["read_recipe_path"]},"then":{"maxProperties":1},
        "else":{"required":source["required"]}})
}

fn path_with_extension<'a>(value: &'a Value, extension: &str) -> Result<&'a Path, String> {
    value
        .as_str()
        .map(Path::new)
        .filter(|path| {
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
        })
        .ok_or_else(|| format!("expected a .{extension} file path"))
}

fn editable(recipe: &PixelGridRecipe) -> Result<Value, String> {
    let mut value = serde_json::to_value(recipe).map_err(|e| e.to_string())?;
    // Only compiler fields survive. Palette order must be stable across sessions.
    value.sort_all_objects();
    Ok(value)
}

pub(super) fn read(args: &Value) -> Result<Value, String> {
    if !args.as_object().is_some_and(|map| map.len() == 1) {
        return Err("supply read_recipe_path alone to reopen a pixel-grid source".into());
    }
    let path = path_with_extension(&args["read_recipe_path"], "json")?;
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err("read_recipe_path must point to an existing regular .json file".into());
    }
    let source = load_pixel_grid_recipe(path)
        .map_err(|_| "invalid pixel-grid source, expected a recipe with palette and frames")?;
    Ok(
        json!({"kind":"pixel_grid", "read_recipe_path":path, "recipe":editable(&source)?, "loaded":false}),
    )
}

pub(super) fn save(
    source: &Value,
    recipe: &PixelGridRecipe,
    output: Option<&Value>,
    compiled: &[u8],
) -> Result<(), String> {
    let path = path_with_extension(source, "json")?;
    let bundle = output.map(|v| path_with_extension(v, "vxc")).transpose()?;
    let bytes = serde_json::to_vec_pretty(&editable(recipe)?).map_err(|e| e.to_string())?;
    write_once(path, &bytes)?;
    if let Some(bundle) = bundle {
        write_once(bundle, compiled)
            .map_err(|e| format!("source retained at '{}', {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::mcp::{call_craft_pixel, McpSession};
    use voxlet_compiler::media::storage::ScratchDir;

    #[test]
    fn reopen_in_another_session_and_recolor_only_the_second_flash() {
        let temp = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let source = temp.path().join("v1.json");
        let bundle = temp.path().join("v1.vxc");
        let args = json!({
            "id":"signal","fps":8,"mirror_x":true,
            "palette":{"a":"#3399ee","b":"#88ffff","x":"#555555"},
            "frames":[["..","xx"],[".a","xx"],["..","xx"],[".a","xx"],[".b","xx"]],
            "clips":[{"id":"start","start_frame":0,"end_frame_incl":4,"fps":8,"looped":false}],
            "out_recipe_path":source,"out_vxc_path":bundle,"load_into_session":false
        });
        let first = |args: &Value| call_craft_pixel(&mut McpSession::default(), args);
        assert_eq!(first(&args)["isError"], false);
        let original = fs::read(&source).unwrap();
        let playback = fs::read(&bundle).unwrap();
        assert_eq!(first(&args)["isError"], false);
        let mut session = McpSession::default();
        let read = json!({"read_recipe_path":source});
        let reply = call_craft_pixel(&mut session, &read);
        assert_eq!(reply["isError"], false);
        assert!(session.sim.is_none());
        let payload: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let mut edit = payload["recipe"].clone();
        assert_eq!(edit["frames"], args["frames"]);
        assert_eq!(edit["clips"][0]["looped"], false);
        assert_eq!(edit["padding"], 1);
        assert_eq!(edit["mirror_x"], true);
        for key in ["out_vxc_path", "out_recipe_path", "load_into_session"] {
            assert!(edit.get(key).is_none());
        }
        edit["palette"]["y"] = json!("#ffab30");
        edit["frames"][3][0] = json!(".y");
        edit["out_recipe_path"] = json!(source);
        assert_eq!(call_craft_pixel(&mut session, &edit)["isError"], true);
        assert!(session.sim.is_none());
        let second = temp.path().join("v2.json");
        edit["out_recipe_path"] = json!(second);
        edit["out_vxc_path"] = json!(bundle);
        assert_eq!(call_craft_pixel(&mut session, &edit)["isError"], true);
        assert!(session.sim.is_none());
        edit["out_vxc_path"] = json!(temp.path().join("v2.vxc"));
        assert_eq!(call_craft_pixel(&mut session, &edit)["isError"], false);
        assert!(session.sim.is_some());
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(fs::read(&bundle).unwrap(), playback);
        let reopened = load_pixel_grid_recipe(&second).unwrap();
        assert_eq!(reopened.fps, 8.);
        assert!(!reopened.clips[0].looped);
        let clip = &session.bundle.as_ref().unwrap().rigs[0].clips[0];
        assert_eq!(clip.mode, voxlet_format::LoopMode::Once);
        assert_eq!(clip.tracks[0].keyframes.last().unwrap().frame_index, 4);
        assert_eq!(reopened.frames[1][0], ".a");
        assert_eq!(reopened.frames[3][0], ".y");
        assert_eq!(reopened.frames[4][0], ".b");
        assert_eq!(
            first(&json!({"read_recipe_path":source,"load_into_session":true}))["isError"],
            true
        );
        assert_eq!(first(&json!({"read_recipe_path":bundle}))["isError"], true);
    }
}
