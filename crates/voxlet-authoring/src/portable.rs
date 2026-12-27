//! Portable authoring for app sandboxes and workers. A host owns durable
//! versions and review. The protocol never accepts a host filesystem path.
mod session;
use crate::{
    guard::{Mutation, Policy, Trial},
    query::Query,
    scene::{Cast, Inspection, Perform, Scene},
};
use serde::Deserialize;
use serde_json::{json, Value};
pub use session::{Session, SessionCommand};
use std::collections::BTreeMap;
use voxlet_compiler::{
    entity::{Document, AUTHORING_VERSION, DRIVER_VERSION, LIVE_LAYER_VERSION, TRACK_VERSION},
    pipelines::{image::LayerInput, sprite::regions},
};

/// Exported by the binary executing the edits, so a host can distinguish an
/// older compiler from a v2/v3/v4 source opened by a newer compiler.
pub fn capabilities() -> Value {
    json!({
        "source_versions": [AUTHORING_VERSION, TRACK_VERSION, DRIVER_VERSION, LIVE_LAYER_VERSION],
        "key_ops": [
            "insert_key",
            "update_key",
            "remove_key",
            "upsert_param",
            "upsert_driver",
            "remove_driver",
            "upsert_morph_target",
            "remove_morph_target",
            "set_appearance_track"
        ],
        "track_kinds": ["angle", "trs"],
        "runtime_capabilities": {
            "rig_drivers": true,
            "sparse_morph": true,
            "discrete_appearance": true,
            "calibration": true,
            "calibration_deviation": true,
            "guarded_proposal": true
        }
    })
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Split {
        entity_id: String,
        #[serde(default)]
        license: String,
        size: [u32; 2],
        input: LayerInput,
    },
    SpritePlan {
        size: [u32; 2],
        rgba_hex: String,
        #[serde(default)]
        options: regions::plan::PlanOptions,
    },
    Regions {
        size: [u32; 2],
        rgba_hex: String,
        #[serde(default)]
        options: regions::Options,
    },
    Build {
        source: Document,
        #[serde(default)]
        rep: Option<String>,
    },
    Query {
        source: Document,
        #[serde(default)]
        policy: Policy,
        request: Query,
    },
    Trial {
        source: Document,
        policy: Policy,
        changes: Vec<Mutation>,
        #[serde(default)]
        add_goals: Policy,
    },
    Repair {
        source: Document,
        policy: Policy,
        budget: u16,
    },
    Scene {
        cast: Box<Cast>,
        /// Keys match the logical `directory` in each cast reference.
        sources: BTreeMap<String, Document>,
        #[serde(default)]
        perform: Option<Perform>,
        #[serde(default)]
        inspection: Inspection,
    },
}

pub struct Output {
    pub result: Value,
    /// UTF-8 relative paths to binary or JSON files. Never copy binary data
    /// through the host's JSON control channel.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Output {
    fn report(result: Value) -> Self {
        Self {
            result,
            files: BTreeMap::new(),
        }
    }
    fn draft(trial: Trial, review: bool) -> Self {
        Self::report(
            json!({"trial":trial,"candidate":trial.candidate,"requires_visual_review":review}),
        )
    }
}

impl Request {
    pub fn run(self) -> Result<Output, String> {
        match self {
            Self::Split {
                entity_id,
                license,
                size,
                input,
            } => {
                let split = input.from_hex(entity_id, license, size)?;
                Ok(Output::report(
                    json!({"canvas":split.canvas,"source_point_counts":split.source_point_counts(),
                    "partial_alpha":split.partial_alpha,"candidate":split.candidate}),
                ))
            }
            Self::SpritePlan {
                size,
                rgba_hex,
                options,
            } => Ok(Output::report(json!(options.from_hex(size, &rgba_hex)?))),
            Self::Regions {
                size,
                rgba_hex,
                options,
            } => Ok(Output::report(json!(options.from_hex(size, &rgba_hex)?))),
            Self::Build { source, rep } => {
                let archive = source.archive(rep.as_deref())?;
                Ok(Output {
                    result: serde_json::to_value(archive.report).map_err(|e| e.to_string())?,
                    files: archive.files,
                })
            }
            Self::Query {
                source,
                policy,
                request,
            } => Ok(Output::report(request.run(&source, &policy)?)),
            Self::Trial {
                source,
                policy,
                changes,
                add_goals,
            } => {
                let policy = policy.extend(&add_goals)?;
                Ok(Output::draft(
                    policy.trial(&source, &changes)?,
                    policy.needs_review(),
                ))
            }
            Self::Repair {
                source,
                policy,
                budget,
            } => Ok(Output::draft(
                policy.repair(&source, budget)?,
                policy.needs_review(),
            )),
            Self::Scene {
                cast,
                sources,
                perform,
                inspection,
            } => Output::scene(cast.compile_sources(&sources)?, perform, &inspection, true),
        }
    }
}

impl Output {
    fn scene(
        mut scene: Scene,
        perform: Option<Perform>,
        inspection: &Inspection,
        export: bool,
    ) -> Result<Self, String> {
        let selected = perform
            .map(|p| scene.perform(&p.selection, &p.action))
            .transpose()?;
        let archive = scene.encode()?;
        let observed = archive.decode()?.inspect(inspection)?;
        let result = json!({"scene_id":archive.manifest.id, "selected":selected,"acceptance":archive.manifest.acceptance, "inspection":observed});
        if !export {
            return Ok(Self::report(result));
        }
        let files = BTreeMap::from([
            ("scene.vxc".into(), archive.bytes),
            ("locations.json".into(), archive.maps),
            (
                "cast.json".into(),
                serde_json::to_vec_pretty(&archive.manifest).map_err(|e| e.to_string())?,
            ),
        ]);
        Ok(Output { result, files })
    }
}
