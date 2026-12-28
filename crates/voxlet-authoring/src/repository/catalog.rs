//! Directory-local search. Summaries prefilter; only a verified artifact can
//! contribute playable clips. A missing source never becomes a guessed recipe.
use super::{files, Index};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use voxlet_compiler::entity::{Document, EntityBuildReport, Part, Selector};

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    pub entity_id: Option<String>,
    pub revision: Option<String>,
    pub license: Option<String>,
    pub tags: Vec<String>,
    pub part: Option<Selector>,
    pub representations: Vec<String>,
    pub actions: Vec<String>,
    pub editable: bool,
    pub reviewed: bool,
    pub transactional: bool,
    pub approved: bool,
}

#[derive(Debug, Serialize)]
pub struct Hit {
    pub directory: PathBuf,
    pub entity_id: String,
    pub revision: String,
    pub name: String,
    pub license: String,
    pub tags: Vec<String>,
    pub parts: BTreeMap<String, Part>,
    pub declared_actions: Vec<String>,
    pub playable: BTreeMap<String, Vec<String>>,
    pub editable: bool,
    pub transactional: bool,
    pub can_adopt: bool,
    pub sockets: voxlet_compiler::entity::Sockets,
    pub approved_actions: BTreeMap<String, Vec<String>>,
    pub passed_checks: Vec<String>,
    pub reviewed: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Results {
    pub matches: Vec<Hit>,
    pub issues: Vec<String>,
}

impl Search {
    /// Scan a library or a single directory without following links. Stop at entity
    /// boundaries so internal records and rejected drafts cannot turn into hits.
    pub fn scan(&self, root: &Path) -> Result<Results, String> {
        if !root.is_dir() {
            return Err("missing asset library directory".into());
        }
        let mut out = Results::default();
        let mut queue = vec![root.to_owned()];
        while let Some(dir) = queue.pop() {
            let result = if dir.join("entity-build.json").exists() {
                self.built(&dir)
            } else if dir.join("entity.json").exists() {
                self.unbuilt(&dir)
            } else {
                let entries = match fs::read_dir(&dir) {
                    Ok(entries) => entries,
                    Err(e) => {
                        out.issues.push(format!("{}: {e}", dir.display()));
                        continue;
                    }
                };
                for entry in entries {
                    match entry {
                        // World-owned branches are reached through the selected cast.
                        // Never list private candidates as standalone library assets.
                        Ok(e) if e.file_name() == files::WORLD_ASSETS => continue,
                        Ok(e) if e.file_type().is_ok_and(|f| f.is_dir()) => queue.push(e.path()),
                        Err(e) => out.issues.push(e.to_string()),
                        _ => {}
                    }
                }
                continue;
            };
            match result {
                Ok(Some(mut hit)) => {
                    hit.directory = dir.strip_prefix(root).unwrap_or(&dir).to_owned();
                    out.matches.push(hit);
                }
                Ok(None) => {}
                Err(e) => out.issues.push(format!("{}: {e}", dir.display())),
            }
        }
        out.matches.sort_by(|a, b| a.directory.cmp(&b.directory));
        out.issues.sort();
        Ok(out)
    }

