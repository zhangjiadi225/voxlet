use super::{solve, Axis, Candidate, Evaluation, Search, MAX_ROUNDS};

const UNIT: Axis = Axis {
    lo: 0.,
    hi: 1.,
    cost: 1.,
};

fn measured(residuals: Vec<f64>) -> Evaluation {
    Evaluation {
        residuals,
        branch: Vec::new(),
    }
}

#[test]
fn interior_solution_is_absent_from_every_two_axis_slice() {
    let edge = |p: &[f32]| {
        measured(vec![
            1. - 2. * f64::from(p[0]),
            1. - 4. * f64::from(p[1]),
            1. - 8. * f64::from(p[2]),
        ])
    };
    let mut seen = Vec::new();
    let fit = solve(&[UNIT; 3], &[0.; 3], edge(&[0.; 3]), 32, |p| {
        seen.push(p.to_vec());
        Ok(Some(edge(p)))
    })
    .unwrap();
    assert!(fit.report.final_worst < 1e-5);
    assert!(seen.contains(&fit.values));
    assert_eq!(fit.report.observations, seen.len());
}

#[test]
fn twelve_controls_are_fitted_against_linked_targets_together() {
    // Each axis participates in three rows. Strict diagonal dominance gives
    // a unique solution, and the distinct targets rule out a shared slider.
    let rig = |p: &[f32]| {
        let e = |i: usize| f64::from(p[i % 12]) - ((i % 12) + 1) as f64 / 32.;
        measured(
            (0..12)
                .map(|i| e(i) + 0.25 * e(i + 1) - 0.125 * e(i + 5))
                .collect(),
        )
    };
    let start = [0.; 12];
    let fit = solve(&[UNIT; 12], &start, rig(&start), 128, |p| Ok(Some(rig(p)))).unwrap();
    assert!(fit.report.final_worst < 1e-5);
    for (i, &x) in fit.values.iter().enumerate() {
        assert!((x - (i + 1) as f32 / 32.).abs() < 1e-4);
    }
}

#[test]
fn redundant_axes_share_motion_by_normalized_cost() {
    // Both axes have the same derivative after normalization. The second
    // costs four times as much, hence the approximate 0.4 + 0.1 split.
    let axes = [
        UNIT,
        Axis {
            lo: -5.,
            hi: 5.,
            cost: 4.,
        },
    ];
    let fit = solve(&axes, &[0., -5.], measured(vec![-0.5]), 3, |p| {
        Ok(Some(measured(vec![
            f64::from(p[0]) + f64::from(p[1]) / 10.,
        ])))
    })
    .unwrap();
    assert!((fit.values[0] - 0.4).abs() < 1e-4);
    assert!((fit.values[1] + 4.).abs() < 1e-4);
    let model = fit.report.last_linearization.unwrap();
    assert_eq!(model.strongest_pair, Some([0, 1]));
    assert_eq!(model.abs_cosine, Some(1.));
    assert_eq!(model.rank_upper_bound, 1);
}

#[test]
fn another_axis_can_compensate_after_a_bound_is_reached() {
    let start = [0.95_f32, 0.];
    let sum = |p: &[f32]| measured(vec![f64::from(p[0]) + f64::from(p[1]) - 1.4]);
    let fit = solve(&[UNIT; 2], &start, sum(&start), 4, |p| Ok(Some(sum(p)))).unwrap();
    assert_eq!(fit.report.at_upper, [0]);
    assert!((fit.values[1] - 0.4).abs() < 1e-4);
}

#[test]
fn joint_probe_escapes_flat_coordinate_slices() {
    let fit = solve(&[UNIT; 3], &[0., 1., 0.], measured(vec![-0.125]), 4, |p| {
        Ok(Some(measured(vec![
            f64::from(p[0] * (1. - p[1]) * p[2]) - 0.125,
        ])))
    })
    .unwrap();
    assert_eq!(fit.values, [0.5; 3]);
    assert_eq!(fit.report.stop, "satisfied");
    assert_eq!(
        fit.report.last_linearization.unwrap().insensitive,
        [0, 1, 2]
    );
}

#[test]
fn tiny_budget_can_still_move_every_axis() {
    let fit = solve(
        &[UNIT; 128],
        &[0.; 128],
        measured(vec![-0.5; 128]),
        3,
        |p| {
            Ok(Some(measured(
                p.iter().map(|&x| f64::from(x) - 0.5).collect(),
            )))
        },
    )
    .unwrap();
    assert_eq!(fit.values, [0.5; 128]);
    assert_eq!(fit.report.observations, 1);
}

