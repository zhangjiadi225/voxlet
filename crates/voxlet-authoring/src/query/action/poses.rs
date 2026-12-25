//! A gesture may use a different frame number, shift and visibility in each
//! view. Only an unambiguous sequence of authored names can be exported.
use std::collections::BTreeMap;
use voxlet_compiler::{
    entity::{Document, Representation},
    pipelines::sprite::parts::{LayerKey, PixelArt},
};

pub(super) fn read(doc: &Document, action: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut sequences = BTreeMap::new();
    let mut views = 0;
    for (rep, source) in &doc.representations {
        let Representation::Pixels(art) = source else {
            continue;
        };
        views += 1;
        let mut seen = 0;
        for layer in &art.layers {
            let Some(keys) = layer.keys.get(action) else {
                continue;
            };
            // A named hold can select a nonzero drawing in another asset.
            if layer.poses.is_empty() && keys.iter().all(|k| *k == LayerKey::default()) {
                continue;
            }
            let part = &layer.part;
            let mut names = Vec::with_capacity(keys.len());
            for (beat, key) in keys.iter().enumerate() {
                let mut labels = layer.poses.iter().filter(|(_, k)| *k == key);
                let Some((label, _)) = labels.next() else {
                    return Err(format!(
                        "{rep}/{part}: name the local pixel pose at beat {beat}"
                    ));
                };
                if labels.next().is_some() {
                    return Err(format!(
                        "{rep}/{part}: ambiguous local pixel pose at beat {beat}"
                    ));
                }
                names.push(label.clone());
            }
            if views == 1 {
                sequences.insert(part.clone(), names);
            } else if sequences.get(part) != Some(&names) {
                return Err(format!(
                    "{rep}/{part}: inconsistent local pixel poses across views"
                ));
            }
            seen += 1;
        }
        if seen != sequences.len() {
            return Err(format!("{rep}: incomplete local pixel poses across views"));
        }
    }
    Ok(sequences)
}

pub(super) fn resolve(
    art: &PixelArt,
    rep: &str,
    part: &str,
    poses: &[String],
) -> Result<Vec<LayerKey>, String> {
    let layer = art
        .layers
        .iter()
        .find(|l| l.part == part)
        .ok_or_else(|| format!("{rep}/{part}: missing layer"))?;
    poses
        .iter()
        .enumerate()
        .map(|(beat, name)| {
            layer
                .poses
                .get(name)
                .copied()
                .ok_or_else(|| format!("{rep}/{part}: missing pose {name} at beat {beat}"))
        })
        .collect()
}
