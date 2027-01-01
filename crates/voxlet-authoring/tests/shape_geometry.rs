use serde_json::{json, Value};
use voxlet_authoring::shape_math::Task;

fn geometry(kind: &str, input: Value) -> Result<Value, String> {
    serde_json::from_value::<Task>(json!({"kind":kind,"input":input}))
        .unwrap()
        .geometry()
}

fn close(actual: &Value, expected: f64) {
    assert!(
        (actual.as_f64().unwrap() - expected).abs() < 1e-5,
        "{actual} != {expected}"
    );
}

#[test]
fn refining_one_panel_preserves_its_local_scale_at_the_seam() {
    // The left panel stays fixed. On the right the pinned boundary prescribes
    // x -> x/2, so no single affine map can explain all six pins.
    let mut mesh = json!({
        "positions":[[-8,-2],[0,-2],[8,-2],[8,2],[0,2],[-8,2],[1,0]],
        "triangles":[[0,1,4],[0,4,5],[1,2,6],[2,3,6],[3,4,6],[4,1,6]],
        "handles":[
            {"vertex":0,"target":[-8,-2]},{"vertex":1,"target":[0,-2]},
            {"vertex":2,"target":[4,-2]},{"vertex":3,"target":[4,2]},
            {"vertex":4,"target":[0,2]},{"vertex":5,"target":[-8,2]}
        ]
    });
    let coarse = geometry("warp", mesh.clone()).unwrap();
    mesh["positions"]
        .as_array_mut()
        .unwrap()
        .push(json!([3, 0]));
    mesh["triangles"] = json!([
        [0, 1, 4],
        [0, 4, 5],
        [1, 2, 7],
        [2, 3, 7],
        [3, 4, 7],
        [4, 1, 6],
        [1, 7, 6],
        [4, 6, 7]
    ]);
    let refined = geometry("warp", mesh).unwrap();
    for result in [&coarse, &refined] {
        close(&result["positions"][6][0], 0.5);
        close(&result["positions"][6][1], 0.);
    }
    close(&refined["positions"][7][0], 1.5);
}

#[test]
fn translating_triangles_can_swap_places_without_losing_orientation() {
    let mut mesh = json!({
        "positions":[[0,0],[2,0],[0,2],[8,0],[10,0],[8,2]],
        "triangles":[[0,1,2],[3,4,5]],
        "handles":[{"vertex":0,"target":[8,0]},{"vertex":3,"target":[0,0]}],
        "require_linear_orientation":true,"linear_contact":"report"
    });
    let result = geometry("warp", mesh.clone()).unwrap();
    for i in 0..2 {
        close(&result["deformation"][i]["minimum_linear_area_ratio"], 1.);
    }
    let contact = &result["linear_contact"];
    assert_eq!(contact["status"], "possible_contact");
    // Relative speed is 16. The two bases overlap only while |8 - 16t| <= 2.
    let [lo, hi]: [f64; 2] = serde_json::from_value(contact["interval"].clone()).unwrap();
    assert!(
        lo >= 0.375 - 1e-5 && lo <= hi && hi <= 0.625 + 1e-5,
        "{contact}"
    );
    mesh["linear_contact"] = json!("reject");
    assert!(geometry("warp", mesh).is_err());
}

fn camera(yaw: i32) -> Value {
    json!({"target":[0,0,0],"yaw_deg":yaw,"pitch_deg":0,"ortho_height":64,"size":[64,64]})
}

fn projection(yaw: i32, vertex: [i32; 2], tangent: [i32; 3]) -> Value {
    json!({
        "source_camera":camera(0),"target_camera":camera(yaw),
        "mesh":{"positions":[[16,16],vertex,[16,48]],"triangles":[[0,1,2]],"handles":[]},
        "bindings":[{"id":"mark","kind":"material","vertex":1,"point":[0,0,0],
            "source_visible":true,"target_visible":true,"tangent_basis":{"source":[tangent,[0,0,1]]}}]
    })
}