    fn applies(
        &self,
        id: &str,
        revision: &str,
        license: &str,
        tags: &[String],
        parts: &BTreeMap<String, Part>,
    ) -> Result<bool, String> {
        if self.entity_id.as_deref().is_some_and(|v| v != id)
            || self.revision.as_deref().is_some_and(|v| v != revision)
            || self.license.as_deref().is_some_and(|v| v != license)
            || self.tags.iter().any(|t| !tags.contains(t))
        {
            return Ok(false);
        }
        if let Some(selector) = &self.part {
            if selector.matching(parts)?.is_empty() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn unbuilt(&self, path: &Path) -> Result<Option<Hit>, String> {
        let doc: Document = files::read(&files::path(path, "entity.json")?)?;
        doc.validate()?;
        let revision = doc.revision()?;
        if self.reviewed
            || self.transactional
            || self.approved
            || !self.actions.is_empty()
            || self
                .representations
                .iter()
                .any(|k| !doc.representations.contains_key(k))
            || !self.applies(
                &doc.entity_id,
                &revision,
                &doc.license,
                &doc.tags,
                &doc.parts,
            )?
        {
            return Ok(None);
        }
        Ok(Some(Hit {
            directory: path.to_owned(),
            entity_id: doc.entity_id,
            revision,
            name: doc.display_name,
            license: doc.license,
            tags: doc.tags,
            parts: doc.parts,
            declared_actions: doc.actions.into_keys().collect(),
            playable: BTreeMap::new(),
            editable: true,
            transactional: false,
            can_adopt: true,
            sockets: doc.sockets,
            approved_actions: BTreeMap::new(),
            passed_checks: vec![],
            reviewed: false,
            warnings: vec!["source only".into()],
        }))
    }

    fn built(&self, path: &Path) -> Result<Option<Hit>, String> {
        let file = files::index_path(path)?;
        let raw: serde_json::Value = files::read(&file)?;
        let build: EntityBuildReport =
            serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
        let Some(info) = build
            .representations
            .values()
            .next()
            .and_then(|r| r.asset.as_ref())
        else {
            return Ok(None);
        };
        if !self.applies(
            &build.entity_id,
            &info.revision,
            &build.license,
            &info.tags,
            &info.parts,
        )? {
            return Ok(None);
        }
        let mut hit = Hit {
            directory: path.to_owned(),
            entity_id: build.entity_id,
            revision: info.revision.clone(),
            name: build.display_name,
            license: build.license,
            tags: info.tags.clone(),
            parts: info.parts.clone(),
            declared_actions: vec![],
            playable: BTreeMap::new(),
            editable: false,
            transactional: false,
            can_adopt: false,
            sockets: info.sockets.clone(),
            approved_actions: BTreeMap::new(),
            passed_checks: vec![],
            reviewed: false,
            warnings: vec![],
        };
        for (key, rep) in &build.representations {
            if rep.verify(path).is_ok()
                && rep
                    .asset
                    .as_ref()
                    .is_some_and(|a| a.revision == info.revision)
            {
                hit.playable.insert(key.clone(), rep.clip_ids.clone());
            } else {
                hit.warnings
                    .push(format!("{key}: invalid or stale artifacts"));
            }
        }
        match Document::read_source(path, &info.revision) {
            Ok(doc)
                if doc.entity_id == hit.entity_id && doc.schema_version == build.schema_version =>
            {
                hit.editable = true;
                hit.declared_actions = doc.actions.into_keys().collect();
            }
            _ => hit.warnings.push("missing or stale editable source".into()),
        }
        let versioned = raw.get("repository").is_some();
        if versioned && hit.warnings.is_empty() {
            let index: Index = serde_json::from_value(raw).map_err(|e| e.to_string())?;
            let current = index.current(path)?;
            current.verify(path)?;
            hit.transactional = true;
            hit.approved_actions = current.approved_actions();
            hit.reviewed = current.review.is_some() && current.report.passed();
            hit.passed_checks = current
                .report
                .checks
                .into_iter()
                .filter(|(_, c)| c.status == crate::guard::Status::Pass)
                .map(|(k, _)| k)
                .collect();
        }
        hit.can_adopt = hit.editable && !versioned;
        if (self.editable && !hit.editable)
            || (self.reviewed && !hit.reviewed)
            || (self.transactional && !hit.transactional)
        {
            return Ok(None);
        }
        let targets: Vec<_> = if self.representations.is_empty() {
            build.representations.keys().collect()
        } else {
            self.representations.iter().collect()
        };
        if targets.into_iter().any(|key| {
            if self.approved
                && hit.approved_actions.get(key).is_none_or(|ids| {
                    ids.is_empty() || self.actions.iter().any(|id| !ids.contains(id))
                })
            {
                return true;
            }
            hit.playable
                .get(key)
                .is_none_or(|clips| self.actions.iter().any(|id| !clips.contains(id)))
        }) {
            return Ok(None);
        }
        Ok(Some(hit))
    }
}
