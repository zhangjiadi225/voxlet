use super::{edits_transition_id, validate_traces, History, Origin, Snapshot, Target};
use crate::guard::Mutation;
use crate::identity::Bindings;
use crate::shape_math::form::FormTrace;
use std::borrow::Borrow;
use std::collections::BTreeSet;
use voxlet_compiler::{
    entity::{Compilation, Document},
    pipelines::surface::Midpoint,
};

struct Slot<'a> {
    name: &'a str,
    target: Target<'a>,
    history: History<'a>,
}

/// Observes one accepted edit replay and advances confirmed named binding tables
/// without re-replaying the edit batch.
pub(crate) struct BindingMigration<'a> {
    previous: Option<&'a Bindings>,
    changes: &'a [Mutation],
    traces: &'a [FormTrace],
    slots: Vec<Slot<'a>>,
}

impl<'a> BindingMigration<'a> {
    pub(crate) fn new(
        bindings: Option<&'a Bindings>,
        changes: &'a [Mutation],
        traces: &'a [FormTrace],
    ) -> Result<Self, String> {
        let Some(previous) = bindings else {
            return Ok(Self {
                previous: None,
                changes,
                traces,
                slots: Vec::new(),
            });
        };
        let mut slots = Vec::with_capacity(previous.tables.len());
        for (name, table) in &previous.tables {
            let target = Target::bindings(table)?;
            let history = History::new(&target, changes);
            slots.push(Slot {
                name: name.as_str(),
                target,
                history,
            });
        }
        Ok(Self {
            previous: Some(previous),
            changes,
            traces,
            slots,
        })
    }

    pub(crate) fn observe(&mut self, i: usize, mid: Midpoint<'_>) -> Result<(), String> {
        for slot in &mut self.slots {
            slot.history.observe(i, mid)?;
        }
        Ok(())
    }

    /// Finalize binding migration against the checked base and revalidated candidate.
    /// Ambiguous or lost slots become pending; malformed provenance or revision mismatches abort.
    pub(crate) fn finish<B: Borrow<Compilation>>(
        self,
        source: &Document,
        base: impl FnOnce() -> Result<B, String>,
        candidate: &Document,
        build: &Compilation,
    ) -> Result<Option<Bindings>, String> {
        let Some(previous) = self.previous else {
            return Ok(None);
        };
        let base_revision = source.revision()?;
        previous.check(&source.entity_id, &base_revision)?;
        validate_traces(self.changes.len(), self.traces)?;
        if self.changes.is_empty() {
            return Err("missing changes".into());
        }
        if candidate.entity_id != source.entity_id {
            return Err("migration candidate belongs to a different entity".into());
        }
        if candidate.revision()? != build.revision() {
            return Err("compiled build does not match document revision".into());
        }
        let base = base()?;
        let base = base.borrow();
        if base_revision != base.revision() {
            return Err("source revision does not match base compilation".into());
        }

        let transition_id =
            edits_transition_id(&base_revision, build.revision(), self.changes, self.traces)?;
        let mut next = Bindings::new(candidate, build);
        next.previous_id = Some(previous.id()?);
        next.pending = previous.pending.clone();

        for slot in self.slots {
            let report = slot.target.compare_with_transition(
                Snapshot::new(source, base, &slot.target)?,
                Snapshot::new(candidate, build, &slot.target)?,
                slot.history,
                Origin::Edits(self.changes),
                self.traces,
                Some(&transition_id),
            )?;
            if let Some(table) = report.next_table {
                next.tables.insert(slot.name.to_owned(), table);
            } else {
                let mut reasons: Vec<String> = report
                    .issues
                    .iter()
                    .map(|issue| issue.reason)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                if reasons.is_empty() {
                    reasons.push("migration_unavailable".into());
                }
                next.pending.insert(slot.name.to_owned(), reasons);
            }
        }

        next.transition_id = Some(transition_id);
        next.validate(candidate, build)?;
        Ok(Some(next))
    }
}
