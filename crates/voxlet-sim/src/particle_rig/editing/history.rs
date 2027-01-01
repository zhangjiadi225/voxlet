//! Bounded undo/redo commit history and layer stack upsert helpers for live particle rig editing.

use super::*;

mod migration;

/// Maximum number of snapshots retained in a [`History`] rolling window.
const MAX_COMMITS: usize = 128;

/// Bounded undo/redo snapshot history for live editing layer stacks.
///
/// The initial state (`cursor == 0`) represents either the implicit empty layer stack `&[]`
/// or the pre-window baseline snapshot retained when older commits roll out of the window.
/// Applied commits occupy `commits[..cursor]`, and redoable commits occupy `commits[cursor..]`.
/// When more than 128 commits are recorded, the oldest commits are evicted from the front
/// and the last evicted snapshot becomes the pre-window baseline.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<Vec<Layer>>,
    commits: Vec<Vec<Layer>>,
    cursor: usize,
}

impl History {
    /// Creates an empty history positioned at the implicit empty initial state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the currently active layer stack, the pre-window baseline (or `&[]`) at
    /// `cursor == 0`, and safely returns `&[]` without panicking if the cursor is out of bounds.
    pub fn layers(&self) -> &[Layer] {
        let Some(idx) = self.cursor.checked_sub(1) else {
            return self.base.as_deref().unwrap_or_default();
        };
        self.commits.get(idx).map_or(&[], Vec::as_slice)
    }

    /// Validates `layers` against `rig` and replaces the entire active layer stack.
    ///
    /// - Validation and cursor bounds checks run before any mutation so a failed commit
    ///   never discards the existing redo branch.
    /// - Committing a stack equal to the currently active stack is a no-op and preserves redo.
    /// - A new distinct commit drops any redo branch and rolls the oldest commits into the
    ///   pre-window baseline when exceeding the 128-commit limit.
    pub fn commit(&mut self, rig: &Rig, layers: Vec<Layer>) -> Result<(), String> {
        self.check_cursor()?;
        validate_layers(rig, &layers)?;

        if self.layers() == layers.as_slice() {
            return Ok(());
        }

        self.commits.truncate(self.cursor);
        self.commits.push(layers);
        if self.commits.len() > MAX_COMMITS {
            let excess = self.commits.len() - MAX_COMMITS;
            if let Some(evicted) = self.commits.drain(..excess).next_back() {
                self.base = Some(evicted);
            }
        }
        self.cursor = self.commits.len();
        Ok(())
    }

    /// Moves the cursor one step backward toward the initial state or pre-window baseline.
    pub fn undo(&mut self) -> Result<(), String> {
        self.check_cursor()?;
        if self.cursor == 0 {
            return Err("nothing to undo".to_string());
        }
        self.cursor -= 1;
        Ok(())
    }

    /// Moves the cursor one step forward into the redo branch.
    pub fn redo(&mut self) -> Result<(), String> {
        self.check_cursor()?;
        if self.cursor == self.commits.len() {
            return Err("nothing to redo".to_string());
        }
        self.cursor += 1;
        Ok(())
    }

    /// Returns `true` when the cursor is valid and at least one commit can be undone.
    pub fn can_undo(&self) -> bool {
        self.cursor > 0 && self.cursor <= self.commits.len()
    }

    /// Returns `true` when at least one commit exists ahead of the cursor for redo.
    pub fn can_redo(&self) -> bool {
        self.cursor < self.commits.len()
    }

    /// Fully validates the history structure, cursor bounds, capacity, optional pre-window
    /// baseline, and every stored commit snapshot (including redo entries) against `rig`.
    pub fn validate(&self, rig: &Rig) -> Result<(), String> {
        if self.commits.len() > MAX_COMMITS {
            return Err(format!(
                "history contains {} commits, exceeding maximum {}",
                self.commits.len(),
                MAX_COMMITS
            ));
        }
        self.check_cursor()?;

        if let Some(base) = &self.base {
            validate_layers(rig, base).map_err(|err| format!("history base invalid: {err}"))?;
        }

        for (index, snapshot) in self.commits.iter().enumerate() {
            validate_layers(rig, snapshot)
                .map_err(|err| format!("history commit {index} invalid: {err}"))?;
        }
        Ok(())
    }

