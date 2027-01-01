//! A complete vector can yield geometry, a partial observation, or an excluded
//! request. A missing point is never replaced by a satisfying zero residual.
use super::super::{metrics::Reading, scene::Frame, solver};
use super::{Controls, Metrics, Request, Scene};
use serde::Serialize;
use serde_json::{json, Value};

pub(super) struct Scan {
    pub frames: Vec<Frame>,
    pub readings: Vec<Reading>,
    pub excluded: Option<String>,
    pub(super) channels: Vec<Vec<f32>>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Status {
    Excluded,
    Unknown,
    Violated,
    Satisfied,
}

impl Scan {
    fn outside(reason: String) -> Self {
        Self {
            frames: Vec::new(),
            readings: Vec::new(),
            excluded: Some(reason),
            channels: Vec::new(),
        }
    }

    pub fn measure(
        input: &Request,
        controls: &Controls,
        scene: &mut Scene,
        metrics: &Metrics,
        q: Option<&[f32]>,
        detail: bool,
    ) -> Result<Self, String> {
        let mut channels = Vec::new();
        if let Some(values) = q {
            if let Err(error) = controls.check(values) {
                return Ok(Self::outside(error));
            }
            for (i, &t) in input.times_ms.iter().enumerate() {
                match controls.expand(values, i) {
                    Ok(v) => channels.push(v),
                    Err(e) => return Ok(Self::outside(format!("{t} ms: {e}"))),
                }
            }
        }
        let mut frames = Vec::new();
        for i in 0..input.times_ms.len() {
            frames.push(scene.observe(i, channels.get(i).map(Vec::as_slice), detail)?);
        }
        let readings = metrics.evaluate(
            &frames,
            if q.is_none() { &frames } else { &scene.clip },
            &scene.baseline,
        );
        Ok(Self {
            frames,
            readings,
            excluded: None,
            channels,
        })
    }

    pub fn status(&self) -> Status {
        if self.excluded.is_some() {
            return Status::Excluded;
        }
        if self.frames.iter().any(|f| !f.issues.is_empty())
            || self.readings.iter().any(|r| r.residual.is_none())
        {
            return Status::Unknown;
        }
        if self.readings.iter().any(|r| r.residual != Some(0.)) {
            Status::Violated
        } else {
            Status::Satisfied
        }
    }

    pub fn evaluation(&self, target: Option<(usize, f64)>) -> Option<solver::Evaluation> {
        if self.excluded.is_some() || self.frames.iter().any(|f| !f.issues.is_empty()) {
            return None;
        }
        let residuals = if let Some((index, want)) = target {
            // A deliberate contact search may itself make another angle undefined.
            // Other missing readings still exclude this vector from recommendations.
            let d = self.readings[index].value? - want;
            if !d.is_finite() || d.abs() > 1e100 {
                return None;
            }
            vec![d]
        } else {
            self.readings
                .iter()
                .map(|r| r.residual)
                .collect::<Option<Vec<_>>>()?
        };
        let branch = self
            .frames
            .iter()
            .flat_map(|f| f.branches.iter().cloned())
            .collect();
        Some(solver::Evaluation { residuals, branch })
    }

    pub fn detail(&self, input: &Request, controls: &Controls, metrics: &Metrics) -> Value {
        let frames=self.frames.iter().enumerate().map(|(i,f)|{
            let values=self.channels.get(i).map(|v|controls.named(v));
            let offset = f.points.len() - input.centroids.len();
            let centers = input.centroids.keys().zip(&f.points[offset..])
                .map(|(id,p)| (id, p.map(|v| v.to_array())))
                .collect::<std::collections::BTreeMap<_,_>>();
            json!({"time_ms":input.times_ms[i],"controls":values,"signals":f.signals,
                "centroids":centers,"issues":f.issues,"geometry_warnings":f.warnings,"groups":f.evidence})
        }).collect::<Vec<_>>();
        json!({"status":self.status(),"excluded":self.excluded,"frames":frames,
            "readings":self.readings.iter().zip(&metrics.rows).map(|(r,row)|
                json!({"id":row.constraint.id,"time_ms":row.time_ms,"observed":r.observed,"reference":r.reference,"value":r.value,
                    "residual":r.residual,"unknown":r.unknown})).collect::<Vec<_>>()})
    }
}
