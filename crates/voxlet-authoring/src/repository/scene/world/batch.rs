//! A mixed edit forks only its changed aliases under the scene.
//! The accepted cast makes their revisions visible together.
//! No sequence of mutable library indexes has to be repaired after a crash.
mod named;

use super::{files, storage, BTreeMap, Path, PathBuf, WorldIdentity};
use crate::{
    guard::{Mutation, Policy},
    identity::migration::BindingMigration,
    repository::{Command, Index, Ledger, Request, Snapshot, State},
    scene::{Cast, Stage},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Default)]
pub(super) struct Locks(BTreeMap<PathBuf, files::Writer>);

impl Locks {
    // Different aliases can share one project. The locks are non-blocking.
    fn hold(&mut self, root: &Path) -> Result<(), String> {
        let key = root.canonicalize().map_err(|e| e.to_string())?;
        if let std::collections::btree_map::Entry::Vacant(v) = self.0.entry(key) {
            v.insert(files::lock(root)?);
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Batch(BTreeMap<String, Member>);

#[derive(Serialize, Deserialize)]
struct Member {
    directory: String,
    revision: String,
    base: String,
    changes: String,
    review_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<ReviewStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<WorldIdentity>,
}

#[derive(Serialize, Deserialize)]
struct ReviewStep {
    operation_id: String,
    base_revision: String,
}

struct Source {
    root: PathBuf,
    snapshot: Snapshot,
    bindings: Option<crate::identity::Bindings>,
    policy: Policy,
    base: String,
    require_approved: bool,
}

pub(super) fn plan_identity(
    library: &Path,
    stage: &Stage,
    spec: &WorldIdentity,
    locks: &mut Locks,
) -> Result<(Vec<Mutation>, Value), String> {
    let source_alias = spec.source_alias(&stage.cast)?;
    let source = Source::open(library, stage, source_alias, Some(spec), locks)?;
    let doc = source.snapshot.source(&source.root)?;
    let base = source.snapshot.reopen_for_edit(&source.root, &doc)?;
    let (changes, summary, _) =
        named::plan_for_source(&doc, &base, source.bindings.as_ref(), spec)?;
    Ok((changes, summary))
}

impl Source {
    fn open(
        library: &Path,
        stage: &Stage,
        alias: &str,
        identity: Option<&WorldIdentity>,
        locks: &mut Locks,
    ) -> Result<Self, String> {
        let source_alias = match identity {
            Some(spec) => spec.source_alias(&stage.cast)?,
            None => alias,
        };
        let reference = stage
            .cast
            .assets
            .get(source_alias)
            .ok_or("unknown asset edit alias")?;
        let pinned = stage.sources.get(source_alias).ok_or("missing asset pin")?;
        let root = files::path(library, &reference.directory)?;
        locks.hold(&root)?;
        let index = Index::open(&root)?;
        let snapshot = index.current(&root)?;
        if reference.revision.as_ref() != Some(&pinned.revision)
            || snapshot.report.revision != pinned.revision
            || snapshot.report.artifacts.get(&reference.rep) != Some(&pinned.artifact)
            || snapshot.calibration_revision != pinned.calibration_revision
        {
            return Err(format!("{source_alias}: stale asset pin or calibration"));
        }
        let snapshot_id = index
            .repository
            .history
            .last()
            .ok_or("missing active revision")?;
        let bindings = crate::repository::identity::load(&root, snapshot_id, &snapshot)?;
        if let Some(spec) = identity {
            named::check_source_rep(
                bindings.as_ref(),
                index.repository.history.len(),
                source_alias,
                &reference.rep,
                spec,
            )?;
        }
        let policy = index.policy_for(&snapshot)?;
        let base = crate::digest(&index.repository.history)?;
        Ok(Self {
            root,
            snapshot,
            bindings,
            policy,
            base,
            require_approved: reference.require_approved,
        })
    }

    fn fork(
        &self,
        dest: &Path,
        changes: &[Mutation],
        review: Option<&ReviewStep>,
        identity: Option<&WorldIdentity>,
    ) -> Result<String, String> {
        let doc = self.snapshot.source(&self.root)?;
        let base = self.snapshot.reopen_for_edit(&self.root, &doc)?;
        let before = self.policy.inspect_compilation(&doc, &base)?;
        let traces = match identity {
            Some(spec) => named::plan_checked(&doc, &base, self.bindings.as_ref(), spec, changes)?,
            None => Vec::new(),
        };
        // A policy requiring human evidence needs a real --draft target for
        // render/accept. Other forks materialize only the changed generation.
        let (build, report, migrated) = if review.is_some() {
            (base.materialize(&doc, dest)?, before, None)
        } else {
            let mut migration = BindingMigration::new(self.bindings.as_ref(), changes, &traces)?;
            let (trial, build) =
                self.policy
                    .trial_observing(&doc, changes, &base, before, |i, mid| {
                        migration.observe(i, mid)
                    })?;
            if !trial.eligible {
                return Err("asset draft did not meet its frozen goals".into());
            }
            let candidate = if identity.is_some() {
                trial.candidate.check_source_blocks(&trial.after.revision)?
            } else {
                trial.candidate
            };
            let migrated = migration.finish(&doc, || Ok(&base), &candidate, &build)?;
            (build.materialize(&candidate, dest)?, trial.after, migrated)
        };
        // Carry unchanged base bindings for review forks so Accept migrates them.
        let bindings = if review.is_some() {
            self.bindings.as_ref()
        } else {
            migrated.as_ref()
        };
        let snapshot = Snapshot {
            build,
            report,
            review: None,
            approved: false,
            goals: None,
            calibration_revision: self.snapshot.calibration_revision.clone(),
        };
        snapshot.verify(dest)?;
        let mut calibration_history = Vec::new();
        if let Some(id) = &snapshot.calibration_revision {
            let project: crate::calibration::CalibrationProject =
                files::read_calibration(&self.root, id)?;
            if files::store_calibration(dest, &project)? != *id {
                return Err("calibration changed during fork".into());
            }
            calibration_history.push(id.clone());
        }
        let index = Index {
            repository: Ledger {
                policy: self.policy.clone(),
                history: vec![crate::repository::identity::store(
                    dest, &snapshot, bindings,
                )?],
                operations: BTreeMap::new(),
                calibration_history,
            },
            build: snapshot.build,
        };
        index.publish(dest)?;
        if let Some(step) = review {
            let request = match identity {
                Some(spec) => Request::IdentityTrial {
                    base_generation: 1,
                    identity_id: spec.identity_id.clone(),
                    target: spec.target.clone(),
                    edit: spec.edit.clone(),
                    add_goals: None,
                },
                None => Request::Trial {
                    changes: changes.to_vec(),
                    add_goals: None,
                },
            };
            let entry = Index::apply(
                dest,
                &Command {
                    operation_id: step.operation_id.clone(),
                    base_revision: step.base_revision.clone(),
                    request,
                },
            )?;
            if !entry.eligible {
                return Err("asset draft did not meet its frozen goals".into());
            }
            return Ok(entry.candidate_revision);
        }
        Ok(snapshot.report.revision)
    }
}

impl Batch {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare(
        library: &Path,
        scene: &str,
        stage: &Stage,
        edits: &BTreeMap<String, Vec<Mutation>>,
        key: &str,
        request: &str,
        locks: &mut Locks,
        identity: Option<&WorldIdentity>,
    ) -> Result<Self, String> {
        if identity.is_some() && edits.len() != 1 {
            return Err("identity trial must edit exactly one asset alias".into());
        }
        let prefix = format!("{scene}/{}/{key}", files::WORLD_ASSETS);
        let dest = files::path(library, &prefix)?;
        if dest.try_exists().map_err(|e| e.to_string())? {
            let (saved, mut batch): (String, Self) =
                files::read(&files::path(&dest, "request.json")?)?;
            if saved != request || edits.keys().ne(batch.0.keys()) {
                return Err("operation_id reused with different input".into());
            }
            for (i, (alias, item)) in batch.0.iter_mut().enumerate() {
                if item.identity.as_ref() != identity {
                    return Err("stored batch identity differs from request".into());
                }
                let source = Source::open(library, stage, alias, item.identity.as_ref(), locks)?;
                if item.directory != format!("{prefix}/{i}") || item.base != source.base {
                    return Err(format!("{alias}: stale batch or asset pin"));
                }
                let path = files::path(library, &item.directory)?;
                locks.hold(&path)?;
                let changes: Vec<Mutation> = files::record(&path, &item.changes)?;
                if crate::digest(&changes)? != crate::digest(&edits[alias])? {
                    return Err("stored batch operations differ from request".into());
                }
                if let Some(step) = &item.review {
                    let index = Index::open(&path)?;
                    let entry = index
                        .repository
                        .operations
                        .get(&step.operation_id)
                        .ok_or("missing asset draft")?;
                    if entry.candidate_revision != item.revision
                        || entry.base_revision != step.base_revision
                    {
                        return Err("asset trial changed".into());
                    }
                    match entry.state {
                        State::Draft => continue,
                        State::Accepted => item.review_required = false,
                        _ => return Err("asset trial closed without approval".into()),
                    }
                }
                item.check(library, &source)?;
            }
            return Ok(batch);
        }
        let scratch = storage::ScratchDir::new(dest.parent().ok_or("missing scene directory")?)
            .map_err(|e| e.to_string())?;
        let mut batch = Self(BTreeMap::new());
        for (i, (alias, changes)) in edits.iter().enumerate() {
            let source = Source::open(library, stage, alias, identity, locks)?;
            let path = scratch.path().join(i.to_string());
            let review =
                (source.policy.needs_review() || source.require_approved).then(|| ReviewStep {
                    operation_id: key.into(),
                    base_revision: source.snapshot.report.revision.clone(),
                });
            let revision = source
                .fork(&path, changes, review.as_ref(), identity)
                .map_err(|e| format!("{alias}: {e}"))?;
            batch.0.insert(
                alias.clone(),
                Member {
                    directory: format!("{prefix}/{i}"),
                    revision,
                    base: source.base,
                    changes: files::store(&path, &changes)?,
                    review_required: review.is_some(),
                    review,
                    identity: identity.cloned(),
                },
            );
        }
        storage::write_json(&scratch.path().join("request.json"), &(request, &batch))
            .map_err(|e| e.to_string())?;
        scratch.publish(&dest).map_err(|e| e.to_string())?;
        for item in batch.0.values() {
            locks.hold(&files::path(library, &item.directory)?)?;
        }
        Ok(batch)
    }

    pub(super) fn ready(&self) -> bool {
        self.0.values().all(|entry| !entry.review_required)
    }

    pub(super) fn pin(&self, cast: &mut Cast) -> Result<(), String> {
        for (alias, item) in &self.0 {
            let reference = cast
                .assets
                .get_mut(alias)
                .ok_or("edited asset would be unused")?;
            reference.directory.clone_from(&item.directory);
            reference.revision = Some(item.revision.clone());
        }
        Ok(())
    }

    pub(super) fn verify(
        &self,
        library: &Path,
        base: &Stage,
        pending: &Stage,
        locks: &mut Locks,
    ) -> Result<(), String> {
        for (alias, item) in &self.0 {
            let source = Source::open(library, base, alias, item.identity.as_ref(), locks)?;
            let reference = pending
                .cast
                .assets
                .get(alias)
                .ok_or("missing transaction alias")?;
            if item.directory != reference.directory
                || reference.revision.as_ref() != Some(&item.revision)
                || item.base != source.base
                || reference.require_approved != source.require_approved
            {
                return Err(format!("{alias}: stale batch or asset pin"));
            }
            if let Some(spec) = &item.identity {
                if self.0.len() != 1 {
                    return Err("identity batch must edit exactly one asset alias".into());
                }
                let mut expected = base.cast.clone();
                let expected_alias = spec.apply_scope(&mut expected)?;
                if *alias != expected_alias {
                    return Err(format!(
                        "{alias}: expected identity edit alias {expected_alias}"
                    ));
                }
                self.pin(&mut expected)?;
                if crate::digest(&(&expected.assets, &expected.actors))?
                    != crate::digest(&(&pending.cast.assets, &pending.cast.actors))?
                {
                    return Err(format!(
                        "{alias}: pending cast differs from scoped identity edit"
                    ));
                }
            }
            locks.hold(&files::path(library, &item.directory)?)?;
            let draft = item.check(library, &source)?;
            if source.policy.needs_review() && draft.review.is_none() {
                return Err(format!("{alias}: missing required image review"));
            }
        }
        Ok(())
    }
}

impl Member {
    fn check(&self, library: &Path, source: &Source) -> Result<Snapshot, String> {
        let path = files::path(library, &self.directory)?;
        let index = Index::open(&path)?;
        let mut snapshot = index.current(&path)?;
        source.snapshot.verify(&source.root)?;
        let original = source.snapshot.source(&source.root)?;
        let changes: Vec<Mutation> = files::record(&path, &self.changes)?;
        let (base, traces) = if let Some(spec) = &self.identity {
            let base = source.snapshot.reopen_for_edit(&source.root, &original)?;
            let traces =
                named::plan_checked(&original, &base, source.bindings.as_ref(), spec, &changes)?;
            (Some(base), traces)
        } else {
            (None, Vec::new())
        };
        let mut migration = BindingMigration::new(source.bindings.as_ref(), &changes, &traces)?;
        let (report, compiled) =
            source
                .policy
                .revalidate(&original, &source.snapshot.report, &changes, |i, mid| {
                    migration.observe(i, mid)
                })?;
        snapshot.verify(&path)?;
        let candidate = snapshot.source(&path)?;
        if snapshot.report.revision != self.revision
            || snapshot.calibration_revision != source.snapshot.calibration_revision
            || report.revision != self.revision
            || report.artifacts != snapshot.report.artifacts
            || report.policy_id != snapshot.report.policy_id
        {
            return Err("transaction asset failed revalidation".into());
        }
        if let Some(calibration) = &snapshot.calibration_revision {
            index.calibration(&path, calibration)?;
        }
        let snapshot_id = index
            .repository
            .history
            .last()
            .ok_or("missing active revision")?;
        let actual_id = crate::repository::identity::load(&path, snapshot_id, &snapshot)?
            .as_ref()
            .map(crate::identity::Bindings::id)
            .transpose()?;
        let expected_id = migration
            .finish(
                &original,
                || match base {
                    Some(base) => Ok(base),
                    None => source.snapshot.reopen_for_edit(&source.root, &original),
                },
                &candidate,
                &compiled,
            )?
            .as_ref()
            .map(crate::identity::Bindings::id)
            .transpose()?;
        if actual_id != expected_id {
            return Err("transaction asset identity bindings mismatch".into());
        }
        if snapshot.review.is_some() || snapshot.approved {
            let review = snapshot.review.take();
            snapshot.report = report;
            snapshot.approve(&path, &source.policy, review)?;
        }
        Ok(snapshot)
    }
}
