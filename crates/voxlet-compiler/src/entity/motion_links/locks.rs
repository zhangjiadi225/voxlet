use super::Plan;
use crate::entity::{Change, Document, Edit, Lock};
use std::collections::BTreeSet;

impl Document {
    /// Source keys can indirectly rewrite a follower's translation or a
    /// driver's parameter. Apply the same motion locks as direct edits.
    pub(in crate::entity) fn check_link_locks(
        &self,
        key: &str,
        edits: &[Edit],
    ) -> Result<(), String> {
        if !self
            .parts
            .values()
            .any(|p| p.locked.contains(&Lock::Motion))
        {
            return Ok(());
        }
        for (id, action) in &self.actions {
            for (rep, links) in &action.motion_links {
                let changes: BTreeSet<_> = edits
                    .iter()
                    .filter_map(|edit| {
                        let applies = match &edit.change {
                            Change::SetJoint(_) => key == rep,
                            Change::Angle { action, .. } => action == id,
                            Change::Animate {
                                angles_deg: None,
                                track: None,
                                ..
                            } => false,
                            Change::Animate { action, local, .. }
                            | Change::InsertKey { action, local, .. }
                            | Change::UpdateKey { action, local, .. }
                            | Change::RemoveKey { action, local, .. } => {
                                action == id && (!local || key == rep)
                            }
                            _ => false,
                        };
                        applies.then_some(edit.part.as_str())
                    })
                    .collect();
                if changes.is_empty() {
                    continue;
                }
                let plan = Plan::build(self, action, rep, links)?;
                // A common parent moves both endpoints rigidly together.
                // Only a relative change can affect the generated tracks.
                let mut motion = vec![None; plan.joints.len()];
                for i in plan.order {
                    let joint = &plan.joints[i];
                    let parent = joint.parent.and_then(|p| motion[p]);
                    let constraint_changed =
                        joint.follow.is_some_and(|(p, _)| motion[p.bone] != parent);
                    if constraint_changed && self.parts[joint.name].locked.contains(&Lock::Motion) {
                        return Err(format!("{}: linked motion is locked", joint.name));
                    }
                    motion[i] = if constraint_changed || changes.contains(joint.name) {
                        Some(i)
                    } else {
                        parent
                    };
                }
                for probe in plan.probes {
                    if motion[probe.source.bone] != motion[probe.target] {
                        self.check_param_motion(probe.param, Some(rep))?;
                    }
                }
            }
        }
        Ok(())
    }
}
