use super::LiveWorld;
use crate::scene::{measure::MeasureSource, SiteQuery};
use serde_json::Value;
use voxlet_compiler::entity::SourceMap;
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::VoxletSimulation;

// Frame indices refer to the resident bundle. Part addresses and fittings
// belong to the verified full cast, even when the window omits other actors.
struct Resident<'a> {
    live: &'a LiveWorld,
    world: &'a VoxletWorldBundle,
}

impl MeasureSource for Resident<'_> {
    fn world(&self) -> &VoxletWorldBundle {
        self.world
    }
    fn map(&self, actor: &str) -> Result<&SourceMap, String> {
        self.live
            .mounted()
            .archive
            .manifest
            .stage
            .source_map(self.live.maps()?, actor)
    }
    fn check_attachment(&self, actor: &str, part: &str) -> Result<(), String> {
        self.live
            .mounted()
            .archive
            .manifest
            .stage
            .check_attachment(actor, part)
    }
}

impl LiveWorld {
    /// Use the unmodified simulation for this mount. A peek does not step
    /// time, consume queued effects or change the control cursor.
    pub fn observe_sites(
        &self,
        sim: &VoxletSimulation,
        query: &SiteQuery,
    ) -> Result<Value, String> {
        let source = Resident {
            live: self,
            world: &sim.bundle,
        };
        let cast = self.mounted().archive.cast();
        let sites = cast
            .sites
            .iter()
            .filter(|(_, site)| self.0.initial.contains_key(&site.actor));
        query.sample(&source, &sim.peek_world(), sites)
    }
}
