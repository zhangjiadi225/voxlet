//! Immutable goals and evidence shared by manual trials and bounded repair.
//! The candidate can change a document but never its evaluator or requirements.
mod evaluate;
mod readiness;
mod repair;
pub(crate) use readiness::track_scope;
pub use readiness::{JointImpact, RequiredView, TrackProof};

use crate::playback::{Marker, MotionGoal};
pub use repair::{
    AiCallAudit, Attempt, CalibrationCandidateAudit, CalibrationProposalSpec, Mutation, Trial,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use voxlet_compiler::{
    entity::{Compilation, Document, Edit, Product},
    pipelines::surface::probes::{Detail, Target},
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    #[serde(default)]
    pub rules: BTreeMap<String, Rule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub views: BTreeMap<String, RequiredView>,
    /// Require image review before publication.
    #[serde(default)]
    pub visual_review: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub rep: String,
    #[serde(flatten)]
    pub test: Check,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Check {
    Motion {
        goal: MotionGoal,
    },
    Join {
        action: String,
        beat: usize,
        moving: Marker,
        reference: Marker,
        tolerance: f32,
        #[serde(default)]
        align: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        search: Vec<AngleSearch>,
    },
    Fit {
        ring: Target,
        shaft: Target,
        min_gap: f32,
        #[serde(default)]
        target_gap: Option<f32>,
        #[serde(default)]
        detail: Detail,
    },
    Ray {
        origin: [f32; 3],
        direction: [f32; 3],
        #[serde(default)]
        detail: Detail,
        expect: RayExpectation,
    },
    PosedRay {
        action: String,
        beat: usize,
        origin: [f32; 3],
        direction: [f32; 3],
        #[serde(default)]
        detail: Detail,
        expect: RayExpectation,
    },
    PixelContact {
        action: String,
        beat: usize,
        first: String,
        second: String,
    },
    Coverage {
        target: Target,
        minimum: f32,
        #[serde(default)]
        detail: Detail,
        #[serde(default)]
        refine: bool,
    },
    Visible {
        part: String,
        action: String,
        min_pixels: u32,
    },
    /// Keep two markers apart over real playback. Radius includes each part's required envelope.
    Separation {
        action: String,
        /// Omitting the beat checks the entire action.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        beat: Option<usize>,
        a: Marker,
        b: Marker,
        minimum: f32,
        #[serde(default)]
        search: Vec<AngleSearch>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RayExpectation {
    Clear,
    Hit {
        target: Target,
        #[serde(default)]
        point_id: Option<String>,
        #[serde(default)]
        rgb: Option<[u8; 3]>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AngleSearch {
    pub part: String,
    pub deltas_deg: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pass,
    Fail,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub status: Status,
    pub code: String,
    pub subject: String,
    pub evidence: Value,
    /// Unit-specific error above a rule's acceptance bound. Compare only against the same rule.
    pub error: Option<f32>,
    pub allowed_edits: Vec<Edit>,
    pub retryable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub revision: String,
    pub policy_id: String,
    pub artifacts: BTreeMap<String, String>,
    pub checks: BTreeMap<String, Finding>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub coverage: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

impl Report {
    pub fn passed(&self) -> bool {
        !self.checks.is_empty() && self.satisfied()
    }
    fn satisfied(&self) -> bool {
        self.checks.values().all(|f| f.status == Status::Pass)
    }
}

impl Check {
    pub fn action(&self) -> &str {
        match self {
            Self::Motion { goal } => &goal.action,
            Self::Join { action, .. }
            | Self::Visible { action, .. }
            | Self::Separation { action, .. }
            | Self::PixelContact { action, .. }
            | Self::PosedRay { action, .. } => action,
            Self::Coverage { .. } | Self::Fit { .. } | Self::Ray { .. } => {
                voxlet_compiler::entity::REST
            }
        }
    }
}
impl Policy {
    pub fn id(&self) -> Result<String, String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        Ok(format!("{:016x}", voxlet_format::fnv1a_64(&bytes)))
    }

    pub(crate) fn inspect_products<P: std::borrow::Borrow<Product>>(
        &self,
        doc: &Document,
        revision: &str,
        fetch: impl Fn(&str) -> Result<Option<(String, P)>, String>,
    ) -> Result<Report, String> {
        let mut products = BTreeMap::new();
        let mut artifacts = BTreeMap::new();
        for key in doc.representations.keys() {
            let (id, product) =
                fetch(key)?.ok_or_else(|| format!("{key} is missing from this build"))?;
            products.insert(key.clone(), product);
            artifacts.insert(key.clone(), id);
        }
        self.evaluate(doc, revision.into(), artifacts, |k| {
            products.get(k).map(|p| p.borrow())
        })
    }

    pub(crate) fn inspect_compilation(
        &self,
        doc: &Document,
        build: &Compilation,
    ) -> Result<Report, String> {
        self.evaluate(doc, build.revision().into(), build.artifacts(), |k| {
            build.product(k)
        })
    }

    pub fn inspect(&self, doc: &Document) -> Result<Report, String> {
        self.inspect_compilation(doc, &Compilation::new(doc)?)
    }
}