#[test]
fn a_back_view_reverses_the_material_offset_even_at_unit_gain() {
    let mut input = projection(180, [34, 32], [1, 0, 0]);
    let blocked = geometry("project", input.clone()).unwrap();
    let report = &blocked["reports"][0];
    close(&report["tangent_gain"], 1.);
    assert_eq!(report["issues"], json!(["tangent_orientation_reversed"]));
    assert!(blocked["warp"].is_null() && blocked["solution"].is_null());

    input["bindings"][0]["tangent_basis"]["allow_reversal"] = json!(true);
    let allowed = geometry("project", input).unwrap();
    // The origin projects to (32,32) in either view. The two-pixel offset flips.
    close(&allowed["solution"]["positions"][1][0], 30.);
    close(&allowed["solution"]["positions"][1][1], 32.);
}

#[test]
fn a_vertical_residual_does_not_hide_grazing_horizontal_magnification() {
    // Front and side see lengths 1 and 8 along the first tangent. Both see
    // the same vertical direction, the only direction used by this mark.
    let result = geometry("project", projection(90, [32, 34], [1, 8, 0])).unwrap();
    let report = &result["reports"][0];
    close(&report["tangent_gain"], 8.);
    close(&report["transported_residual_px"][1], 2.);
    assert_eq!(report["issues"], json!(["tangent_gain_exceeded"]));
    assert!(result["warp"].is_null() && result["solution"].is_null());
}

fn section(views: &[(&str, i32)], rows: Value) -> Value {
    let views: Vec<_> = views
        .iter()
        .map(|&(id, yaw)| json!({"id":id,"role":"fit","camera":camera(yaw)}))
        .collect();
    let mut result = geometry(
        "multiview",
        json!({
            "views":views,"sections":[{"id":"slice","z":0,"rows":rows}]
        }),
    )
    .unwrap();
    result["sections"][0].take()
}

#[test]
fn cropped_views_need_one_shared_depth_for_each_foreground_pixel() {
    let solve = |last: [i32; 2]| {
        section(
            &[("front", 0), ("side", 90), ("a", 45), ("b", -45)],
            json!([
                {"view":"front","v_px":32,"coverage":"full","foreground_px":[[24,40]]},
                {"view":"side","v_px":32,"coverage":"crop","foreground_px":[[31,33]]},
                {"view":"a","v_px":32,"coverage":"crop","foreground_px":[],"unknown_px":[[26,30]]},
                {"view":"b","v_px":32,"coverage":"crop","foreground_px":[],"unknown_px":[last]}
            ]),
        )
    };
    // |x| <= 8, |y| <= 1 puts both diagonals on canvas. The first demands
    // (x+y)/sqrt(2) <= -2, the second (x-y)/sqrt(2) >= 2. Each alone works.
    let conflict = solve([34, 38]);
    assert_eq!(conflict["status"], "conflict");
    close(&conflict["unexplained_px"]["side"], 2.);
    // With both diagonal windows on the left, x = -5 works for every y.
    assert_eq!(solve([26, 30])["status"], "underconstrained");
}

#[test]
fn partial_foreground_cannot_promote_an_unknown_extent_to_a_loft_station() {
    let solve = |front: Value, unknown: Value| {
        section(
            &[("front", 0), ("side", 90)],
            json!([
                {"view":"front","v_px":32,"coverage":"full","foreground_px":front,"unknown_px":unknown},
                {"view":"side","v_px":32,"coverage":"full","foreground_px":[[24,40]]}
            ]),
        )
    };
    // Both observations permit the same 16x16 square. Only the second
    // confirms its entire width.
    let partial = solve(json!([[24, 32]]), json!([[32, 40]]));
    assert_eq!(partial["status"], "outer_bound");
    let patch = &partial["patches"][0];
    close(&patch["area_xy"], 256.);
    assert_eq!(patch["foreground_views"], 2);
    assert!(patch["loft_station"].is_null());
    let full = solve(json!([[24, 40]]), json!([]));
    assert!(full["patches"][0]["loft_station"].is_object());
}

