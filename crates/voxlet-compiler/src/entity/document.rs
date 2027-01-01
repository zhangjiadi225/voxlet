//! Inline, portable authoring input. Neither sources nor selectors depend on frame/point order.
use super::{supports_authoring_version, JointTrack};
use crate::media::storage::{check_id, content_hash};
use crate::pipelines::sprite::parts::PixelArt;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_format::{LoopMode, VoxletLimits};

pub const AUTHORING_VERSION: u32 = 5;
pub const REST: &str = voxlet_format::LiveLayers::REST_CLIP;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionProvenance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    pub template_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<String>,
    pub binding: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axis_flips: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translation_scales: BTreeMap<String, f32>,
    /// Per-target-part serialized digest captured at transfer time to detect local edits on upgrade.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub channel_digests: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(deserialize_with = "super::read_version")]
    pub schema_version: u32,
    pub entity_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(deserialize_with = "unique_names")]
    pub parts: BTreeMap<String, Part>,
    #[serde(default, deserialize_with = "unique_names")]
    pub actions: BTreeMap<String, Action>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub action_provenance: BTreeMap<String, ActionProvenance>,
    /// Imported sample addresses belong to the editable source, never the runtime rig.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_provenance: Option<crate::pipelines::mesh::ModelProvenance>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sockets: super::Sockets,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, super::ParamSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub drivers: BTreeMap<String, super::DriverSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub direction_variants: BTreeMap<String, super::DirectionVariantMap>,
    #[serde(deserialize_with = "unique_names")]
    pub representations: BTreeMap<String, Representation>,
}

/// A duplicate JSON object key would otherwise silently replace the drawing
/// or part to which already-authored links and local keys refer.
pub(crate) fn unique_names<'de, D, T>(d: D) -> Result<BTreeMap<String, T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Named<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Named<T> {
        type Value = BTreeMap<String, T>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an object with unique identifiers")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            let mut names = BTreeMap::new();
            while let Some(key) = map.next_key::<String>()? {
                if names.contains_key(&key) {
                    return Err(serde::de::Error::custom(format!(
                        "duplicate identifier {key}"
                    )));
                }
                names.insert(key, map.next_value()?);
            }
            Ok(names)
        }
    }
    d.deserialize_map(Named(std::marker::PhantomData))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Representation {
    Pixels(PixelArt),
    Surface(crate::pipelines::surface::SurfaceModel),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub role: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub side: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub locked: BTreeSet<Lock>,
    #[serde(default)]
    pub limits_deg: Option<[f32; 2]>,
}

