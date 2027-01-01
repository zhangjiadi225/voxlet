//! Coordinate many controls across independent drawings, posed parts and views.
//! Every evaluation reuses the same full vector at all requested clip times.
//! Geometry, clip-only observations and hypothetical controls stay distinct.
mod channels;
mod coverage;
mod metrics;
pub mod pose;
mod scene;
pub mod sheet;
mod solver;
#[cfg(test)]
mod tests;

pub use channels::{Axis, Channel, Clock, EnvelopeKey, Interpolation, Limit, Signal, Term};
pub use coverage::{Search, Seek};
pub use metrics::{Constraint, Measure, Relative, SeamField};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{borrow::Borrow, collections::BTreeMap};
use voxlet_compiler::entity::{Document, Product};

type Values = BTreeMap<String, f32>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub axes: Vec<Axis>,
    /// Frozen clip values can feed control expressions without creating feedback.
    #[serde(default)]
    pub signals: BTreeMap<String, Signal>,
    /// Acyclic mappings in evaluation order, from controls to driver inputs.
    #[serde(default)]
    pub channels: Vec<Channel>,
    /// Optional restrictions in master control space, including simplex limits.
    #[serde(default)]
    pub limits: BTreeMap<String, Limit>,
    #[serde(default = "first_frame")]
    pub times_ms: Vec<u32>,
    #[serde(default)]
    pub poses: BTreeMap<String, pose::Group>,
    #[serde(default)]
    pub sheets: Vec<sheet::Group>,
    /// Virtual measurements, formed after posing and warping a single group.
    #[serde(default)]
    pub centroids: BTreeMap<String, BTreeMap<String, f64>>,
    pub constraints: Vec<Constraint>,
    /// Full independent reference for posed drawings, including their seams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Values>,
    /// Named scenarios override a subset of the starting vector.
    #[serde(default)]
    pub probes: BTreeMap<String, Values>,
    #[serde(default)]
    pub search: Search,
    /// A drawing edit can belong to just one of the observed times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal_ms: Option<u32>,
}

fn first_frame() -> Vec<u32> {
    vec![0]
}

fn name(id: &str) -> Result<(), String> {
    if id.trim().is_empty() || id.len() > 256 || id.contains('\0') {
        return Err("coordination needs nonblank IDs of at most 256 bytes".into());
    }
    Ok(())
}

fn one() -> f64 {
    1.
}

impl Request {
    fn validate(&self) -> Result<pose::SharedJoints<'_>, String> {
        if !(1..=32).contains(&self.times_ms.len())
            || !self.times_ms.windows(2).all(|p| p[0] < p[1])
        {
            return Err("provide 1..32 strictly increasing times_ms".into());
        }
        if !(1..=32).contains(&(self.poses.len() + self.sheets.len()))
            || self.probes.len() > 128
            || !(1..=1024).contains(&self.constraints.len())
        {
            return Err("provide 1..32 groups, 1..1024 constraints and at most 128 probes".into());
        }
        // Reserve detailed evidence before loading any products or duplicating
        // meshes. Even an unmarked piece can produce a report at every time.
        let mut points = self.centroids.len();
        let mut reports = 0usize;
        for group in self.poses.values() {
            points = points.saturating_add(group.markers.len());
        }
        for sheet in &self.sheets {
            points = points.saturating_add(sheet.seams.len());
            for p in &sheet.pieces {
                points = points.saturating_add(p.mesh.anchors.len());
                reports = reports.saturating_add(1 + p.follow.len());
            }
        }
        let times = self.times_ms.len();
        if !(1..=1024).contains(&points) || points.saturating_mul(times) > 8192 {
            return Err(
                "expected 1..1024 landmarks or seams and at most 8192 pairs with time".into(),
            );
        }
        if reports.saturating_mul(times) > 8192 {
            return Err("at most 8192 piece and follow reports across all times".into());
        }
        if self
            .proposal_ms
            .is_some_and(|t| self.sheets.is_empty() || !self.times_ms.contains(&t))
        {
            return Err("proposal_ms needs a sheet and one of times_ms".into());
        }
        for id in self.poses.keys().chain(self.probes.keys()) {
            name(id)?;
        }
        self.search.validate()?;
        pose::SharedJoints::new(&self.poses, &self.times_ms)
    }
}

