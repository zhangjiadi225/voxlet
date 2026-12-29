//! Scene assertions apply to every requested camera and time. An omitted
//! result or an inconclusive separation can never certify a scene.
use super::{Inspection, Scene};
use crate::guard::Status;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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
    Within {
        tolerance: f32,
    },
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
            Self::Within { tolerance } => {
                if !tolerance.is_finite() || *tolerance < 0. {
                    return None;
                }
                Some(value["distance"].as_f64()? <= f64::from(*tolerance))
            }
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
    /// Condense the same verdicts as the full report. Never count missing
    /// markers as zero distance or discard an inconclusive observation.
    pub(super) fn summary(&self, samples: &[Value], assessment: &Assessment) -> Value {
        let mut checks = BTreeMap::new();
        for (name, expect) in &self.expect {
            let mut pass = 0;
            let mut fail = 0;
            let mut unknown = 0;
            let mut issue = None;
            let mut peak = None;
            let mut maximum = None;
            for (sample, verdict) in samples.iter().zip(&assessment.samples) {
                let status = verdict.checks[name];
                let evidence = &sample["probes"][name];
                match status {
                    Status::Pass => pass += 1,
                    Status::Fail => fail += 1,
                    Status::Unknown => unknown += 1,
                }
                if status != Status::Pass && issue.is_none() {
                    let mut first = json!({"camera":verdict.camera,"time_ms":verdict.time_ms,
                        "status":status,"expected":expect});
                    if let Some(reason) = evidence.get("reason") {
                        first["reason"] = reason.clone();
                    }
                    if matches!(expect, Expect::Within { .. }) {
                        first["distance"] = evidence["distance"].clone();
                    }
                    issue = Some(first);
                }
                if let (Expect::Within { .. }, Some(d)) = (expect, evidence["distance"].as_f64()) {
                    if maximum.is_none_or(|prior| d > prior) {
                        maximum = Some(d);
                        peak = Some(json!({"camera":verdict.camera,"time_ms":verdict.time_ms,
                            "distance":d,"delta":evidence["delta"]}));
                    }
                }
            }
            let mut check = json!({"pass":pass,"fail":fail,"unknown":unknown,"first_issue":issue});
            if let Some(peak) = peak {
                check["peak"] = peak;
            }
            checks.insert(name, check);
        }
        json!({"configured":assessment.configured,"passed":assessment.passed,
            "sample_count":samples.len(),"checks":checks})
    }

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