#[test]
fn branch_switches_can_win_but_cannot_supply_a_secant() {
    let fit = solve(&[UNIT], &[0.5], measured(vec![1.]), 3, |p| {
        Ok((p[0] < 0.5).then(|| Evaluation {
            residuals: vec![0.3],
            branch: vec!["alternate".into()],
        }))
    })
    .unwrap();
    assert_eq!(fit.report.final_worst, 0.3);
    assert_eq!(fit.report.branch_changes, 1);
    assert_eq!(fit.report.missing, 2);
    let model = fit.report.last_linearization.unwrap();
    assert!(model.usable.is_empty());
    assert_eq!(model.inconclusive, [0]);
}

#[test]
fn a_major_conflict_is_not_averaged_away_by_many_small_errors() {
    let errors = |x: f64| {
        let mut r = vec![x; 129];
        r[0] -= 1.;
        measured(r)
    };
    let fit = solve(&[UNIT], &[0.], errors(0.), 6, |p| {
        Ok(Some(errors(f64::from(p[0]))))
    })
    .unwrap();
    assert_eq!(fit.values, [0.5]);
    assert_eq!(fit.report.final_worst, 0.5);
    assert_ne!(fit.report.stop, "satisfied");
}

#[test]
fn adjacent_float_bounds_and_tiny_budgets_remain_hard_limits() {
    let axis = Axis {
        lo: 1.,
        hi: 1_f32.next_up(),
        cost: 1.,
    };
    for budget in [0, 1, 2, 5, 129] {
        let mut count = 0;
        let fit = solve(
            &[axis; 128],
            &[axis.lo; 128],
            measured(vec![1.]),
            budget,
            |p| {
                count += 1;
                assert!(p.iter().all(|&x| x == axis.lo || x == axis.hi));
                Ok(None)
            },
        )
        .unwrap();
        assert!(count <= budget);
        assert_eq!(fit.report.observations, count);
        assert_eq!(fit.report.missing, count);
        assert_eq!(fit.values, [axis.lo; 128]);
    }
}

#[test]
fn tied_maxima_need_a_common_descent_not_a_gradient_sum() {
    // The sum of the two worst gradients points uphill for the second row.
    // Neither a single-axis perturbation nor a same-amplitude diagonal helps.
    let axes = [Axis {
        lo: -1.,
        hi: 1.,
        cost: 1.,
    }; 2];
    let competing = |p: &[f32]| {
        let (u, v) = (f64::from(p[0]) / 2., f64::from(p[1]) / 2.);
        let mut rows = vec![0.1 + u - 0.5 * v; 102];
        rows[0] = 1. + 10. * u + 25. * v;
        rows[1] = 1. - 3. * u - 6. * v;
        measured(rows)
    };
    // Four central probes leave just one observation for a joint step.
    let fit = solve(&axes, &[0.; 2], competing(&[0.; 2]), 5, |p| {
        Ok(Some(competing(p)))
    })
    .unwrap();
    assert!(fit.report.final_worst < 0.79);
    assert_eq!(fit.report.accepted_steps, 1);
}

#[test]
fn a_steep_ridge_between_adjacent_floats_keeps_both_rows_active() {
    let start = [0.6_f32; 2];
    let ridge = |p: &[f32]| {
        let (u, v) = (f64::from(p[0]) - 0.6, f64::from(p[1]) - 0.6);
        let mut rows = vec![0.1 + 10. * u - 5. * v; 102];
        rows[0] = 1. + 100. * u + 250. * v;
        rows[1] = 0.9999 - 30. * u - 60. * v;
        measured(rows)
    };
    let fit = solve(&[UNIT; 2], &start, ridge(&start), 10, |p| {
        Ok(Some(ridge(p)))
    })
    .unwrap();
    assert!(fit.report.final_worst < 0.79);
}

#[test]
fn an_expensive_weak_control_gets_less_motion_in_a_redundant_fit() {
    let first = Axis {
        lo: -0.5,
        hi: 0.5,
        cost: 1.,
    };
    for cost in [1., 100.] {
        let axes = [first, Axis { cost, ..first }];
        let fit = solve(&axes, &[0.; 2], measured(vec![1.]), 5, |p| {
            Ok(Some(measured(vec![
                1. + 100. * f64::from(p[0]) + 0.1 * f64::from(p[1]),
            ])))
        })
        .unwrap();
        let ratio = f64::from(fit.values[1]) / f64::from(fit.values[0]);
        assert!((ratio - 0.001 / cost).abs() < 1e-9);
        assert!(fit.report.final_worst < 1e-6);
    }
}