    fn check_cursor(&self) -> Result<(), String> {
        if self.cursor > self.commits.len() {
            return Err(format!(
                "history cursor {} exceeds commit count {}",
                self.cursor,
                self.commits.len()
            ));
        }
        Ok(())
    }
}

/// Applies `updates` onto `base`, replacing matching [`ParticleKey`] entries in place
/// and appending new keys in order.
///
/// Rejects empty `updates`, duplicated keys within `updates`, invalid layers, or any
/// resulting stack that violates [`validate_layers`].
pub fn upsert(rig: &Rig, base: &[Layer], updates: Vec<Layer>) -> Result<Vec<Layer>, String> {
    if updates.is_empty() {
        return Err("upsert requires at least one layer update".to_string());
    }
    validate_layers(rig, &updates)?;

    let mut next = base.to_vec();
    for layer in updates {
        if let Some(existing) = next.iter_mut().find(|entry| entry.key == layer.key) {
            *existing = layer;
        } else {
            next.push(layer);
        }
    }

    validate_layers(rig, &next)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const TEST_ASSET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn test_rig() -> Rig {
        let spec = Spec {
            asset: TEST_ASSET.to_string(),
            size: [2, 2],
            local: [0, 0, 2, 2],
            step: 1,
            parts: vec![String::new(), "body".to_string()],
            channels: BTreeMap::new(),
            fields: Vec::new(),
            overlays: Vec::new(),
            presets: BTreeMap::new(),
            visemes: BTreeMap::new(),
            springs: Vec::new(),
        };
        let rgba = vec![
            10, 20, 30, 255, // (0, 0)
            40, 50, 60, 255, // (1, 0)
            70, 80, 90, 255, // (0, 1)
            100, 110, 120, 255, // (1, 1)
        ];
        let owners = vec![1, 1, 1, 1];
        Rig {
            spec,
            rgba,
            owners,
            payload: Vec::new(),
        }
    }

    fn color_layer(x: u32, y: u32, rgb: [u8; 3]) -> Layer {
        Layer {
            key: ParticleKey {
                asset: TEST_ASSET.to_string(),
                element: Element::Pixel { x, y },
            },
            radius: 24.0,
            color: Some(Color {
                rgb,
                scope: Scope::Point,
                mix: 1.0,
                tint: false,
            }),
            shape: None,
            motion: None,
        }
    }

    fn invalid_layer() -> Layer {
        Layer {
            key: ParticleKey {
                asset: TEST_ASSET.to_string(),
                element: Element::Pixel { x: 0, y: 0 },
            },
            radius: 24.0,
            color: None,
            shape: None,
            motion: None,
        }
    }

    #[test]
    fn undo_to_oldest_can_redo_and_failed_commit_keeps_redo() {
        let rig = test_rig();
        let mut history = History::new();
        assert!(history.layers().is_empty());
        assert!(!history.can_undo());
        assert!(!history.can_redo());

        let first = vec![color_layer(0, 0, [255, 0, 0])];
        let second = vec![color_layer(0, 0, [0, 255, 0])];

        history.commit(&rig, first.clone()).unwrap();
        history.commit(&rig, second.clone()).unwrap();
        assert_eq!(history.layers(), second.as_slice());

        // Step back one commit so `second` sits on the redo branch.
        history.undo().unwrap();
        assert_eq!(history.layers(), first.as_slice());
        assert!(history.can_redo());

        // Failed commit must be atomic and preserve the redo branch.
        assert!(history.commit(&rig, vec![invalid_layer()]).is_err());
        assert_eq!(history.layers(), first.as_slice());
        assert!(history.can_redo());

        // No-op equal commit must also preserve the redo branch.
        history.commit(&rig, first.clone()).unwrap();
        assert!(history.can_redo());

        // Undo all the way to the implicit empty initial state, then redo back.
        history.undo().unwrap();
        assert!(history.layers().is_empty());
        assert!(!history.can_undo());
        assert!(history.can_redo());
        assert!(history.undo().is_err());

        history.redo().unwrap();
        assert_eq!(history.layers(), first.as_slice());
        history.redo().unwrap();
        assert_eq!(history.layers(), second.as_slice());
        assert!(!history.can_redo());
    }

    #[test]
    fn corrupted_cursor_and_redo_validation_never_panic() {
        let rig = test_rig();
        let mut corrupt: History =
            serde_json::from_str(r#"{"commits":[],"cursor":42}"#).expect("deserialize");
        assert!(corrupt.layers().is_empty());
        assert!(!corrupt.can_undo());
        assert!(!corrupt.can_redo());
        assert!(corrupt.undo().is_err());
        assert!(corrupt.redo().is_err());
        assert!(corrupt
            .commit(&rig, vec![color_layer(0, 0, [1, 2, 3])])
            .is_err());
        assert!(corrupt.validate(&rig).is_err());

        // Invalid snapshot sitting in the redo branch must still be caught by validate.
        let mut with_bad_redo = History::new();
        with_bad_redo
            .commit(&rig, vec![color_layer(0, 0, [10, 20, 30])])
            .unwrap();
        with_bad_redo.commits.push(vec![invalid_layer()]);
        assert!(with_bad_redo.validate(&rig).is_err());

        // Invalid pre-window baseline must also be caught by validate.
        let with_bad_base = History {
            base: Some(vec![invalid_layer()]),
            commits: Vec::new(),
            cursor: 0,
        };
        assert!(with_bad_base.validate(&rig).is_err());

        // Legacy serialized history without a `base` field remains readable as-is.
        let legacy_json = serde_json::to_string(&serde_json::json!({
            "commits": [[color_layer(0, 0, [11, 22, 33])]],
            "cursor": 1
        }))
        .expect("serialize legacy history");
        let mut legacy: History =
            serde_json::from_str(&legacy_json).expect("deserialize legacy history");
        assert!(legacy.base.is_none());
        assert!(legacy.validate(&rig).is_ok());
        assert_eq!(
            legacy.layers(),
            [color_layer(0, 0, [11, 22, 33])].as_slice()
        );
        legacy.undo().unwrap();
        assert!(legacy.layers().is_empty());
    }

    #[test]
    fn rolling_window_caps_at_128_and_upsert_replaces_in_place() {
        let rig = test_rig();
        let mut history = History::new();
        for i in 0..135u8 {
            history
                .commit(&rig, vec![color_layer(0, 0, [i, 0, 0])])
                .unwrap();
        }
        assert_eq!(history.commits.len(), MAX_COMMITS);
        assert!(history.validate(&rig).is_ok());

        // Undoing all 128 commits in the window reaches the 7th commit (index 6), not empty.
        for step in 0..MAX_COMMITS {
            history.undo().unwrap();
            let expected = (133 - step) as u8;
            assert_eq!(
                history.layers(),
                [color_layer(0, 0, [expected, 0, 0])].as_slice()
            );
        }
        assert_eq!(history.layers(), [color_layer(0, 0, [6, 0, 0])].as_slice());
        assert!(!history.can_undo());
        assert!(history.undo().is_err());
        assert!(history.can_redo());

        // Round-trip through JSON, then verify redo and branching preserve the baseline.
        let wire = serde_json::to_string(&history).expect("serialize rolled history");
        let mut restored: History =
            serde_json::from_str(&wire).expect("deserialize rolled history");
        assert_eq!(restored, history);
        assert!(restored.validate(&rig).is_ok());
        assert_eq!(restored.layers(), [color_layer(0, 0, [6, 0, 0])].as_slice());

        restored.redo().unwrap();
        assert_eq!(restored.layers(), [color_layer(0, 0, [7, 0, 0])].as_slice());
        restored.redo().unwrap();
        assert_eq!(restored.layers(), [color_layer(0, 0, [8, 0, 0])].as_slice());

        // Return to cursor 0 and branch; undoing the branch must still land on the 7th commit.
        restored.undo().unwrap();
        restored.undo().unwrap();
        let branch = vec![color_layer(0, 0, [200, 0, 0])];
        restored.commit(&rig, branch.clone()).unwrap();
        assert!(!restored.can_redo());
        assert_eq!(restored.layers(), branch.as_slice());
        assert!(restored.validate(&rig).is_ok());

        restored.undo().unwrap();
        assert_eq!(restored.layers(), [color_layer(0, 0, [6, 0, 0])].as_slice());
        assert!(!restored.can_undo());
        assert!(restored.can_redo());
        restored.redo().unwrap();
        assert_eq!(restored.layers(), branch.as_slice());

        let base = vec![color_layer(0, 0, [1, 1, 1]), color_layer(1, 0, [2, 2, 2])];
        let updated = upsert(
            &rig,
            &base,
            vec![color_layer(0, 0, [9, 9, 9]), color_layer(0, 1, [3, 3, 3])],
        )
        .unwrap();
        assert_eq!(updated.len(), 3);
        assert_eq!(updated[0].color.as_ref().unwrap().rgb, [9, 9, 9]);
        assert_eq!(updated[1].color.as_ref().unwrap().rgb, [2, 2, 2]);
        assert_eq!(updated[2].color.as_ref().unwrap().rgb, [3, 3, 3]);

        assert!(upsert(&rig, &base, Vec::new()).is_err());
        assert!(upsert(
            &rig,
            &base,
            vec![color_layer(0, 0, [4, 4, 4]), color_layer(0, 0, [5, 5, 5])]
        )
        .is_err());
    }

    fn pixel_key(x: u32, y: u32) -> ParticleKey {
        ParticleKey {
            asset: TEST_ASSET.to_string(),
            element: Element::Pixel { x, y },
        }
    }

    fn rig_with(size: [u32; 2], parts: &[&str], owners: Vec<u16>) -> Rig {
        let mut rig = test_rig();
        rig.spec.size = size;
        rig.spec.local = [0, 0, size[0], size[1]];
        rig.spec.parts = parts.iter().map(|p| (*p).to_string()).collect();
        rig.rgba = [80u8, 90, 100, 255].repeat((size[0] as usize) * (size[1] as usize));
        rig.owners = owners;
        rig
    }

    #[test]
    fn migration_renumbering_anchor_and_history_slots() {
        let old = rig_with([2, 2], &["", "body", "hair"], vec![1, 1, 2, 2]);
        let body_l = color_layer(0, 0, [0, 200, 0]);
        let hair_l = color_layer(0, 1, [200, 0, 0]);
        let shape_l = Layer {
            key: pixel_key(0, 1),
            radius: 16.0,
            color: None,
            shape: Some(Shape {
                offset: [2.0, 0.0],
                ..Shape::default()
            }),
            motion: None,
        };
        let sel_body = pixel_key(1, 0);
        let active = History {
            base: None,
            commits: vec![vec![body_l.clone(), shape_l]],
            cursor: 1,
        };
        let renumbered = rig_with([2, 2], &["", "hair", "body"], vec![2, 2, 1, 1]);
        assert!(active
            .validate_migration(&old, &renumbered, Some(&sel_body))
            .is_ok());
        for owners in [[2, 1, 2, 2], [1, 1, 1, 2]] {
            let moved = rig_with([2, 2], &["", "body", "hair"], owners.to_vec());
            assert!(active.validate(&moved).is_ok());
            assert!(active
                .validate_migration(&old, &moved, Some(&sel_body))
                .is_err());
        }
        let unowned = rig_with([2, 2], &["", "body", "hair"], vec![0, 1, 2, 2]);
        assert!(active.validate_migration(&old, &unowned, None).is_err());
        assert!(active.validate_migration(&unowned, &old, None).is_err());

        let moved_hair = rig_with([2, 2], &["", "body", "hair"], vec![1, 1, 1, 2]);
        let slot_cases = [
            (History::new(), Some(pixel_key(0, 0)), true),
            (History::new(), Some(pixel_key(0, 1)), false),
            (
                History {
                    base: None,
                    commits: vec![vec![hair_l.clone()]],
                    cursor: 1,
                },
                None,
                false,
            ),
            (
                History {
                    base: None,
                    commits: vec![vec![hair_l.clone()], vec![body_l.clone()]],
                    cursor: 2,
                },
                None,
                false,
            ),
            (
                History {
                    base: None,
                    commits: vec![vec![body_l.clone()], vec![hair_l.clone()]],
                    cursor: 1,
                },
                None,
                false,
            ),
            (
                History {
                    base: Some(vec![hair_l]),
                    commits: vec![vec![body_l]],
                    cursor: 1,
                },
                None,
                false,
            ),
        ];
        for (hist, sel, expect_ok) in slot_cases {
            assert!(hist.validate(&old).is_ok());
            assert!(hist.validate(&moved_hair).is_ok());
            if let Some(ref k) = sel {
                assert!(check_key(&moved_hair, k).is_ok());
            }
            assert_eq!(
                hist.validate_migration(&old, &moved_hair, sel.as_ref())
                    .is_ok(),
                expect_ok
            );
        }
    }

    #[test]
    fn migration_brush_boundary_and_part_scopes() {
        let size = [26, 3];
        let parts = &["", "body", "trim", "cloak"];
        let idx = |x: u32, y: u32| (y as usize) * (size[0] as usize) + (x as usize);
        let mut old_owners = vec![1u16; (size[0] as usize) * (size[1] as usize)];
        old_owners[idx(0, 1)] = 2; // exact radius 12 left of (12, 1): dist^2 = 144
        old_owners[idx(16, 2)] = 2; // inside radius 12 of (12, 1): dist^2 = 17 < 144
        old_owners[idx(25, 1)] = 2; // outside radius 12 of (12, 1): dist^2 = 169 > 144
        let old = rig_with(size, parts, old_owners.clone());
        type OwnerEdit = ((u32, u32), u16);
        let cases: &[(Scope, &[OwnerEdit], bool)] = &[
            (Scope::Brush, &[((16, 2), 1)], false),
            (Scope::Brush, &[((23, 1), 2)], false),
            (
                Scope::Brush,
                &[((0, 1), 1), ((24, 1), 3), ((25, 1), 3)],
                true,
            ),
            (Scope::Part, &[((24, 1), 3)], false),
            (Scope::Part, &[((25, 1), 1)], false),
            (Scope::Part, &[((25, 1), 3)], true),
        ];
        for &(scope, edits, expect_ok) in cases {
            let mut layer = color_layer(12, 1, [220, 40, 60]);
            layer.radius = 12.0;
            layer.color.as_mut().unwrap().scope = scope;
            let hist = History {
                base: None,
                commits: vec![vec![layer]],
                cursor: 1,
            };
            let mut owners = old_owners.clone();
            for &((x, y), owner) in edits {
                owners[idx(x, y)] = owner;
            }
            let new_rig = rig_with(size, parts, owners);
            assert!(hist.validate(&old).is_ok());
            assert!(hist.validate(&new_rig).is_ok());
            assert_eq!(
                hist.validate_migration(&old, &new_rig, None).is_ok(),
                expect_ok
            );
        }
    }

    #[test]
    fn migration_rejects_driver_and_identity_layout_changes() {
        let mut old = test_rig();
        old.spec.channels = BTreeMap::from([
            ("extra".to_string(), [0.0, 1.0]),
            ("pose_x".to_string(), [-1.0, 1.0]),
            ("spring_a".to_string(), [-1.0, 1.0]),
            ("spring_b".to_string(), [-1.0, 1.0]),
        ]);
        old.spec.springs = [("spring_a", "$wind", 0u8), ("spring_b", "pose_x", 1u8)]
            .into_iter()
            .map(|(ch, src, order)| Spring {
                channel: ch.to_string(),
                omega: 8.0,
                zeta: 0.4,
                terms: vec![Term {
                    source: src.to_string(),
                    order,
                    absolute: false,
                    gain: 0.5,
                }],
            })
            .collect();
        let clone_rig = |src: &Rig| Rig {
            spec: src.spec.clone(),
            rgba: src.rgba.clone(),
            owners: src.owners.clone(),
            payload: src.payload.clone(),
        };
        let history = History::new();
        assert!(history
            .validate_migration(&old, &clone_rig(&old), None)
            .is_ok());
        let mutations: &[fn(&mut Rig)] = &[
            |r| {
                r.spec.channels.insert("added".to_string(), [-1.0, 1.0]);
            },
            |r| {
                r.spec.channels.remove("extra");
            },
            |r| {
                r.spec.channels.insert("extra".to_string(), [0.0, 0.5]);
            },
            |r| r.spec.springs.reverse(),
            |r| {
                r.spec.springs.pop();
            },
            |r| {
                r.spec.springs[0].terms.push(Term {
                    source: "extra".to_string(),
                    order: 0,
                    absolute: false,
                    gain: 0.2,
                });
            },
            |r| r.spec.asset = "f".repeat(64),
            |r| {
                r.spec.size = [3, 2];
                r.spec.local = [0, 0, 3, 2];
                r.rgba = [80u8, 90, 100, 255].repeat(6);
                r.owners = vec![1; 6];
            },
        ];
        for &mutate in mutations {
            let mut candidate = clone_rig(&old);
            mutate(&mut candidate);
            assert!(history.validate_migration(&old, &candidate, None).is_err());
        }
    }
}