#[test]
fn a_half_turn_seam_mismatch_intersects_inside_a_single_loft_band() {
    let square = [[-1, -1], [1, -1], [1, 1], [-1, 1]];
    let mut band = json!({
        "first_axis":[1,0,0],"around":4,"steps":1,
        "stations":[
            {"id":"base","center":[0,0,0],"profile":{"kind":"contour","vertices":square}},
            {"id":"top","center":[0,0,2],"profile":{"kind":"contour","vertices":square}}
        ]
    });
    let aligned = geometry("loft", band.clone()).unwrap();
    assert_eq!(aligned["warnings"], json!([]));
    // Both contours still wind counterclockwise. All four connecting edges
    // now meet at (0,0,1), away from any shared endpoint.
    let top = &mut band["stations"][1]["profile"]["vertices"];
    top.as_array_mut().unwrap().rotate_left(2);
    let result = geometry("loft", band).unwrap();
    assert!(
        result["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["kind"] == "local_contact" && w["first_ring"] == 0 && w["second_ring"] == 0),
        "{result}"
    );
}

#[test]
fn a_small_triangle_must_not_disappear_at_the_start_of_a_large_inverted_scale() {
    let side = 1. / 65536.;
    let mut input = json!({
        "positions":[[0,0],[side,0],[0,side]],"triangles":[[0,1,2]],
        "handles":[{"vertex":0,"target":[2048,2048]},{"vertex":1,"target":[0,2048]},
            {"vertex":2,"target":[2048,0]}]
    });
    let result = geometry("warp", input.clone()).unwrap();
    let face = &result["deformation"][0];
    assert!((face["minimum_at"].as_f64().unwrap() - 1. / (134_217_728. + 1.)).abs() < 1e-15);
    assert!(face["minimum_linear_area_ratio"].as_f64().unwrap().abs() < 1e-12);
    input["require_linear_orientation"] = json!(true);
    assert!(geometry("warp", input).is_err());
}

#[test]
fn a_long_column_can_overreach_the_previous_horizontal_edge() {
    let input = json!({
        "first_axis":[1,0,0],"around":3,"steps":1,
        "stations":[
            {"id":"a","center":[0,0,0],"profile":{"kind":"contour","vertices":[[0,0],[1,0],[0,3]]}},
            {"id":"b","center":[0,0,1.5],"profile":{"kind":"contour","vertices":[[0,0],[1,-2.25],[0,3]]}}
        ]
    });
    let result = geometry("loft", input).unwrap();
    let warnings = result["warnings"].as_array().unwrap();
    let w = warnings
        .iter()
        .find(|w| w["kind"] == "uneven_spacing" && w["ring"] == 0)
        .unwrap();
    assert_eq!(w["column"], 1);
    close(&w["along"], 7.3125_f64.sqrt());
    close(&w["across"], 1.);
}

#[test]
fn an_unscoped_marker_rejects_accidental_selection_arguments() {
    use voxlet_authoring::shape_math::{Mask, Region};
    assert!(serde_json::from_value::<Region>(json!({"kind":"all","ids":["a"]})).is_err());
    assert!(serde_json::from_value::<Mask>(json!({"kind":"full","from":[0,0,1]})).is_err());
    assert!(serde_json::from_value::<Task>(json!({"kind":"guide","input":{}})).is_err());
}

#[test]
fn a_thin_seam_can_move_even_when_its_diagonal_dominates_the_residual() {
    // The aligned rest frame shifts by 9. Each seam vertex then has
    // residual 9h/8192 and degree 3072/h + 3h/8192. At h = 1/128 the
    // ratio even falls below a whole-row roundoff estimate, while the
    // boundary forces still require a translation of 3 more pixels.
    for h in [1., 1. / 128.] {
        let input = json!({
            "positions":[[0,0],[4096,0],[6144,0],[0,h],[4096,h],[6144,h]],
            "triangles":[[0,1,4],[0,4,3],[1,2,5],[1,5,4]],
            "handles":[
                {"vertex":0,"target":[0,0]},{"vertex":3,"target":[0,h]},
                {"vertex":2,"target":[6162,0]},{"vertex":5,"target":[6162,h]}
            ],
            "alignment":"rigid","weighting":"cotangent"
        });
        let result = geometry("warp", input).unwrap();
        for i in [1, 4] {
            close(&result["positions"][i][0], 4108.);
        }
    }
}

#[test]
fn opposite_pulls_across_a_pinned_column_do_not_cancel_each_other() {
    let h = 1. / 128.;
    let input = json!({
        "positions":[[0,0],[4096,0],[6144,0],[8192,0],[12288,0],
                     [0,h],[4096,h],[6144,h],[8192,h],[12288,h]],
        "triangles":[[0,1,6],[0,6,5],[1,2,7],[1,7,6],
                     [2,3,8],[2,8,7],[3,4,9],[3,9,8]],
        "handles":[
            {"vertex":0,"target":[18,0]},{"vertex":5,"target":[18,h]},
            {"vertex":2,"target":[6144,0]},{"vertex":7,"target":[6144,h]},
            {"vertex":4,"target":[12270,0]},{"vertex":9,"target":[12270,h]}
        ],
        "alignment":"rigid","weighting":"cotangent"
    });
    let result = geometry("warp", input).unwrap();
    // The center column separates two free blocks. Each outer handle's
    // displacement has weight 1/3 at the nearer unpinned seam.
    for (i, x) in [(1, 4102.), (6, 4102.), (3, 8186.), (8, 8186.)] {
        close(&result["positions"][i][0], x);
    }
}

#[test]
fn a_balanced_strip_still_needs_to_shorten_inside_one_free_block() {
    // The two outer ends move in opposite directions. Their forces sum
    // to zero, but the two quarter points must move by +9 and -9.
    let h = 1. / 512.;
    let input = json!({
        "positions":[[0,0],[2048,0],[6144,0],[8192,0],
                     [0,h],[2048,h],[6144,h],[8192,h]],
        "triangles":[[0,1,5],[0,5,4],[1,2,6],[1,6,5],[2,3,7],[2,7,6]],
        "handles":[
            {"vertex":0,"target":[18,0]},{"vertex":4,"target":[18,h]},
            {"vertex":3,"target":[8174,0]},{"vertex":7,"target":[8174,h]}
        ],
        "alignment":"rigid","weighting":"cotangent"
    });
    let result = geometry("warp", input).unwrap();
    for (i, x) in [(1, 2057.), (5, 2057.), (2, 6135.), (6, 6135.)] {
        close(&result["positions"][i][0], x);
    }
}

#[test]
fn a_rotated_strip_preserves_the_compression_at_different_scales() {
    // Quarter-turn the result and translate it away from the origin. The
    // length correction must now propagate along y on both sides of the strip.
    for scale in [0.25, 1., 2.] {
        let h = scale / 512.;
        let right = 8192. * scale;
        let q = right * 0.25;
        let end = right - q;
        let low = 512. + 18. * scale;
        let high = 512. + right - 18. * scale;
        let result = geometry(
            "warp",
            json!({
                "positions":[[0,0],[q,0],[end,0],[right,0],[0,h],[q,h],[end,h],[right,h]],
                "triangles":[[0,1,5],[0,5,4],[1,2,6],[1,6,5],[2,3,7],[2,7,6]],
                "handles":[
                    {"vertex":0,"target":[64,low]},{"vertex":4,"target":[64.-h,low]},
                    {"vertex":3,"target":[64,high]},{"vertex":7,"target":[64.-h,high]}
                ],
                "alignment":"rigid","weighting":"cotangent"
            }),
        )
        .unwrap();
        for (i, y) in [(1, 2057.), (5, 2057.), (2, 6135.), (6, 6135.)] {
            close(
                &result["positions"][i][0],
                if i < 4 { 64. } else { 64. - h },
            );
            close(&result["positions"][i][1], 512. + y * scale);
        }
    }
}

fn five_panel_strip(w: f64, h: f64) -> Value {
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    for j in 0..=5 {
        let x = f64::from(j) * w;
        positions.extend([[x, 0.], [x, h]]);
        let a = j * 2;
        if j < 5 {
            triangles.extend([[a, a + 2, a + 3], [a, a + 3, a + 1]]);
        }
    }
    json!({"positions":positions,"triangles":triangles,"alignment":"rigid","weighting":"cotangent"})
}

#[test]
fn compression_reaches_strip_vertices_with_no_initial_force() {
    // Only the first and last free columns touch a pin. Their forces can
    // vanish while the two inner columns still need to move. A stiff end
    // must not set the stopping tolerance for the entire soft interior.
    let w = 2048.;
    for h in [0.25, 1. / 512.] {
        for k in [1., 4194304.] {
            let mut input = five_panel_strip(w, h);
            input["handles"] = json!([
                {"vertex":0,"target":[18,0]},{"vertex":1,"target":[18,h]},
                {"vertex":10,"target":[10222,0]},{"vertex":11,"target":[10222,h]}
            ]);
            input["stiffness"] = json!([k, k, 1, 1, 1, 1, 1, 1, k, k]);
            let result = geometry("warp", input).unwrap();
            // Series loading: each segment shortens in proportion to 1/k.
            // At k=1 the four interior offsets are 10.8, 3.6, -3.6, -10.8.
            let drop = 36. / (3. + 2. / k);
            for j in 1..=4 {
                let delta = 18. - drop * (1. / k + (j - 1) as f64);
                let expected = f64::from((j as f64 * w + delta) as f32);
                for i in [2 * j, 2 * j + 1] {
                    close(&result["positions"][i][0], expected);
                }
            }
        }
    }
}

#[test]
fn oblique_rotation_of_a_thin_strip_survives_local_rotation_updates() {
    // Choose lengths that keep the 3-4-5 rotated target vertices exactly
    // representable even at the thin edge. The width remains unchanged.
    let (w, h) = (2560., 5. / 1024.);
    let target = |i: usize| {
        let j = (i / 2) as f64;
        let x = j * w + 20. - 8. * j;
        let y = (i % 2) as f64 * h;
        [31. + (3. * x - 4. * y) / 5., 31. + (4. * x + 3. * y) / 5.]
    };
    let mut input = five_panel_strip(w, h);
    input["handles"] = json!([0, 1, 10, 11].map(|i| json!({"vertex":i,"target":target(i)})));
    input["weighting"] = json!("positive_cotangent");
    input["arap_steps"] = json!(3);
    let result = geometry("warp", input).unwrap();
    for i in 0..12 {
        for (axis, value) in target(i).into_iter().enumerate() {
            close(&result["positions"][i][axis], f64::from(value as f32));
        }
    }
}

#[test]
fn a_rounded_diagonal_pull_preserves_the_centers_of_thin_sections() {
    // Average each pair of rows: the opposing transverse forces cancel.
    // Use the actual f32 pins to distinguish rotation rounding from solver drift.
    let (w, h) = (2048_f64, 1. / 512.);
    let mut input = five_panel_strip(w, h);
    for deg in [15_f64, 45., 71.] {
        let (sin, cos) = deg.to_radians().sin_cos();
        let mut pins = [0, 1, 10, 11].map(|i| {
            let x = if i < 2 { 1. } else { w * 5. - 1. };
            let y = if i % 2 == 0 { 0. } else { h };
            [(x * cos - y * sin) as f32, (x * sin + y * cos) as f32]
        });
        pins[2][0] = pins[2][0].next_up();
        input["handles"] = json!([0, 1, 10, 11]
            .into_iter()
            .zip(pins)
            .map(|(vertex, target)| json!({"vertex":vertex,"target":target}))
            .collect::<Vec<_>>());
        let result = geometry("warp", input.clone()).unwrap();
        for j in 1..=4 {
            let t = j as f64 / 5.;
            for axis in [0, 1] {
                let p = pins.map(|v| f64::from(v[axis]));
                let expected = 0.5 * ((1. - t) * (p[0] + p[1]) + t * (p[2] + p[3]));
                let [a, b] =
                    [2 * j, 2 * j + 1].map(|i| result["positions"][i][axis].as_f64().unwrap());
                let rounding = f64::from(f32::EPSILON) * a.abs().max(b.abs());
                assert!((0.5 * (a + b) - expected).abs() <= rounding);
            }
        }
    }
}