#[test]
fn an_independent_tiny_row_does_not_erase_motion_costs() {
    let axis = Axis {
        lo: -0.5,
        hi: 0.5,
        cost: 1.,
    };
    let axes = [axis, Axis { cost: 100., ..axis }, axis];
    let system = |p: &[f32]| {
        measured(vec![
            1. + 100. * f64::from(p[0]) + 0.1 * f64::from(p[1]),
            1e-12 * (f64::from(p[2]) - 0.25),
        ])
    };
    let fit = solve(&axes, &[0.; 3], system(&[0.; 3]), 7, |p| {
        Ok(Some(system(p)))
    })
    .unwrap();
    let ratio = f64::from(fit.values[1]) / f64::from(fit.values[0]);
    assert!((ratio - 1e-5).abs() < 1e-9);
    assert_eq!(fit.values[2], 0.25);
}

#[test]
fn an_unreachable_row_cannot_distort_an_independent_cost_split() {
    let axis = Axis {
        lo: -0.5,
        hi: 0.5,
        cost: 1.,
    };
    let costly = Axis { cost: 100., ..axis };
    for hinge in [false, true] {
        let goals = |p: &[f32]| {
            let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            let mut r = vec![0.01 + 100. * x + 0.1 * y, 0.001 + 1e-5 * z];
            if hinge {
                r.push((-1e-6 * y).max(0.));
            }
            measured(r)
        };
        let fit = solve(&[axis, costly, costly], &[0.; 3], goals(&[0.; 3]), 7, |p| {
            Ok(Some(goals(p)))
        })
        .unwrap();
        assert_eq!(fit.values[2], -0.5);
        assert!((fit.values[1] / fit.values[0] - 1e-5).abs() < 1e-9);
        assert!((fit.report.final_worst - 0.000995).abs() < 1e-12);
    }
}

#[test]
fn a_bound_redistributes_motion_even_with_zero_or_repeated_rows() {
    let axis = Axis {
        lo: -0.5,
        hi: 0.5,
        cost: 1.,
    };
    let costly = Axis { cost: 100., ..axis };
    for repeat in [false, true] {
        let goals = |p: &[f32]| {
            let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            let primary = 0.6e-5 + 1e-5 * x + 1e-5 * y + 1e-10 * z;
            let mut r = vec![primary, 0.];
            if repeat {
                r.extend([primary, -primary]);
            }
            measured(r)
        };
        let fit = solve(&[axis, costly, costly], &[0.; 3], goals(&[0.; 3]), 7, |p| {
            Ok(Some(goals(p)))
        })
        .unwrap();
        assert_eq!(fit.values[0], -0.5);
        assert!((fit.values[1] + 0.1).abs() < 1e-6);
        assert!((fit.values[2] + 1e-6).abs() < 1e-10);
        assert!(fit.report.final_worst < 1e-11);
    }
}

#[test]
fn a_later_control_touching_both_groups_keeps_them_coupled() {
    let axis = Axis {
        lo: -0.5,
        hi: 0.5,
        cost: 1.,
    };
    let goals = |p: &[f32]| {
        let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
        measured(vec![x + z - 0.4, y + z - 0.1, z - 0.2])
    };
    let fit = solve(&[axis; 3], &[0.; 3], goals(&[0.; 3]), 7, |p| {
        Ok(Some(goals(p)))
    })
    .unwrap();
    for (x, target) in fit.values.into_iter().zip([0.2, -0.1, 0.2]) {
        assert!((x - target).abs() < 1e-5);
    }
}

#[test]
fn minimum_cost_projection_respects_the_control_shared_by_two_goals() {
    // x + y = 0.3, y + z = 0.4. Minimize x² + 2y² + z² on that line.
    let axes = [UNIT, Axis { cost: 2., ..UNIT }, UNIT];
    let system = |p: &[f32]| {
        measured(vec![
            f64::from(p[0]) + f64::from(p[1]) - 0.3,
            f64::from(p[1]) + f64::from(p[2]) - 0.4,
        ])
    };
    let fit = solve(&axes, &[0.; 3], system(&[0.; 3]), 4, |p| {
        Ok(Some(system(p)))
    })
    .unwrap();
    for (x, target) in fit.values.into_iter().zip([0.125, 0.175, 0.225]) {
        assert!((x - target).abs() < 1e-6);
    }
}