pub(super) fn geometry(input: &Request) -> Result<Value, String> {
    if !input.poses.is_empty() {
        return Err("coordination poses require a compiled editable entity".into());
    }
    run(input, None, None, |_| {
        Err::<Product, _>("no source representation".into())
    })
}

pub(crate) fn solve<P: Borrow<Product>>(
    input: &Request,
    doc: &Document,
    revision: &str,
    load: impl Fn(&str) -> Result<P, String>,
) -> Result<Value, String> {
    run(input, Some(doc), Some(revision), load)
}

fn run<P: Borrow<Product>>(
    input: &Request,
    doc: Option<&Document>,
    revision: Option<&str>,
    load: impl Fn(&str) -> Result<P, String>,
) -> Result<Value, String> {
    let shared = input.validate()?;
    let mut controls = channels::Controls::new(input)?;
    let mut products = BTreeMap::new();
    let mut remaining = voxlet_format::VoxletLimits::default().max_uncompressed_bytes;
    for group in input.poses.values() {
        if !products.contains_key(&group.rep) {
            let product = load(&group.rep)?;
            pose::charge_product(&mut remaining, product.borrow())?;
            products.insert(group.rep.clone(), product);
        }
    }
    let mut scene = scene::Scene::new(input, &controls.names, doc, &products, &shared)?;
    controls.bind(&scene.bindings, doc)?;
    let metrics = metrics::Metrics::new(input, &scene.layout)?;
    coverage::run(input, revision, doc, &mut controls, &mut scene, &metrics)
}

pub(super) fn example() -> Value {
    json!({
        "axes":[
            {"name":"lift","range":[0,1],"start":0},
            {"name":"fold","range":[0,1],"start":0},
            {"name":"reach","range":[0,1],"start":0}
        ],
        "sheets":[{"canvas":"joint","size":[16,16],"pieces":[
            {"id":"root","mesh":{"positions":[[1,1],[1,9],[5,5]],"triangles":[[0,2,1]],
                "handles":[{"vertex":0,"target":[1,1]},{"vertex":1,"target":[1,9]}],
                "anchors":[{"id":"a","source":[5,5]}]},
             "controls":[{"vertices":[2],"factors":["lift"],"translate":[0.4,0]},
                         {"vertices":[2],"factors":["fold"],"translate":[0.4,0]}]},
            {"id":"tip","mesh":{"positions":[[5,5],[10,1],[10,9]],"triangles":[[0,1,2]],
                "handles":[{"vertex":1,"target":[10,1]},{"vertex":2,"target":[10,9]}],
                "anchors":[{"id":"b","source":[5,5]}]},
             "controls":[{"vertices":[0],"factors":["reach"],"translate":[-0.4,0]}]}
        ]}],
        "constraints":[{"id":"seam","measure":{"kind":"distance","points":["a","b"]},"range":[0,1],"scale":1}],
        "probes":{"fully_open":{"lift":1,"fold":1,"reach":1}},
        "search":{"axes":true,"strata":8}
    })
}

/// Source form for agents that can inspect an entity's declared drivers.
pub(super) fn source_example() -> Value {
    json!({
        "axes":[{"name":"<amount>","start":0.,"range":[-0.1,0.1]},
            {"name":"<existing_scalar_b>","range":[0,1],"start":0.25},
            {"name":"<existing_scalar_c>","range":[0,1],"start":0.5}],
        "times_ms":[0,100,200],
        "signals":{"base":{"pose":"rig","param":"<existing_scalar_a>"}},
        "channels":[{"name":"<existing_scalar_a>","terms":[
            {"factors":["base"]},
            {"factors":["<amount>"],"window":{"<existing_scalar_b>":[0.6,0.4],"<existing_scalar_c>":[0.7,0.3]}}
        ]}],
        "poses":{"rig":{"rep":"<rep>","action":"<action>","markers":{
            "base":{"part":"<first_part>","anchor":"<anchor>"},
            "tip":{"part":"<second_part>","particle":{"kind":"point","patch":"<patch>","point_id":"<point_id>"}}
        }}},
        "constraints":[{"id":"span","measure":{"kind":"distance","points":["base","tip"]},
            "relative":{"kind":"clip_ratio"},"range":[0.85,1.15],"scale":0.05}],
        "search":{"axes":true,"strata":8,"fit":64}
    })
}
