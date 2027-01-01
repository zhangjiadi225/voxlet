//! In-memory inputs for the hinged gauge and its projected drawing controls.
use serde_json::{json, Value};
use voxlet_compiler::pipelines::sprite::parts::PngTile;

fn tile(origin: [u16; 2], rows: &[&str], palette: &[[u8; 4]]) -> PngTile {
    let rgba: Vec<u8> = rows
        .iter()
        .flat_map(|row| row.bytes())
        .flat_map(|key| palette[usize::from(key - b'0')])
        .collect();
    PngTile::from_rgba(rows[0].len() as u32, rows.len() as u32, &rgba, origin).unwrap()
}

pub(super) fn source() -> Value {
    let bearing = tile(
        [12, 13],
        &[
            "01111000", "12222100", "12332111", "12332111", "12222100", "01111000",
        ],
        &[
            [0; 4],
            [17, 43, 63, 255],
            [68, 176, 180, 255],
            [238, 246, 240, 255],
        ],
    );
    let scale = tile(
        [20, 14],
        &["000000", "011120", "011120", "000000"],
        &[
            [107, 55, 20, 255],
            [252, 174, 52, 255],
            [255, 244, 166, 255],
        ],
    );
    json!({
      "schema_version": 5,
      "entity_id": "hinged_gauge",
      "display_name": "Hinged gauge",
      "license": "MIT",
      "parts": {
        "hub": {"role": "pivot", "limits_deg": [-120, 120]},
        "pointer": {"role": "indicator", "parent": "hub", "limits_deg": [-30, 30]}
      },
      "actions": {
        "sweep": {
          "beats_ms": [0, 150, 200, 250, 400],
          "looped": true,
          "angles_deg": {
            "hub": [0, 45, 60, 45, 0],
            "pointer": [0, 10, 15, 10, 0]
          }
        }
      },
      "representations": {
        "art": {
          "kind": "pixels",
          "canvas": [32, 32],
          "world_height": 32,
          "live": {
            "tiles": {"bearing": bearing, "scale": scale},
            "layers": [
              {
                "part": "hub", "pivot": [16, 16], "frames": ["bearing"],
                "sampling": "nearest", "anchors": {"pin": [20, 16]}
              },
              {
                "part": "pointer", "pivot": [20, 16], "frames": ["scale"],
                "sampling": "nearest", "anchors": {"tip": [26, 16]},
                "keys": {"sweep": [{}, {}, {}, {}, {}]}
              }
            ]
          }
        }
      }
    })
}

