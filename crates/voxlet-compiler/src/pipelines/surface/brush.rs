//! Source-domain strokes. A UV range can cross the angular seam, never a section boundary.
use super::{Material, OrientedPoint, Patch, Shape};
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
    /// Input only. Edits freeze the resolved point names in the saved stroke.
    Selection {
        selection: Box<super::PointSelection>,
    },
    Points {
        ids: BTreeSet<String>,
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
    /// Resolve paint/erase in the same order for editing and rendering.
    pub(super) fn appearance(
        &self,
        section: u32,
        uv: [f32; 2],
        point: Option<&str>,
        mut material: Material,
        mut touched: impl FnMut(usize),
    ) -> (bool, Material) {
        let mut visible = true;
        for (i, stroke) in self.strokes.iter().enumerate() {
            if stroke.region.contains(section, uv, point) {
                touched(i);
                match stroke.effect {
                    Effect::Paint { material: paint } => material = paint,
                    Effect::Erase => visible = false,
                    Effect::Restore => visible = true,
                }
            }
        }
        (visible, material)
    }

    /// Source material after strokes. Callers must resolve the sample in the
    /// current PartMap first, since the patch alone does not determine density.
    pub fn sample_material(&self, section: u32, uv: [f32; 2]) -> Result<Material, String> {
        if matches!(&self.shape, Shape::Points { .. }) {
            return Err("raw points require named point addresses".into());
        }
        let (visible, material) = self.appearance(section, uv, None, self.material, |_| {});
        visible
            .then_some(material)
            .ok_or_else(|| "erased sample".into())
    }

    pub fn point(&self, id: &str) -> Result<(&OrientedPoint, bool, Material), String> {
        let Shape::Points { points } = &self.shape else {
            return Err("requires an explicit point patch".into());
        };
        let point = points.get(id).ok_or("unknown source point")?;
        // Named point strokes never use a numeric section.
        let (visible, material) = self.appearance(
            0,
            [0.; 2],
            Some(id),
            point.material.unwrap_or(self.material),
            |_| {},
        );
        Ok((point, visible, material))
    }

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
                Region::Selection { .. } => {
                    return Err("unresolved selection in source stroke".into())
                }
                Region::Points { ids } => {
                    if ids.is_empty()
                        || !matches!(&self.shape, Shape::Points {points} if ids.iter().all(|id| points.contains_key(id)))
                    {
                        return Err("empty or unresolved point selection".into());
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
            Self::Selection { .. } => false,
            Self::Points { ids } => point.is_some_and(|id| ids.contains(id)),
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
