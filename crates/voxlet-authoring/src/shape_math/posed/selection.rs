use super::{nearest::Point, Selection, Witness};
use crate::{
    playback::Marker,
    scene::{Frame, Subject},
};
use std::collections::BTreeMap;
use voxlet_compiler::{
    entity::Product,
    pipelines::surface::{probes::Detail, PartMap},
};

pub(super) struct Bound<'a> {
    subject: Subject,
    map: &'a PartMap,
    filter: Option<Vec<bool>>,
    pub expected: usize,
    pub work: usize,
}

impl Selection {
    pub(super) fn overlaps(&self, other: &Self) -> bool {
        if self.part != other.part {
            return false;
        }
        match (&self.patch, &other.patch) {
            (Some(a), Some(b)) if a != b => false,
            _ => match (&self.point_ids, &other.point_ids) {
                (Some(a), Some(b)) => !a.is_disjoint(b),
                _ => true,
            },
        }
    }

    pub(super) fn bind<'a>(
        &self,
        actor: &str,
        parts: &'a BTreeMap<String, PartMap>,
        product: &Product,
        detail: Detail,
    ) -> Result<Bound<'a>, String> {
        let map = parts
            .get(&self.part)
            .ok_or_else(|| format!("unknown posed part {}", self.part))?;
        let work = if let Some(id) = &map.surfel_id {
            let asset = product
                .bundle
                .surfels
                .iter()
                .find(|s| &s.id == id)
                .ok_or("missing posed surface")?;
            detail
                .level(&asset.lod_levels)
                .ok_or("missing posed detail tier")?
                .count as usize
        } else {
            0
        };
        let addresses = map
            .points
            .get(..work)
            .ok_or("incomplete posed source map")?;
        let patch = self
            .patch
            .as_ref()
            .map(|name| {
                map.patches
                    .iter()
                    .position(|p| p == name)
                    .ok_or_else(|| format!("unknown posed patch {name}"))
            })
            .transpose()?;
        let (expected, filter) = if let Some(ids) = &self.point_ids {
            let name = self.patch.as_ref().ok_or("point_ids requires a patch")?;
            let names = map
                .point_ids
                .get(name)
                .ok_or("point_ids requires a named point patch")?;
            if ids.is_empty() || names.iter().filter(|n| ids.contains(*n)).count() != ids.len() {
                return Err(format!("empty or unknown posed point_ids for {name}"));
            }
            // Keep the requested count, not just the surviving prefix. Erasure
            // or a missing coarse-tier sample must be visible in the report.
            let mask = addresses
                .iter()
                .map(|a| {
                    Some(a.patch as usize) == patch
                        && map.point_id(a).is_some_and(|id| ids.contains(id))
                })
                .collect();
            (ids.len(), Some(mask))
        } else {
            let count = addresses
                .iter()
                .filter(|a| patch.is_none_or(|p| p == a.patch as usize))
                .count();
            (count, None)
        };
        let subject = Subject {
            actor: actor.to_owned(),
            part: Some(self.part.clone()),
            patch: self.patch.clone(),
        };
        Ok(Bound {
            subject,
            map,
            filter,
            expected,
            work,
        })
    }
}

impl Bound<'_> {
    pub fn centers(&self, frame: &Frame<'_>) -> (Vec<Point>, Option<String>) {
        let mut points = Vec::with_capacity(self.expected.min(self.work));
        let result = frame.visit_centers(&self.subject, |index, center| {
            if self.filter.as_ref().is_none_or(|mask| mask[index as usize]) {
                points.push(Point { index, center });
            }
        });
        let error = result.err().or_else(|| {
            (points.is_empty() || points.len() != self.expected).then(|| {
                format!(
                    "expected {} centers, observed {}",
                    self.expected,
                    points.len()
                )
            })
        });
        (points, error)
    }

    pub fn witness(&self, point: Point) -> Result<Witness, String> {
        let address = &self.map.points[point.index as usize];
        let patch = &self.map.patches[address.patch as usize];
        let id = self.map.point_id(address);
        if self.map.point_ids.contains_key(patch) && id.is_none() {
            return Err("missing posed point identity".into());
        }
        let marker = Marker::from_hit(
            self.subject.part.as_deref().ok_or("missing posed part")?,
            patch,
            id,
            address.section,
            address.uv,
        );
        Ok(Witness {
            marker,
            position: point.center.to_array(),
        })
    }
}