#[test]
fn small_hinges_cannot_discard_the_smooth_competing_rows() {
    let axes = [Axis {
        lo: -1.,
        hi: 1.,
        cost: 1.,
    }; 2];
    let competing = |p: &[f32]| {
        let (u, v) = (f64::from(p[0]) / 2., f64::from(p[1]) / 2.);
        let mut rows = vec![0.1 + u - 0.5 * v; 102];
        rows[0] = 1. + 10. * u + 25. * v;
        rows[1] = 1. - 3. * u - 6. * v;
        rows.extend([(0.01 * u).max(0.), (0.01 * v).max(0.)]);
        measured(rows)
    };
    let fit = solve(&axes, &[0.; 2], competing(&[0.; 2]), 5, |p| {
        Ok(Some(competing(p)))
    })
    .unwrap();
    assert!(fit.report.final_worst < 0.79);
    let model = fit.report.last_linearization.unwrap();
    assert_eq!(model.usable, [0, 1]);
    assert_eq!(model.inconsistent_slopes, [0, 1]);
}

#[test]
fn a_hinge_on_a_tied_worst_row_preserves_both_joint_directions() {
    let axes = [Axis {
        lo: -1.,
        hi: 1.,
        cost: 1.,
    }; 2];
    for mirror in [-1_f64, 1.] {
        let goals = |p: &[f32]| {
            let u = mirror * f64::from(p[0]) / 2.;
            let v = f64::from(p[1]) / 2.;
            measured(vec![1. + 10. * u.max(0.) + 25. * v, 1. - 3. * u - 6. * v])
        };
        let fit = solve(&axes, &[0.; 2], goals(&[0.; 2]), 5, |p| Ok(Some(goals(p)))).unwrap();
        assert!(fit.report.final_worst < 0.79);
        assert!(mirror * f64::from(fit.values[0]) > 0. && fit.values[1] < 0.);
    }
}

#[test]
fn constant_and_repeated_view_rows_do_not_hide_the_minimum_cost_solution() {
    let axes = [Axis { cost: 1e6, ..UNIT }, UNIT, UNIT];
    for repeat in [false, true] {
        let goals = |p: &[f32]| {
            let joint = f64::from(p[0]) + f64::from(p[1]) - 0.5;
            let mut r = vec![joint, 1e-12 * (f64::from(p[2]) - 0.25), 0.];
            if repeat {
                r.extend([joint, joint]);
            }
            measured(r)
        };
        let fit = solve(&axes, &[0.; 3], goals(&[0.; 3]), 4, |p| Ok(Some(goals(p)))).unwrap();
        assert!((fit.values[0] / fit.values[1] - 1e-6).abs() < 1e-9);
        assert_eq!(fit.values[2], 0.25);
        assert!(fit.report.final_worst < 1e-6);
    }
}

#[test]
fn the_first_satisfied_probe_still_gives_cheaper_axes_a_chance() {
    let axes = [Axis { cost: 1e6, ..UNIT }, UNIT];
    for origin in [0_f32, 1.] {
        let mut seen = Vec::new();
        let fit = solve(&axes, &[origin; 2], measured(vec![0.01]), 3, |p| {
            seen.push(p.to_vec());
            let motion = (p[0] - origin + p[1] - origin).abs();
            Ok(Some(measured(vec![(0.01 - f64::from(motion)).max(0.)])))
        })
        .unwrap();
        assert_eq!(fit.report.stop, "satisfied");
        assert_eq!(seen.len(), 2);
        assert_eq!(fit.values[0], origin);
        assert!((fit.values[1] - origin).abs() >= 0.01);
    }
}

#[test]
fn a_strong_column_does_not_freeze_a_weak_coupled_axis() {
    let axes = [Axis {
        lo: -0.5,
        hi: 0.5,
        cost: 1.,
    }; 2];
    let scaled = |p: &[f32]| {
        let (x, y) = (f64::from(p[0]), f64::from(p[1]));
        measured(vec![1e5 * x + 10. * y, y + 0.1])
    };
    let fit = solve(&axes, &[0.; 2], scaled(&[0.; 2]), 16, |p| {
        Ok(Some(scaled(p)))
    })
    .unwrap();
    assert!(fit.report.final_worst < 1e-6);
    assert!((fit.values[0] - 1e-5).abs() < 1e-9);
    assert!((fit.values[1] + 0.1).abs() < 1e-6);
}

#[test]
fn asymmetric_cusp_has_no_central_descent() {
    let axis = Axis {
        lo: -1.,
        hi: 1.,
        cost: 1.,
    };
    let fit = solve(&[axis], &[0.], measured(vec![1.]), 4, |p| {
        let x = f64::from(p[0]);
        Ok(Some(measured(vec![if x >= 0. {
            1. + x
        } else {
            1. - 10. * x
        }])))
    })
    .unwrap();
    assert_eq!(fit.values, [0.]);
    let model = fit.report.last_linearization.unwrap();
    assert_eq!(model.inconsistent_slopes, [0]);
    assert!(model.usable.is_empty());
}