pub(super) fn request() -> Value {
    let sheet = json!({
      "canvas": "screen", "size": [64, 64],
      "pieces": [{
        "id": "ruler",
        "layer": {"pose": "dial", "from_ms": 0},
        "mesh": {
          "positions": [[40, 28], [52, 28], [52, 36], [40, 36]],
          "triangles": [[0, 1, 2], [0, 2, 3]],
          "handles": [],
          "anchors": [
            {"id": "root_ink", "source": [40, 32]},
            {"id": "tip_ink", "source": [52, 32]},
            {"id": "upper_corner", "source": [52, 28]},
            {"id": "lower_corner", "source": [52, 36]}
          ],
          "require_linear_orientation": true,
          "linear_contact": "reject",
          "drawing": {
            "rep": "art", "part": "pointer", "action": "sweep",
            "beat": 2, "expected_tile": "scale", "tile": "scale_extended"
          }
        },
        "follow": [{
          "points": ["pointer_root", "pointer_tip"], "vertices": [0, 1, 2, 3],
          "from_ms": 0, "max_gain": 1.01, "max_residual_px": 13
        }],
        "controls": [
          {"vertices": [1, 2], "factors": ["reach_px"], "translate": [0, 1]},
          {"vertices": [1], "factors": ["half_spread_px"], "translate": [1, 0]},
          {"vertices": [2], "factors": ["half_spread_px"], "translate": [-1, 0]}
        ]
      }]
    });
    json!({
      "op": "shape_math",
      "task": {
        "kind": "coordination",
        "input": {
          "times_ms": [0, 150, 200, 250, 400],
          "axes": [
            {"name": "swing_deg", "range": [0, 30], "start": 30},
            {"name": "compensate", "range": [0, 1], "start": 1},
            {"name": "extend", "range": [0, 1], "start": 1},
            {"name": "spread", "range": [0, 1], "start": 1}
          ],
          "baseline": {"swing_deg": 0, "compensate": 0, "extend": 0, "spread": 0},
          "channels": [
            {
              "name": "hub_delta_deg",
              "terms": [
                {"factors": ["swing_deg"], "envelope": [
                  {"ms": 150, "value": 0}, {"ms": 200, "value": 1}, {"ms": 250, "value": 0}
                ]}
              ]
            },
            {"name": "counter_deg", "terms": [{"factors": ["hub_delta_deg", "compensate"], "gain": -0.5}]},
            {"name": "reach_px", "terms": [{"factors": ["hub_delta_deg", "extend"], "gain": 0.13333333333333333}]},
            {"name": "half_spread_px", "terms": [{"factors": ["reach_px", "spread"], "gain": 0.5}]}
          ],
          "poses": {
            "dial": {
              "rep": "art", "action": "sweep", "canvas": "screen",
              "camera": {
                "target": [0, 0, 16], "yaw_deg": 0, "pitch_deg": 0,
                "size": [64, 64], "ortho_height": 32, "pixel_snap": false
              },
              "require_in_frame": true,
              "joints": {
                "hub": {"kind": "offset", "angle": "hub_delta_deg", "axis": [0, 0, 1]},
                "pointer": {"kind": "offset", "angle": "counter_deg", "axis": [0, 0, 1]}
              },
              "markers": {
                "hub_pin": {"part": "hub", "anchor": "pin"},
                "pointer_root": {"part": "pointer"},
                "pointer_tip": {"part": "pointer", "anchor": "tip"}
              }
            }
          },
          "sheets": [sheet],
          "constraints": [
            {
              "id": "hinge_attached", "measure": {"kind": "distance", "points": ["hub_pin", "root_ink"]},
              "range": [0, 0.01], "scale": 0.01
            },
            {
              "id": "preserve_other_beats", "times_ms": [0, 150, 250, 400],
              "measure": {"kind": "baseline_drift", "point": "tip_ink"},
              "range": [0, 0.01], "scale": 0.01
            },
            {
              "id": "pin_location", "times_ms": [200],
              "measure": {"kind": "target", "point": "hub_pin", "target": [32, 40]},
              "range": [0, 0.1], "scale": 0.05
            },
            {
              "id": "tip_before_ink", "times_ms": [200],
              "measure": {"kind": "target", "point": "pointer_tip", "target": [32, 52]},
              "range": [0, 0.15], "scale": 0.05
            },
            {
              "id": "tip_after_ink", "times_ms": [200],
              "measure": {"kind": "target", "point": "tip_ink", "target": [32, 56]},
              "range": [0, 0.15], "scale": 0.05
            },
            {
              "id": "printed_width", "times_ms": [200],
              "measure": {"kind": "distance", "points": ["upper_corner", "lower_corner"]},
              "range": [11.95, 12.05], "scale": 0.05
            },
            {
              "id": "end_triangle", "times_ms": [200],
              "measure": {"kind": "signed_area", "points": ["root_ink", "upper_corner", "lower_corner"]},
              "relative": {"kind": "baseline_ratio"}, "range": [1.99, 2.01], "scale": 0.01
            }
          ],
          "probes": {
            "original": {"swing_deg": 0, "compensate": 0, "extend": 0, "spread": 0},
            "without_counter": {"compensate": 0},
            "without_extension": {"extend": 0},
            "without_spread": {"spread": 0}
          },
          "proposal_ms": 200
        }
      }
    })
}
