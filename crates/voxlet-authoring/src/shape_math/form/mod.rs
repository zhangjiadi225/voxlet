//! Static part-local proportions. A source-free design and its source bindings
//! use identical coordinates; neither a pose nor a sampled screen image is a rest shape.
mod attachment;
mod axis;
mod drawing;
mod surface;
#[cfg(test)]
mod tests;
mod trace;

use super::Candidate;
pub use attachment::Attachment;
use attachment::Design;
use axis::Axis;
pub use drawing::Drawing;
pub(crate) use drawing::NearestRows;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
pub use surface::Surface;
pub(crate) use trace::FormTrace;
use voxlet_compiler::entity::Document;

fn one() -> f64 {
    1.
}
fn unit_scales() -> [f64; 2] {
    [1., 1.]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub id: String,
    /// Signed distance down the design axis, in design units.
    pub at: f64,
    /// Fixed destination. The two endpoints default to their original distances.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    /// Relative weight on the segment ending here, between consecutive pins.
    #[serde(default = "one")]
    pub length_scale: f64,
    /// Reserve the preceding band's original size. Only translation is allowed.
    #[serde(default)]
    pub rigid_from_previous: bool,
    /// Lateral and front scales about the registered axis.
    #[serde(default = "unit_scales")]
    pub scale: [f64; 2],
    /// Lateral and front translations, applied after scaling.
    #[serde(default)]
    pub shift: [f64; 2],
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Position {
    Plane([f64; 2]),
    Space([f64; 3]),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landmark {
    pub id: String,
    pub point: Position,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Binding {
    Drawing(Drawing),
    Coverage(Drawing),
    Surface(Surface),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub stations: Vec<Station>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<Attachment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub landmarks: Vec<Landmark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Binding>,
}

impl Binding {
    pub(super) fn scope(&self) -> Value {
        match self {
            Self::Drawing(d) | Self::Coverage(d) => {
                json!({"basis":"source_only","rep":d.rep,"part":d.part,
                "action":voxlet_compiler::entity::REST,"tile":d.tile})
            }
            Self::Surface(s) => json!({"basis":"source_only","rep":s.source.rep,
                "part":s.source.part,"patch":s.source.patch}),
        }
    }
}

impl Request {
    fn design(&self) -> Result<(Design, Value), String> {
        let design = Design::new(self)?;
        if self.landmarks.len() > 4096 {
            return Err("form accepts up to 4096 landmarks per query".into());
        }
        let mut ids = BTreeSet::new();
        let mut mapped = Vec::with_capacity(self.landmarks.len());
        for l in &self.landmarks {
            if l.id.trim().is_empty() || !ids.insert(&l.id) {
                return Err("form needs unique nonempty landmark ids".into());
            }
            let p = match l.point {
                Position::Plane([x, h]) => DVec3::new(x, h, 0.),
                Position::Space(p) => p.into(),
            };
            let q = design.map(p)?.point;
            let to = match l.point {
                Position::Plane(_) => Position::Plane([q.x, q.y]),
                Position::Space(_) => Position::Space(q.to_array()),
            };
            mapped.push(json!({"id":l.id,"from":l.point,"to":to}));
        }
        let report = json!({"space":"design_right_down_optional_front",
            "stations":design.axis.0,"attachment":self.attachment,"landmarks":mapped});
        Ok((design, report))
    }

    pub fn geometry(&self) -> Result<Value, String> {
        if self.target.is_some() {
            return Err("a bound form requires an editable entity source".into());
        }
        Ok(self.design()?.1)
    }

    pub(super) fn propose(
        &self,
        doc: &Document,
        revision: &str,
        remaining: &mut usize,
    ) -> Result<Candidate, String> {
        self.propose_with_trace(doc, revision, remaining, None)
    }

    pub(super) fn propose_with_trace(
        &self,
        doc: &Document,
        revision: &str,
        remaining: &mut usize,
        trace: Option<(usize, &mut Option<FormTrace>)>,
    ) -> Result<Candidate, String> {
        let (design, mut evidence) = self.design()?;
        let (report, mutation) = match self.target.as_ref().ok_or("form trial requires a target")? {
            Binding::Drawing(d) => d.propose(doc, revision, &design.axis, trace)?,
            Binding::Coverage(d) => d.propose_coverage(doc, revision, &design.axis, trace)?,
            Binding::Surface(s) => s.propose(doc, revision, &design, remaining)?,
        };
        evidence["source"] = report;
        evidence["changed"] = json!(mutation.is_some());
        Ok(Candidate { evidence, mutation })
    }
}

pub(super) fn example() -> Value {
    json!({
        "stations":[
            {"id":"top","at":0},
            {"id":"rim","at":1,"to":1.2,"scale":[1.12,1.06]},
            {"id":"waist","at":2,"length_scale":0.8,"shift":[0.04,0]},
            {"id":"base","at":3}
        ],
        "landmarks":[{"id":"edge","point":[0.5,1]},{"id":"tip","point":[0,2,0.25]}]
    })
}