#[test]
fn a_blocked_axis_can_leave_its_bound_during_a_joint_step() {
    let coupled = |p: &[f32]| {
        let (x, y) = (f64::from(p[0]), f64::from(p[1]));
        measured(vec![x - y + 0.1, y - 0.3])
    };
    let fit = solve(&[UNIT; 2], &[0.; 2], coupled(&[0.; 2]), 3, |p| {
        Ok(Some(coupled(p)))
    })
    .unwrap();
    assert!((fit.values[0] - 0.2).abs() < 1e-5);
    assert!((fit.values[1] - 0.3).abs() < 1e-5);
}

#[test]
fn a_better_branch_immediately_changes_the_linearization_anchor() {
    let mut first = true;
    let fit = solve(&[UNIT; 3], &[0.; 3], measured(vec![1.]), 6, |p| {
        if !first {
            // Sampling axis 1 or 2 at the stale origin would violate this.
            assert!(p[0] > 0.);
        }
        first = false;
        Ok(Some(Evaluation {
            residuals: vec![0.5],
            branch: vec!["new".into()],
        }))
    })
    .unwrap();
    assert_eq!(fit.report.branch_changes, 1);
    assert_eq!(fit.report.final_worst, 0.5);
}

#[test]
fn repeated_adjacent_float_probes_are_charged_only_once() {
    let axis = Axis {
        lo: 1.,
        hi: 1_f32.next_up(),
        cost: 1.,
    };
    let fit = solve(&[axis], &[1.], measured(vec![1.]), 64, |p| {
        assert_eq!(p, &[axis.hi]);
        Ok(None)
    })
    .unwrap();
    assert_eq!(fit.report.observations, 1);
    assert_eq!(fit.report.missing, 1);
    assert_eq!(fit.report.stop, "stalled");
    assert!(fit.report.iterations <= MAX_ROUNDS);
}

#[test]
fn repeated_measurements_supply_secants_only_on_their_original_branch() {
    let seed = Candidate::new(vec![0.], measured(vec![1.]), 1).unwrap();
    let mut search = Search::new(&[UNIT], seed.clone(), 8, |p: &[f32]| {
        Ok(Some(if p[0] < 0.25 {
            measured(vec![2.])
        } else {
            Evaluation {
                residuals: vec![if p[0] < 0.5 { 2. } else { 0.25 }],
                branch: vec!["changed".into()],
            }
        }))
    });
    for _ in 0..2 {
        assert_eq!(search.probe(&seed, vec![0.125]).unwrap(), Some(vec![2.]));
    }
    assert_eq!(search.report.observations, 1);
    assert_eq!(search.probe(&seed, vec![0.25]).unwrap(), None);
    assert_eq!(search.probe(&seed, vec![0.5]).unwrap(), None);
    let changed = search.best.clone();
    assert_eq!(search.probe(&changed, vec![0.25]).unwrap(), Some(vec![2.]));
    assert_eq!(search.probe(&changed, vec![0.125]).unwrap(), None);
    assert_eq!(search.report.observations, 5);
    assert_eq!(search.report.missing, 0);
}

#[test]
fn expired_multiframe_residuals_can_be_measured_again_within_budget() {
    let seed = Candidate::new(vec![0.; 64], measured(vec![1.; 8192]), 8192).unwrap();
    let mut search = Search::new(&[UNIT; 64], seed.clone(), 66, |_: &[f32]| {
        Ok(Some(measured(vec![2.; 8192])))
    });
    for i in 0..64 {
        let mut p = seed.values.clone();
        p[i] = 0.5;
        assert!(search.probe(&seed, p).unwrap().is_some());
    }
    assert!(search.probe(&seed, vec![0.25; 64]).unwrap().is_some());
    let mut first = seed.values.clone();
    first[0] = 0.5;
    assert!(search.probe(&seed, first).unwrap().is_some());
    assert_eq!(search.report.observations, 66);
    assert_eq!(search.report.missing, 0);
}

#[test]
fn invalid_residuals_and_fatal_observer_errors_propagate() {
    for bad in [vec![f64::NAN], vec![0., 0.]] {
        assert!(solve(&[UNIT], &[0.], measured(vec![1.]), 1, |_| {
            Ok(Some(measured(bad.clone())))
        })
        .is_err());
    }
    assert_eq!(
        solve(&[UNIT], &[0.], measured(vec![1.]), 1, |_| {
            Err("scene failed".into())
        })
        .unwrap_err(),
        "scene failed"
    );
}
