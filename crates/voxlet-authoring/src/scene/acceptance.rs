//! Scene assertions apply to every requested camera and time. An omitted
//! result or an inconclusive separation can never certify a scene.
use super::{Inspection, Scene};
use crate::guard::Status;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Expect {
    Visible {
        min_pixels: u32,
    },
    Clear,
    Hit {
        actor: String,
        #[serde(default)]
        part: Option<String>,
        #[serde(default)]
        patch: Option<String>,
        #[serde(default)]
        point_id: Option<String>,
    },
    Separated,
    Fits,
    Supported,
    Clip {
        actor: String,
        action: String,
    },
}
impl Expect {
    fn check(&self, sample: &Value, name: &str) -> Option<bool> {
        let value = &sample["probes"][name];
        if value["status"] == "unknown" {
            return None;
        }
        match self {
            Self::Visible { min_pixels } => {
                let n = value["visible_in_scene"].as_u64()?;
                let need = u64::from(*min_pixels);
                if need == 0 || (n < need && n + value["ambiguous_depth"].as_u64()? >= need) {
                    return None;
                }
                Some(n >= need)
            }
            Self::Clear => Some(value.get("hit")?.is_null()),
            Self::Hit {
                actor,
                part,
                patch,
                point_id,
            } => {
                let hit = value.get("hit")?;
                Some(
                    hit["actor"] == *actor
                        && part.as_ref().is_none_or(|id| hit["part"] == *id)
                        && patch.as_ref().is_none_or(|id| hit["patch"] == *id)
                        && point_id.as_ref().is_none_or(|id| hit["point_id"] == *id),
                )
            }
            Self::Separated => {
                value.get("lower_bound")?;
                Some(value.get("status")? == "pass")
            }
            Self::Fits => value["fits_here"].as_bool(),
            Self::Supported => value["supported"].as_bool(),
            Self::Clip { actor, action } => {
                let pose = sample["actors"]
                    .as_array()?
                    .iter()
                    .find(|p| p["actor"] == *actor)?;
                Some(
                    !pose["transitioning"].as_bool()?
                        && pose["requested_clip"] == *action
                        && (pose["clip"] == *action || pose["variant_basis"].is_string()),
                )
            }
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Verdict {
    pub camera: String,
    pub time_ms: u64,
    pub checks: BTreeMap<String, Status>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Assessment {
    pub configured: bool,
    pub passed: bool,
    pub samples: Vec<Verdict>,
}

impl Inspection {
    pub(super) fn assess(&self, samples: &[Value]) -> Assessment {
        let configured = !self.expect.is_empty();
        let mut passed = configured && !samples.is_empty();
        let mut verdicts = vec![];
        if configured {
            for sample in samples {
                let mut checks = BTreeMap::new();
                for (id, expect) in &self.expect {
                    let status = match expect.check(sample, id) {
                        Some(true) => Status::Pass,
                        Some(false) => Status::Fail,
                        None => Status::Unknown,
                    };
                    passed &= status == Status::Pass;
                    checks.insert(id.clone(), status);
                }
                verdicts.push(Verdict {
                    camera: sample["camera"].as_str().unwrap_or_default().to_owned(),
                    time_ms: sample["time_ms"].as_u64().unwrap_or_default(),
                    checks,
                });
            }
        }
        Assessment {
            configured,
            passed,
            samples: verdicts,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct Receipt {
    pub scene_id: String,
    pub assessment: Assessment,
}

impl Scene {
    pub(super) fn receipt(&self, scene_id: &str) -> Result<Option<Receipt>, String> {
        let Some(req) = &self.stage.cast.acceptance else {
            return Ok(None);
        };
        let (_, samples) = self.sample(req)?;
        let assessment = req.assess(&samples);
        if !assessment.passed {
            let failure = assessment
                .samples
                .iter()
                .find(|s| s.checks.values().any(|v| *v != Status::Pass));
            return Err(format!(
                "scene acceptance needs passing expectations in every sample: {failure:?}"
            ));
        }
        Ok(Some(Receipt {
            scene_id: scene_id.into(),
            assessment,
        }))
    }
}