impl Part {
    pub(crate) fn layer(role: &str, parent: Option<String>) -> Self {
        Self {
            role: role.into(),
            parent,
            side: None,
            tags: vec![],
            locked: BTreeSet::new(),
            limits_deg: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lock {
    Color,
    Shape,
    Motion,
}

/// The final beat defines duration. Independent keys never change the drawing clock.
/// Geometry and local joint axes are specific to each representation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub beats_ms: Vec<u32>,
    #[serde(default)]
    pub angles_deg: BTreeMap<String, Vec<f32>>,
    #[serde(default)]
    pub looped: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tracks: BTreeMap<String, JointTrack>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub representation_tracks: BTreeMap<String, BTreeMap<String, JointTrack>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub param_tracks: BTreeMap<String, Vec<super::ParamKey>>,
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub motion_links: BTreeMap<String, Vec<super::MotionLink>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub morph_tracks: BTreeMap<String, BTreeMap<String, Vec<super::ParamKey>>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub appearance_tracks: BTreeMap<String, BTreeMap<String, super::AppearanceTrack>>,
}

impl Action {
    pub fn duration_ms(&self) -> u32 {
        self.beats_ms.last().copied().unwrap_or_default()
    }

    /// A loop's terminal key closes the interpolation interval. At this
    /// instant playback is already on the first key of the next cycle.
    pub fn sampled_beat(&self, beat: usize) -> usize {
        if self.looped && self.beats_ms.len().checked_sub(1) == Some(beat) {
            0
        } else {
            beat
        }
    }

    pub(super) fn seam_peer(&self, beat: usize) -> Option<usize> {
        let last = self.beats_ms.len().checked_sub(1)?;
        (self.looped && (beat == 0 || beat == last)).then(|| last - beat)
    }

    pub(crate) fn mode(&self) -> LoopMode {
        if self.looped {
            LoopMode::Loop
        } else {
            LoopMode::Once
        }
    }

    pub(crate) fn angle(&self, rep: &str, part: &str, beat: usize) -> f32 {
        if let Some(angles) = self.angles_deg.get(part) {
            return angles[beat];
        }
        self.track(rep, part)
            .and_then(|track| track.angle_at(self.beats_ms[beat]))
            .unwrap_or_default()
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Selector {
    pub id: Option<String>,
    pub role: Option<String>,
    pub side: Option<String>,
    pub tag: Option<String>,
    pub under: Option<String>,
}

impl Document {
    /// Content ID for optimistic editing. This is neither an authorization token nor a signature.
    pub fn revision(&self) -> Result<String, String> {
        let encoded = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        Ok(format!("{:016x}", content_hash(&encoded)))
    }

    /// Freeze the expanded, target-local payload, not the donor's role or frame indices.
    pub fn transferred_channel_digest(&self, action: &str, part: &str) -> Result<String, String> {
        let clip = self.actions.get(action).ok_or("missing action")?;
        let local: BTreeMap<_, _> = clip
            .representation_tracks
            .iter()
            .filter_map(|(rep, tracks)| tracks.get(part).map(|track| (rep, track)))
            .collect();
        let layers: BTreeMap<_, _> = self
            .representations
            .iter()
            .filter_map(|(rep, source)| {
                let Representation::Pixels(art) = source else {
                    return None;
                };
                let keys = art
                    .layers
                    .iter()
                    .find(|l| l.part == part)?
                    .keys
                    .get(action)?;
                Some((rep, keys))
            })
            .collect();
        let bytes = serde_json::to_vec(&(
            &clip.beats_ms,
            clip.looped,
            clip.angles_deg.get(part),
            clip.tracks.get(part),
            local,
            layers,
            &clip.param_tracks,
        ))
        .map_err(|e| e.to_string())?;
        Ok(format!("{:016x}", content_hash(&bytes)))
    }

    pub fn part_order(&self) -> Result<Vec<&str>, String> {
        Selector::part_order(&self.parts)
    }

    pub fn select(&self, filter: &Selector) -> Result<Vec<&str>, String> {
        filter.matching(&self.parts)
    }

    pub fn unique_part(&self, filter: &Selector) -> Result<&str, String> {
        match self.select(filter)?.as_slice() {
            [id] => Ok(*id),
            [] => Err("selection matched no parts".into()),
            ids => Err(format!("ambiguous selection: {}", ids.join(", "))),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let limits = VoxletLimits::default();
        if !supports_authoring_version(self.schema_version) {
            return Err(format!(
                "unsupported entity schema_version {} (expected {AUTHORING_VERSION})",
                self.schema_version
            ));
        }
        if self.parts.is_empty()
            || self.parts.len() > u16::MAX as usize
            || self.representations.is_empty()
        {
            return Err("expected 1..65535 parts and at least one representation".into());
        }
        for id in std::iter::once(&self.entity_id)
            .chain(self.parts.keys())
            .chain(self.actions.keys())
            .chain(self.representations.keys())
        {
            check_id(id).map_err(|e| e.to_string())?;
        }
        if let Some(model) = &self.model_provenance {
            model.validate()?;
        }
        self.part_order()?;
        self.validate_sockets()?;
        for (id, part) in &self.parts {
            if part.role.trim().is_empty() {
                return Err(format!("{id}: missing role"));
            }
            if let Some([min, max]) = part.limits_deg {
                if !min.is_finite() || !max.is_finite() || min > 0.0 || max < 0.0 {
                    return Err(format!("{id}: joint limits must include the rest angle"));
                }
            }
        }
        let mut beats = 1usize;
        let mut extra_keys = 0usize;
        for (id, action) in &self.actions {
            let times = &action.beats_ms;
            if id == REST
                || times.len() < 2
                || action.duration_ms() < 16 // clip_time enforces a 16 ms minimum in the player
                || times[0] != 0
                || times.windows(2).any(|pair| pair[0] >= pair[1])
            {
                return Err(format!("{id}: reserved name or invalid action clock"));
            }
            beats = beats.saturating_add(times.len());
            extra_keys = extra_keys.saturating_add(self.validate_tracks(id, action)?);
            extra_keys = extra_keys.saturating_add(action.validate_links(self, id)?);
            for (part, angles) in &action.angles_deg {
                let joint = self
                    .parts
                    .get(part)
                    .ok_or_else(|| format!("{id}: unknown joint {part}"))?;
                if angles.len() != times.len() {
                    return Err(format!(
                        "{id}/{part}: expected {} angles, received {}",
                        times.len(),
                        angles.len()
                    ));
                }
                if action.looped {
                    let delta = angles[angles.len() - 1] - angles[0];
                    if !delta.is_finite() || (delta - 360. * (delta / 360.).round()).abs() > 1e-3 {
                        return Err(format!(
                            "{id}/{part}: loop endpoints must agree up to whole turns"
                        ));
                    }
                }
                for (beat, angle) in angles.iter().enumerate() {
                    if !angle.is_finite() {
                        return Err(format!("{id}/{part}: nonfinite angle at beat {beat}"));
                    }
                    if let Some([lo, hi]) = joint.limits_deg {
                        if *angle < lo || *angle > hi {
                            return Err(format!("{id}/{part}: limit violation at beat {beat}, {angle} outside [{lo}, {hi}] degrees"));
                        }
                    }
                }
            }
        }
        if beats > u16::MAX as usize
            || beats
                .saturating_mul(self.parts.len())
                .saturating_add(extra_keys)
                > limits.max_uncompressed_bytes / 128
        {
            return Err("motion data exceeds the frame or memory budget".into());
        }
        self.validate_drivers()?;
        for (name, rep) in &self.representations {
            if let Representation::Pixels(art) = rep {
                if let Some(live) = &art.live {
                    live.validate(self, art)
                        .map_err(|s| format!("{name}: {s}"))?;
                }
            }
        }
        Ok(())
    }
}

impl Selector {
    /// Parents must precede children in Voxlet rigs. Preserve stable lexical order among siblings.
    fn part_order(parts: &BTreeMap<String, Part>) -> Result<Vec<&str>, String> {
        let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut order = Vec::new();
        for (id, part) in parts {
            if let Some(parent) = &part.parent {
                if !parts.contains_key(parent) {
                    return Err(format!("{id}: unknown parent {parent}"));
                }
                children.entry(parent).or_default().push(id);
            } else {
                order.push(id.as_str());
            }
        }
        let mut i = 0;
        while i < order.len() {
            if let Some(next) = children.get(order[i]) {
                order.extend_from_slice(next);
            }
            i += 1;
        }
        if order.len() != parts.len() {
            return Err("part hierarchy contains a cycle".into());
        }
        Ok(order)
    }

    pub fn matching<'a>(&self, parts: &'a BTreeMap<String, Part>) -> Result<Vec<&'a str>, String> {
        let mut matches = Vec::new();
        let mut descendants = BTreeSet::<&str>::new();
        for id in Self::part_order(parts)? {
            let part = &parts[id];
            if let Some(root) = self.under.as_deref() {
                if id != root
                    && !part
                        .parent
                        .as_deref()
                        .is_some_and(|p| descendants.contains(p))
                {
                    continue;
                }
                descendants.insert(id);
            }
            if self.id.as_deref().is_none_or(|v| id == v)
                && self.role.as_deref().is_none_or(|v| part.role == v)
                && self
                    .side
                    .as_ref()
                    .is_none_or(|v| part.side.as_ref() == Some(v))
                && self.tag.as_ref().is_none_or(|v| part.tags.contains(v))
            {
                matches.push(id);
            }
        }
        Ok(matches)
    }
}
