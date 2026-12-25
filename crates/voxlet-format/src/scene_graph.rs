//! Semantic 3D Scene Graph, Spatial Relations, and Automated Spatial Inspection Reports.
//!
//! Standalone JSON-serializable schema (does NOT alter positional bincode `.vxc` v2 layout).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WorldAabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl WorldAabb {
    pub fn from_center_size(center: [f32; 3], size: [f32; 3]) -> Self {
        Self {
            min: [
                center[0] - size[0] * 0.5,
                center[1] - size[1] * 0.5,
                center[2] - size[2] * 0.5,
            ],
            max: [
                center[0] + size[0] * 0.5,
                center[1] + size[1] * 0.5,
                center[2] + size[2] * 0.5,
            ],
        }
    }

    #[inline]
    pub fn center(&self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    #[inline]
    pub fn size(&self) -> [f32; 3] {
        [
            (self.max[0] - self.min[0]).max(0.0),
            (self.max[1] - self.min[1]).max(0.0),
            (self.max[2] - self.min[2]).max(0.0),
        ]
    }

    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        self.min[0] < other.max[0]
            && self.max[0] > other.min[0]
            && self.min[1] < other.max[1]
            && self.max[1] > other.min[1]
            && self.min[2] < other.max[2]
            && self.max[2] > other.min[2]
    }

    pub fn overlap_volume(&self, other: &Self) -> f32 {
        let ox = (self.max[0].min(other.max[0]) - self.min[0].max(other.min[0])).max(0.0);
        let oy = (self.max[1].min(other.max[1]) - self.min[1].max(other.min[1])).max(0.0);
        let oz = (self.max[2].min(other.max[2]) - self.min[2].max(other.min[2])).max(0.0);
        ox * oy * oz
    }

    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: [
                self.min[0].min(other.min[0]),
                self.min[1].min(other.min[1]),
                self.min[2].min(other.min[2]),
            ],
            max: [
                self.max[0].max(other.max[0]),
                self.max[1].max(other.max[1]),
                self.max[2].max(other.max[2]),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneNodeKind {
    Terrain,
    ElevatedDeck,
    Actor,
    PlacedCard,
    PointLight,
    Water,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneGraphNode {
    pub id: String,
    pub kind: SceneNodeKind,
    pub role_tag: String,
    pub aabb: WorldAabb,
    pub position: [f32; 3],
    pub yaw_rad: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_clip: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpatialRelationKind {
    OnGround,
    OnDeck,
    FloatingAbove,
    BuriedIn,
    Near,
    Overlaps,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpatialEdge {
    pub from_id: String,
    pub to_id: String,
    pub relation: SpatialRelationKind,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpatialIssueSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpatialIssue {
    pub severity: SpatialIssueSeverity,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraFramingReport {
    pub preset_id: String,
    pub visible_actors: usize,
    pub total_actors: usize,
    pub primary_coverage_ratio: f32,
    pub occluded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticSceneGraph {
    pub bundle_id: String,
    pub world_min: [f32; 3],
    pub world_max: [f32; 3],
    pub nodes: Vec<SceneGraphNode>,
    pub edges: Vec<SpatialEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpatialInspectReport {
    pub scene_graph: SemanticSceneGraph,
    pub issues: Vec<SpatialIssue>,
    pub camera_framing: Vec<CameraFramingReport>,
}
