// The authored scene has a reserved resident rig. Replace only that rig with
// the original courier, so furniture, lighting, camera and picking share one stage.
use tauri::ipc::{InvokeBody, Request, Response};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};

const MODEL: &[u8] = include_bytes!("../../src/art/visitor/starbridge.vxc");
fn decode(data: &[u8]) -> Result<VoxletWorldBundle, String> {
    VoxletWorldBundle::decode_vxc(data, &VoxletLimits::default()).map_err(|e| e.to_string())
}
fn assemble(room: Vec<u8>, colors: [Option<[u8; 3]>; 3]) -> Result<Vec<u8>, String> {
    let mut original = decode(MODEL)?;
    if colors.iter().any(Option::is_some) {
        let shell = &mut original.surfels[0];
        let skin = shell.skin.as_ref().ok_or("模型缺少骨骼权重")?;
        let zones: Vec<_> = skin
            .joint_palette
            .iter()
            .map(|i| {
                let bone = original.rigs[0].bones[*i as usize].id.as_str();
                if bone.starts_with("wing") {
                    colors[2]
                } else if bone.starts_with("plait") || bone.starts_with("bang") {
                    colors[1]
                } else if matches!(bone, "chest" | "hips")
                    || bone.starts_with("arm.")
                    || bone.starts_with("forearm.")
                {
                    colors[0]
                } else {
                    None
                }
            })
            .collect();
        for (point, weights) in shell.points.iter_mut().zip(&skin.influences) {
            let joints = weights[0].to_le_bytes();
            let parts = weights[1].to_le_bytes();
            let index = (0..4).max_by_key(|i| parts[*i]).unwrap();
            let Some(Some(rgb)) = zones.get(joints[index] as usize) else {
                continue;
            };
            let mut old = point[2].to_le_bytes();
            // Preserve painted texture, shadows, metalness and highlights.
            let light =
                (old[0] as f32 * 0.299 + old[1] as f32 * 0.587 + old[2] as f32 * 0.114) / 170.;
            for i in 0..3 {
                old[i] = (old[i] as f32 * 0.18 + rgb[i] as f32 * light * 0.82).round() as u8
            }
            point[2] = u32::from_le_bytes(old);
        }
    }
    if room.is_empty() {
        return original.encode_vxc().map_err(|e| e.to_string());
    }
    let mut world = decode(&room)?;
    let actor = world
        .actors
        .iter_mut()
        .find(|a| a.id == "resident")
        .ok_or("场景缺少伙伴位置")?;
    let rig = world
        .rigs
        .iter_mut()
        .find(|r| r.id == actor.rig_id)
        .ok_or("场景缺少伙伴骨骼")?;
    let mut body = original.actors.remove(0);
    body.id = actor.id.clone();
    body.rig_id = rig.id.clone();
    body.initial_position = actor.initial_position;
    body.scale = actor.scale;
    body.initial_yaw = actor.initial_yaw;
    *actor = body;
    *rig = original.rigs.remove(0);
    rig.id = actor.rig_id.clone();
    let mut binding = original.surfel_bindings.remove(0);
    let mut skin = original.surfels.remove(0);
    skin.id = "@voxlet/starbridge".into();
    binding.rig_id = rig.id.clone();
    binding.surfel_id = skin.id.clone();
    world.surfels.push(skin);
    world.surfel_bindings.push(binding);
    world
        .validate_limits(&VoxletLimits::default())
        .map_err(|e| e.to_string())?;
    world.encode_vxc().map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn mount_courier(request: Request<'_>) -> Result<Response, String> {
    let data = match request.body() {
        InvokeBody::Raw(bytes) => bytes.clone(),
        _ => return Err("无效场景".into()),
    };
    let colors = serde_json::from_str(
        request
            .headers()
            .get("x-voxlet-colors")
            .and_then(|s| s.to_str().ok())
            .unwrap_or("[null,null,null]"),
    )
    .map_err(|_| "无效颜色")?;
    tauri::async_runtime::spawn_blocking(move || assemble(data, colors).map(Response::new))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identical_skeleton_and_untouched_master() {
        let raw = decode(MODEL).unwrap();
        assert_eq!(raw.rigs[0].bones.len(), 75);
        assert_eq!(raw.surfel_bindings.len(), 1);
        let changed =
            decode(&assemble(vec![], [Some([20, 185, 80]), None, None]).unwrap()).unwrap();
        assert_ne!(raw.surfels[0].points, changed.surfels[0].points);
        assert_eq!(raw.surfels[0].skin, changed.surfels[0].skin);
        assert_eq!(raw.rigs[0].clips.len(), changed.rigs[0].clips.len());
    }
}
