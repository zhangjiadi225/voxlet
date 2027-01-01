use crate::playback::Particle;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Host-owned binding for one part and one drawing. The revision is a
/// precondition, never a substitute for the group's stable local name.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub entity_id: String,
    pub revision: String,
    pub part: String,
    pub pixels: String,
    pub surface: String,
    pub action: String,
    pub beat: usize,
    pub links: Links,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Links {
    /// Explicit opt-in to the image importer's pX_Y naming convention.
    Grid {
        patch: String,
    },
    Groups {
        groups: Vec<Group>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub cells: Vec<[u16; 2]>,
    pub particles: Vec<Particle>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Selector {
    Pixel { cell: [u16; 2] },
    Surface { particle: Particle },
    Group { id: String },
}

impl Links {
    pub(super) fn select(&self, from: &Selector) -> Result<Group, String> {
        match self {
            Self::Grid { patch } => grid(patch, from),
            Self::Groups { groups } => {
                Self::validate_groups(groups)?;
                groups
                    .iter()
                    .find(|group| match from {
                        Selector::Pixel { cell } => group.cells.contains(cell),
                        Selector::Surface { particle } => group.particles.contains(particle),
                        Selector::Group { id } => group.id == *id,
                    })
                    .cloned()
                    .ok_or_else(|| "unbound source address".into())
            }
        }
    }

    pub(super) fn validate_groups(groups: &[Group]) -> Result<(), String> {
        if groups.is_empty() {
            return Err("missing identity groups".into());
        }
        // Disjoint in both directions, including names outside this selection.
        let mut names = BTreeSet::new();
        let mut cells = BTreeSet::new();
        let mut points = BTreeSet::new();
        let mut samples = BTreeSet::new();
        for group in groups {
            if group.id.trim().is_empty() || group.cells.is_empty() || group.particles.is_empty() {
                return Err("expected a named identity with both source domains".into());
            }
            if !names.insert(&group.id) || group.cells.iter().any(|c| !cells.insert(c)) {
                return Err("duplicate identity or cell binding".into());
            }
            for p in &group.particles {
                let unique = match p {
                    Particle::Point { patch, point_id } => points.insert((patch, point_id)),
                    Particle::Sample { patch, section, uv } => {
                        if !uv.iter().all(|x| (0.0..=1.0).contains(x)) {
                            return Err("invalid sample coordinates".into());
                        }
                        // Equality must agree with Particle::resolve, including signed zero.
                        samples.insert((patch, section, uv.map(|x| x.abs().to_bits())))
                    }
                };
                if !unique {
                    return Err("duplicate particle binding".into());
                }
            }
        }
        Ok(())
    }
}

fn grid(patch: &str, from: &Selector) -> Result<Group, String> {
    let [x, y] = match from {
        Selector::Pixel { cell } => *cell,
        Selector::Surface {
            particle:
                Particle::Point {
                    patch: source,
                    point_id,
                },
        } if source == patch => grid_cell(point_id)?,
        Selector::Group { id } => grid_cell(id)?,
        _ => return Err("expected a named point on the bound grid patch".into()),
    };
    let id = format!("p{x}_{y}");
    let particle = Particle::Point {
        patch: patch.into(),
        point_id: id.clone(),
    };
    Ok(Group {
        id,
        cells: vec![[x, y]],
        particles: vec![particle],
    })
}

pub(super) fn grid_cell(id: &str) -> Result<[u16; 2], String> {
    let invalid = "expected canonical grid point pX_Y";
    let (x, y) = id
        .strip_prefix('p')
        .and_then(|s| s.split_once('_'))
        .ok_or(invalid)?;
    let cell = [
        x.parse::<u16>().map_err(|_| invalid)?,
        y.parse::<u16>().map_err(|_| invalid)?,
    ];
    if id != format!("p{}_{}", cell[0], cell[1]) {
        return Err(invalid.into());
    }
    Ok(cell)
}
