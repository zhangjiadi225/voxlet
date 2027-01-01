//! Deterministic geometric authoring on immutable observations and source points.
//! Results are measurements or proposed, revision-bound edits, never playback state.
pub mod coordination;
mod deform;
pub mod form;
pub mod layer_profile;
mod linalg;
pub mod loft;
pub mod multiview;
pub mod posed;
mod profile;
pub mod project;
pub mod section_fit;
mod shell;
mod source;
pub(crate) use source::{map_disc, NEIGHBOR_CANDIDATES};
mod trial;
pub(crate) use trial::expand;
pub mod symmetry;
pub mod transport;
pub mod warp;

pub use deform::{
    coupling, Binding, Companion, Control, Deformation, EdgeGuard, Endpoint, Field, Mask, Step,
    Tolerance,
};
pub use profile::{Request as ProfileRequest, Sections};
pub use shell::{sphere::Refinement as SphereRefinement, Ellipsoid};
pub use source::{Region, Target};

use crate::guard::Mutation;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use voxlet_compiler::{
    entity::{Change, Document, Edit, Lock},
    pipelines::surface::{Material, OrientedPoint, Patch, Shape},
};

pub const EDIT_KINDS: &[&str] = &["deform", "warp", "loft", "form"];
pub const KINDS: &[&str] = &[
    "guide",
    "form",
    "layer_profile",
    "section_fit",
    "multiview",
    "loft",
    "project",
    "warp",
    "profile",
    "symmetry",
    "deform",
    "posed",
    "transport",
    "coupling",
    "coordination",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attach {
    pub rep: String,
    pub part: String,
    pub patch: String,
    pub material: Material,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Task {
    Guide {},
    Form {
        input: form::Request,
    },
    LayerProfile {
        input: layer_profile::Request,
    },
    SectionFit {
        input: section_fit::Request,
    },
    Multiview {
        input: multiview::Request,
    },
    Project {
        input: project::Request,
    },
    Coordination {
        input: coordination::Request,
    },
    Coupling {
        input: coupling::Request,
    },
    Posed {
        input: posed::Request,
    },
    Transport {
        input: transport::Request,
    },
    Symmetry {
        input: symmetry::Request,
    },
    Loft {
        input: loft::Request,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attach: Option<Attach>,
    },
    Warp {
        input: warp::Request,
    },
    Profile {
        input: ProfileRequest,
    },
    Deform {
        input: Deformation,
    },
}

impl Task {
    /// Pure geometry can run before an entity exists. Never synthesize a source revision.
    pub fn geometry(&self) -> Result<Value, String> {
        match self {
            Self::Guide {} => Ok(guide()),
            Self::Form { input } => input.geometry(),
            Self::SectionFit { input } => value(section_fit::solve(input)?),
            Self::Coordination { input } => coordination::geometry(input),
            Self::Multiview { input } => value(multiview::solve(input)?),
            Self::Project { input } => value(project::solve(input)?),
            Self::Loft {
                input,
                attach: None,
            } => value(loft::solve(input)?),
            Self::Warp { input } => value(warp::solve(input)?),
            _ => Err("this shape_math task requires an editable entity source".into()),
        }
    }

    pub(crate) fn on_source(&self, doc: &Document, revision: &str) -> Result<Value, String> {
        match self {
            Self::Form { input } if input.target.is_some() => {
                let mut remaining = voxlet_format::VoxletLimits::default().max_uncompressed_bytes;
                Ok(input.propose(doc, revision, &mut remaining)?.evidence)
            }
            Self::Profile { input } => profile::solve(input, doc, revision),
            Self::LayerProfile { input } => value(layer_profile::solve(input, doc)?),
            Self::Coupling { input } => coupling::solve(input, doc, revision),
            Self::Symmetry { input } => value(symmetry::solve(input, doc, revision)?),
            Self::Deform { input } => {
                let mut remaining = voxlet_format::VoxletLimits::default().max_uncompressed_bytes;
                let mut candidate = deform::solve(input, doc, revision, &[], &mut remaining)?;
                if let Some(edit) = &candidate.mutation {
                    if let Some(report) =
                        deform::combined(input, doc, revision, std::slice::from_ref(edit), 0)?
                    {
                        candidate.evidence["combined_edge_guard"] = report;
                    }
                }
                value(candidate)
            }
            Self::Warp { input } => value(warp::solve_document(input, doc)?),
            Self::Loft {
                input,
                attach: Some(attach),
            } => value(attach.propose(input, doc)?),
            _ => self.geometry(),
        }
    }
}

fn value(data: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(data).map_err(|e| e.to_string())
}

/// Generated edits coexist across representations even when their file limits reset.
pub(crate) fn charge_edit_bytes(remaining: &mut usize, bytes: usize) -> Result<(), String> {
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or("combined edit payloads exceed the workspace budget")?;
    Ok(())
}

#[derive(Serialize)]
struct Candidate {
    #[serde(flatten)]
    evidence: Value,
    mutation: Option<Mutation>,
}

impl Attach {
    fn propose(&self, input: &loft::Request, doc: &Document) -> Result<Candidate, String> {
        let model = source::surface(doc, &self.rep, &self.part)?;
        source::unlocked(doc, &self.part, Lock::Shape)?;
        source::unlocked(doc, &self.part, Lock::Color)?;
        self.material.validate()?;
        if self.patch.trim().is_empty()
            || matches!(self.patch.as_str(), "." | "..")
            || self.patch.contains(['/', '\\', ':', '\0'])
        {
            return Err("expected a valid patch id".into());
        }
        let node = &model.nodes[&self.part];
        if node.patches.contains_key(&self.patch) {
            return Err("choose an unused patch name".into());
        }
        let mesh = loft::solve(input)?;
        let points = mesh
            .ids
            .into_iter()
            .zip(mesh.positions)
            .zip(mesh.normals)
            .zip(mesh.radii)
            .map(|(((id, pos), normal), radius)| {
                (
                    id,
                    OrientedPoint {
                        pos,
                        normal,
                        radius,
                        material: None,
                    },
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        if points.len() != mesh.frames.len() * input.around {
            return Err("loft has inconsistent point identities".into());
        }
        let count = points.len();
        let source = Patch {
            center: [0.; 3],
            rotation_deg: [0.; 3],
            material: self.material,
            shape: Shape::Points { points },
            strokes: Vec::new(),
            spacing: None,
        };
        let mutation = Mutation {
            rep: self.rep.clone(),
            ops: vec![Edit {
                part: self.part.clone(),
                change: Change::AddPatch {
                    patch: self.patch.clone(),
                    source,
                },
            }],
        };
        Ok(Candidate {
            evidence: json!({"topology_id":mesh.topology_id,"space":"part_local_rest","points":count,
                "frames":mesh.frames,"warnings":mesh.warnings}),
            mutation: Some(mutation),
        })
    }
}

fn guide() -> Value {
    let target = json!({"rep":"<rep>","part":"<part>","patch":"<patch>","region":{"kind":"all"}});
    let shell = json!({"center":[0,0,0],"radii":[3,2,4]});
    let sections = json!({"origin":[0,0,0],"axis":[0,0,1],"front":[0,-1,0],
        "stations":[0,1],"half_width":0.1,"yaw_deg":[0,45,90],"disc_support":true,"reference":shell});
    json!({
        "kinds": KINDS,
        "space":"profile, deform, coupling and loft attach use unposed part-local coordinates. Coordination keeps each pose in its own space unless its camera explicitly shares a canvas. Bind measurements to revision.",
        "workflow":"Use layer_profile for source pixels. Design static proportions with form before posing. Reserve separate check views for section_fit. Use shape_trial with the matching base_revision for form with target, named deform, loft with attach, or warp with drawing. Use propose_calibration for calibration corrections. Queries never write or approve.",
        "examples":[
            {"kind":"form","input":form::example()},
            {"kind":"section_fit","input":section_fit::example()},
            {"kind":"layer_profile","input":{"rep":"<rep>","part":"<part>","rows":[1,2],"row_alpha_min":128}},
            {"kind":"multiview","input":multiview::example()},
            {"kind":"coordination","input":coordination::example()},
            {"kind":"loft","input":loft::example()},
            {"kind":"warp","input":warp::example()},
            {"kind":"project","input":project::example()},
            {"kind":"posed","input":{"rep":"<rep>","action":"<action>","times_ms":[0,150,300],
                "first":{"part":"<a>"},"second":{"part":"<b>"},"detail":"full"}},
            {"kind":"transport","input":{"rep":"<rep>","action":"<action>","part":"<part>","patch":"<patch>",
                "source_ms":0,"target_ms":150,"correction_limits":{"max_relative_gain":4},
                "points":[{"point_id":"<point_id>","vertex":1,"goal_world":[1,2,3],
                    "tangent_points":["<along>","<across>"]},{"point_id":"<along>"},{"point_id":"<across>"}]}},
            {"kind":"profile","input":{"target":target,"fit_sphere":true,"sphere_refine":{"normal_weight":0.2,"huber":0.1},
                "fit_ellipsoid":true,"sections":sections}},
            {"kind":"symmetry","input":{"reference":target,"target":target,"plane_origin":[0,0,0],
                "plane_normal":[1,0,0],"max_distance":1}},
            {"kind":"coupling","input":{"target":target,"axes":[
                {"param":"<first_scalar>","range":[0,1]},{"param":"<second_scalar>","range":[0,1]}],
                "edge_guard":{"min_ratio":0.4,"pairs":[[
                    {"patch":"<patch>","point_id":"<a>"},{"patch":"<patch>","point_id":"<b>"}]]}}},
            {"kind":"deform","input":{"target":target,"steps":[
                {"field":{"kind":"rotate","pivot":[0,0,0],"axis":[1,0,0],"degrees":12},
                "mask":{"kind":"ramp","from":[0,0,0],"to":[0,0,2]}}],"sections":sections}}
        ],
        "source_options":{
            "form_drawing":{"kind":"drawing","rep":"<rep>","part":"<part>","expected_tile":"<old>","tile":"<new>","origin":[32,0],"unit":16},
            "form_coverage":{"kind":"coverage","rep":"<rep>","part":"<part>","expected_tile":"<old>","tile":"<new>","origin":[32,0],"unit":16},
            "form_coverage_requirements":"Opt-in coverage provenance for Linear live layers only; requires a matching surface node and fails if coverage provenance cannot be retained within the workspace budget.",
            "form_surface":{"kind":"surface","source":target,"origin":[0,0,3],"right":[1,0,0],"down":[0,0,-1],"unit":1},
            "coordination":coordination::source_example(),
            "warp_drawing":{"rep":"<rep>","part":"<part>","action":"<action>","beat":0,"expected_tile":"<old>","tile":"<new>"},
            "loft_attach":{"rep":"<rep>","part":"<part>","patch":"<new_patch>","material":{"rgb":[180,180,180]}},
            "region":["all","points (ids)","selection (probe_region selection)","neighborhood (seed, radius)"],
            "deform_fields":["translate","rotate","stretch","drape","landmarks","bend","axial","wave","orbit","refit"],
            "deform_examples":[
                {"field":{"kind":"translate","delta":[0,0,1]}},
                {"field":{"kind":"stretch","pivot":[0,0,0],"axis":[0,0,1],"factor":0.85}},
                {"field":{"kind":"drape","pole":[0,0,0],"normal":[0,-1,0],"radius":8}},
                {"field":{"kind":"bend","pivot":[0,0,0],"axis":[0,0,1],"toward":[0,-1,0],"length":12,"degrees":45,"preserve_volume":true}},
                {"field":{"kind":"axial","pivot":[0,0,0],"axis":[0,0,1],"length":12,"degrees":35,"end_scale":0.75}},
                {"field":{"kind":"wave","origin":[0,0,0],"axis":[0,0,1],"direction":[1,0,0],"amplitude":0.3,"wavelength":8,"cycles":1,"phase_deg":0}},
                {"field":{"kind":"orbit","shell":shell,"axis":[1,0,0],"degrees":20}},
                {"field":{"kind":"refit","from":shell,"to":{"center":[0,0,0],"radii":[3,2.5,4]}}},
                {"field":{"kind":"landmarks","radius":4,"controls":[{"from":[0,0,0],"to":[0,0.25,0]}]},
                    "mask":{"kind":"ellipsoid","center":[0,0,0],"radii":[2,2,3]}}
            ],
            "companions":[{"patch":"<second_patch>","region":{"kind":"all"},"anchors":["<layer_point>"]}],
            "min_blend_volume_ratio":0.0625,
            "edge_guard":{"min_ratio":0.4,"max_ratio":1.8},
            "edge_pair_example":{"min_ratio":0.6,"pairs":[[
                {"patch":"<patch>","point_id":"<a>"},
                {"patch":"<second_patch>","point_id":"<b>"}]]},
            "correction_limits":{"max_relative_gain":4,"max_local_delta":0.5,"max_residual_world":0.05},
            "deform_binding":{"param":"<existing_scalar>","end":1,"segments":3},
            "adaptive_binding":{"param":"<existing_scalar>","end":1,"segments":6,"tolerance":{"position":0.08,"normal_deg":5,"radius":0.02}},
            "deform_emit":"Set input.name to an unused target name to return a morph mutation. Otherwise only return observations."
        }
    })
}
