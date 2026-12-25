//! Source-domain strokes. A UV range can cross the angular seam, never a section boundary.
use super::{Material, Patch, Shape};
use crate::media::storage::check_id;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub id: String,
    pub region: Region,
    pub effect: Effect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Region {
    Band {
        section: u32,
        u: [f32; 2],
        v: [f32; 2],
    },
    Point {
        id: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Paint { material: Material },
    Erase,
    Restore,
}

impl Patch {
    pub(super) fn validate_strokes(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for s in &self.strokes {
            check_id(&s.id).map_err(|e| e.to_string())?;
            if !ids.insert(&s.id) {
                return Err(format!("duplicate stroke {}", s.id));
            }
            if let Effect::Paint { material } = s.effect {
                material.validate()?;
            }
            match &s.region {
                Region::Point { id } => {
                    if !matches!(&self.shape, Shape::Points {points} if points.contains_key(id)) {
                        return Err(format!("unresolved source point {id}"));
                    }
                }
                Region::Band { section, u, v } => {
                    let (sections, wrapped) = match &self.shape {
                        Shape::Box { .. } => (6, false),
                        Shape::Plane { .. } => (1, false),
                        Shape::Revolve { profile } => (profile.len().saturating_sub(1), true),
                        Shape::Cylinder { .. } => (3, true),
                        Shape::Points { .. } => {
                            return Err("raw points require named point addresses".into())
                        }
                    };
                    if *section as usize >= sections
                        || !u.iter().chain(v).all(|x| (0.0..=1.0).contains(x))
                        || (!wrapped && u[0] > u[1])
                        || v[0] > v[1]
                    {
                        return Err(format!("invalid section or parameter range in {}", s.id));
                    }
                }
            }
        }
        Ok(())
    }
}

impl Region {
    pub(super) fn contains(&self, section: u32, uv: [f32; 2], point: Option<&str>) -> bool {
        match self {
            Self::Point { id } => point == Some(id.as_str()),
            Self::Band {
                section: target,
                u: [left, right],
                v: [bottom, top],
            } => {
                *target == section
                    && (*bottom..=*top).contains(&uv[1])
                    && if left <= right {
                        (*left..=*right).contains(&uv[0])
                    } else {
                        uv[0] >= *left || uv[0] <= *right
                    }
            }
        }
    }
}
