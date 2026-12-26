//! Bake only explicit equipment choices into the playback format. Geometry
//! remains shared. A missing entry inherits the template, null clears a socket.
use std::collections::BTreeMap;
use voxlet_format::VoxletWorldBundle;

pub type Equipment = BTreeMap<String, Option<String>>;

pub fn bind_equipment(
    world: &mut VoxletWorldBundle,
    choices: &BTreeMap<String, Equipment>,
) -> Result<(), String> {
    let ids: std::collections::BTreeSet<_> = world.actors.iter().map(|a| &a.id).collect();
    if let Some(id) = choices.keys().find(|id| !ids.contains(*id)) {
        return Err(format!("unknown actor '{id}'"));
    }
    let mut variants = BTreeMap::<(&str, &Equipment), String>::new();
    // Stage new bindings until all inputs have been checked, then publish together.
    let mut new_rigs = vec![];
    let mut new_bindings = vec![];
    let mut assignments = vec![];
    for (index, actor) in world.actors.iter().enumerate() {
        let Some(sockets) = choices.get(&actor.id).filter(|m| !m.is_empty()) else {
            continue;
        };
        let key = (actor.rig_id.as_str(), sockets);
        if let Some(variant) = variants.get(&key) {
            assignments.push((index, variant.clone()));
            continue;
        }
        let mut rig = world
            .rigs
            .iter()
            .find(|r| r.id == actor.rig_id)
            .ok_or_else(|| format!("missing rig {}", actor.rig_id))?
            .clone();
        for (socket, part) in sockets {
            let slot = rig
                .sockets
                .iter_mut()
                .find(|s| &s.id == socket)
                .ok_or_else(|| format!("{}: missing socket {socket}", actor.id))?;
            if let Some(part) = part {
                if !slot.allowed_parts.iter().any(|p| &p.id == part) {
                    return Err(format!("{}: unknown {socket} option {part}", actor.id));
                }
            }
            slot.default_part_id.clone_from(part);
        }
        let bytes = serde_json::to_vec(&key).map_err(|e| e.to_string())?;
        rig.id = format!(
            "{}.fit.{:016x}",
            actor.rig_id,
            voxlet_format::fnv1a_64(&bytes)
        );
        if world.rigs.iter().any(|r| r.id == rig.id) || variants.values().any(|id| *id == rig.id) {
            return Err(format!("conflicting equipment rig {}", rig.id));
        }
        for b in world
            .surfel_bindings
            .iter()
            .filter(|b| b.rig_id == actor.rig_id)
        {
            let mut binding = b.clone();
            binding.rig_id.clone_from(&rig.id);
            new_bindings.push(binding);
        }
        assignments.push((index, rig.id.clone()));
        variants.insert(key, rig.id.clone());
        new_rigs.push(rig);
    }
    for (i, variant) in assignments {
        world.actors[i].rig_id = variant;
    }
    world.rigs.extend(new_rigs);
    world.surfel_bindings.extend(new_bindings);
    Ok(())
}
