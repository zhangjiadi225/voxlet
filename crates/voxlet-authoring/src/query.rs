//! The same read protocol runs in the CLI, MCP server and device compilers.
mod action;
mod region;
mod source;
use crate::{
    guard::{Policy, Report},
    playback::{locate, Marker, MotionGoal, Replay, Schedule},
};
pub use action::{
    AxisAdaptation, Channel, ChannelMapping, MappingConflict, ParamPatternTrack, Pattern,
    TransferOptions, PATTERN_VERSION_V1, PATTERN_VERSION_V2,
};
pub use region::{CalibrationFrame, RegionQuery};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{borrow::Borrow, collections::BTreeMap};
use voxlet_compiler::{
    entity::{
        Document, DriverInputSpec, DriverTargetSpec, Product, Representation, Selector, SourceMap,
    },
    pipelines::surface::probes::{Detail, Target},
};
use voxlet_sim::packet::HostPacket;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Query {
    ShapeMath {
        task: Box<crate::shape_math::Task>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<String>,
    },
    Describe {
        #[serde(default)]
        selector: Selector,
    },
    Checks,
    Source {
        rep: String,
        part: String,
        #[serde(default)]
        frame: Option<usize>,
        #[serde(default)]
        patch: Option<String>,
        #[serde(default)]
        point_id: Option<String>,
    },
    /// Read multiple original node patches in one revision-checked snapshot.
    SurfaceSources {
        rep: String,
        revision: String,
        parts: Vec<String>,
    },
    Action {
        action: String,
        #[serde(default)]
        pattern: Option<Pattern>,
        #[serde(default)]
        upgrade: bool,
        #[serde(default)]
        transfer_options: Option<TransferOptions>,
    },
    Pixel {
        rep: String,
        action: String,
        beat: usize,
        canvas: [u16; 2],
    },
    PixelColors {
        rep: String,
        action: String,
        part: String,
    },
    ProbeRegion(RegionQuery),
    Identity(Box<crate::identity::Request>),
    IdentityMigration(Box<crate::identity::migration::Request>),
    Pick {
        rep: String,
        origin: [f32; 3],
        direction: [f32; 3],
        #[serde(default)]
        detail: Detail,
    },
    Section {
        rep: String,
        origin: [f32; 3],
        normal: [f32; 3],
        #[serde(default)]
        detail: Detail,
    },
    Neighborhood {
        rep: String,
        target: Target,
        seed: String,
        radius: f32,
    },
    Coverage {
        rep: String,
        target: Target,
        #[serde(default)]
        detail: Detail,
    },
    Fit {
        rep: String,
        ring: Target,
        shaft: Target,
        #[serde(default)]
        detail: Detail,
    },
    Motion {
        rep: String,
        goal: MotionGoal,
    },
    Trace {
        rep: String,
        action: String,
        marker: Marker,
        times_ms: Vec<u32>,
    },
}

// Source IDs are needed to reuse or replace a driver. Compiled rig indices do
// not identify its owner or tell whether the source was shared across reps.
fn describe_controls(doc: &Document, parts: &Value, evidence: &mut Value) {
    use DriverTargetSpec::*;
    let mut drivers = BTreeMap::new();
    let mut params = BTreeMap::new();
    for (id, driver) in &doc.drivers {
        let part = match &driver.target {
            BoneAngle { part, .. }
            | BoneTrs { part }
            | MorphWeight { part, .. }
            | PartVisibility { part }
            | PartMaterial { part } => part,
        };
        if parts.get(part).is_none() {
            continue;
        }
        drivers.insert(id, driver);
        if let DriverInputSpec::Param { param } = &driver.input {
            if let Some(spec) = doc.params.get(param) {
                params.insert(param, spec);
            }
        }
    }
    // Unfiltered callers also need unused declarations to avoid name collisions.
    evidence["params"] = if parts
        .as_object()
        .is_some_and(|p| p.len() == doc.parts.len())
    {
        json!(doc.params)
    } else {
        json!(params)
    };
    evidence["drivers"] = json!(drivers);
}

impl Query {
    pub fn run(&self, doc: &Document, policy: &Policy) -> Result<Value, String> {
        self.with_products(doc, policy, |key| {
            let encoded = doc.encode(key)?;
            let product = encoded.decode()?;
            Ok(Some((
                encoded.report.asset.ok_or("missing asset")?.artifact,
                product,
            )))
        })
    }

    /// The native caller supplies checked archived artifacts. In-memory calls
    /// encode and decode their own document before making any runtime claim.
    pub fn with_products(
        &self,
        doc: &Document,
        policy: &Policy,
        fetch: impl Fn(&str) -> Result<Option<(String, Product)>, String>,
    ) -> Result<Value, String> {
        doc.validate()?;
        self.evaluate(doc, policy, &doc.revision()?, None, fetch)
    }

    /// Session snapshots have already been checked by Compilation. A query
    /// can borrow the decoded products without cloning the whole point set.
    pub(crate) fn evaluate<P: Borrow<Product>>(
        &self,
        doc: &Document,
        policy: &Policy,
        revision: &str,
        checked: Option<&Report>,
        fetch: impl Fn(&str) -> Result<Option<(String, P)>, String>,
    ) -> Result<Value, String> {
        let load = |key: &str| {
            fetch(key)?
                .map(|(_, p)| p)
                .ok_or_else(|| format!("{key} has not been built"))
        };
        let model = |key: &str| match doc.representations.get(key) {
            Some(Representation::Surface(m)) => Ok(m),
            _ => Err("expected a particle representation"),
        };
        let actor = |p: &Product| {
            p.bundle
                .actors
                .first()
                .map(|a| a.id.clone())
                .ok_or("missing preview actor")
        };
        let evidence = match self {
            Self::ShapeMath {
                task,
                revision: expected,
            } => {
                if expected.as_deref().is_some_and(|id| id != revision) {
                    return Err("shape_math: stale entity revision".into());
                }
                use crate::shape_math::{self, Task};
                match task.as_ref() {
                    Task::Coordination { input } => {
                        shape_math::coordination::solve(input, doc, revision, load)?
                    }
                    Task::Posed { input } => {
                        model(&input.rep)?;
                        let product = load(&input.rep)?;
                        let evidence = shape_math::posed::solve(input, product.borrow())?;
                        serde_json::to_value(evidence).map_err(|e| e.to_string())?
                    }
                    Task::Transport { input } => {
                        model(&input.rep)?;
                        let product = load(&input.rep)?;
                        let evidence =
                            shape_math::transport::solve(input, doc, revision, product.borrow())?;
                        serde_json::to_value(evidence).map_err(|e| e.to_string())?
                    }
                    _ => task.on_source(doc, revision)?,
                }
            }
            Self::Source {
                rep,
                part,
                frame,
                patch,
                point_id,
            } => source::inspect(
                doc,
                rep,
                part,
                *frame,
                patch.as_deref(),
                point_id.as_deref(),
            )?,
            Self::SurfaceSources {
                rep,
                revision: expected,
                parts,
            } => {
                if expected != revision {
                    return Err("surface_sources: stale entity revision".into());
                }
                let surface = model(rep)?;
                if parts.is_empty() || parts.len() > surface.nodes.len() {
                    return Err("surface_sources requires distinct source nodes".into());
                }
                #[derive(Serialize)]
                struct NodeSource<'a> {
                    source: &'a voxlet_compiler::pipelines::surface::Node,
                    spec: &'a voxlet_compiler::entity::Part,
                }
                let mut nodes = BTreeMap::new();
                for part in parts {
                    let source = surface.nodes.get(part).ok_or("missing source node")?;
                    let spec = doc.parts.get(part).ok_or("unknown part")?;
                    if nodes.insert(part, NodeSource { source, spec }).is_some() {
                        return Err("surface_sources: repeated node".into());
                    }
                }
                json!({"rep":rep,"spacing":surface.spacing,"nodes":nodes,
                    "node_count":surface.nodes.len(),"tags":doc.tags,
                    "action_count":doc.actions.len()})
            }
            Self::ProbeRegion(query) => {
                query.check_revision(revision)?;
                model(&query.rep)?;
                let product = load(&query.rep)?;
                let p = product.borrow();
                query.inspect(p, actor(p)?, revision)?
            }
            Self::Neighborhood {
                rep,
                target,
                seed,
                radius,
            } => {
                let p = model(rep)?.patch(target)?;
                json!({"method":"oriented_neighbors","target":target,"seed":seed,"radius":radius,
                    "space":"patch_local","points":p.neighborhood(seed, *radius)?})
            }
            Self::Action {
                action,
                pattern,
                upgrade,
                transfer_options,
            } => action::inspect(
                doc,
                action,
                pattern.as_ref(),
                *upgrade,
                transfer_options.as_ref(),
                policy,
                fetch,
            )?,
            Self::Describe { selector } => {
                let selected = doc.select(selector)?;
                let parts = action::parts(doc, &selected)?;
                let mut reps = serde_json::Map::new();
                for (key, rep) in &doc.representations {
                    let Some((artifact, product)) = fetch(key)? else {
                        reps.insert(key.clone(), json!({"status":"unbuilt"}));
                        continue;
                    };
                    let product = product.borrow();
                    let id = actor(product)?;
                    let spec = &product.bundle.actors[0];
                    let rig = product
                        .bundle
                        .rigs
                        .iter()
                        .find(|r| r.id == spec.rig_id)
                        .ok_or("missing preview rig")?;
                    let packets: Vec<_> = rig
                        .clips
                        .iter()
                        .map(|clip| HostPacket::PlayActorClip {
                            actor_id: id.clone(),
                            clip_id: clip.id.clone(),
                        })
                        .collect();
                    let mut sources = serde_json::Map::new();
                    for &part in &selected {
                        let data = match rep {
                            Representation::Pixels(art) if art.live.is_some() => {
                                source::live_layer(art, part, None, false)?
                            }
                            Representation::Pixels(art) => {
                                let l = art
                                    .layers
                                    .iter()
                                    .find(|l| l.part == part)
                                    .ok_or("missing layer")?;
                                json!({"pivot":l.pivot,"offset":l.offset,"anchors":l.anchors,"source_frames":l.frames.len(),"visible_only_import":art.observed.is_some(),"reverse_angle":l.reverse_angle,"poses":l.poses,"keys":l.keys})
                            }
                            Representation::Surface(surface) => {
                                let node = surface.nodes.get(part).ok_or("missing surface node")?;
                                let patches: Vec<_> = node.patches.keys().collect();
                                json!({"offset":node.offset,"axis":node.axis,"binding":node.binding,"anchors":node.anchors,"patches":patches,"source_point_counts":node.source_point_counts()})
                            }
                        };
                        sources.insert(part.to_owned(), data);
                    }
                    let (kind, axes) = match rep {
                        Representation::Pixels(_) => ("pixels", "canvas px, right +X, down +Y"),
                        Representation::Surface(_) => {
                            ("surface", "model units, right-handed, up +Z")
                        }
                    };
                    let count: usize = product.bundle.surfels.iter().map(|s| s.point_count()).sum();
                    let mut description = json!({"kind":kind,"artifact":artifact,"coordinates":axes,"preview_actor":id,
                        "rig_id":rig.id,"sockets":doc.sockets,"equipment_mode":if doc.sockets.is_empty(){"none"}else if kind=="pixels"{"baked_card"}else{"particle_bindings"},"inventory":rig.inventory(),"play":packets,"sources":sources,
                        "cards":product.bundle.cards.len(),"particles":count});
                    if let Representation::Surface(surface) = rep {
                        if !surface.materials.is_empty() {
                            // The compiler indexes the palette in source map order.
                            description["material_ids"] =
                                json!(surface.materials.keys().collect::<Vec<_>>());
                        }
                        for (name, target) in &surface.morph_targets {
                            if parts.get(&target.part).is_some() {
                                description["morph_targets"][name] = json!({"part":target.part});
                            }
                        }
                    }
                    reps.insert(key.clone(), description);
                }
                let mut evidence = json!({"schema_version":doc.schema_version,"name":doc.display_name,"license":doc.license,"tags":doc.tags,"parts":parts,"representations":reps,"actions":doc.actions,"policy":policy});
                describe_controls(doc, &parts, &mut evidence);
                evidence
            }
            Self::Checks => {
                let mut report = match checked {
                    Some(report) => json!(report),
                    None => json!(policy.inspect_products(doc, revision, &fetch)?),
                };
                report["configured"] = json!(!policy.rules.is_empty());
                report
            }
            Self::IdentityMigration(request) => {
                json!({"identity_migration": request.run(doc, policy)?})
            }
            Self::Identity(request) => {
                json!({"identity": request.evaluate(doc, policy, revision, load)?})
            }
            Self::PixelColors { rep, action, part } => {
                let product = load(rep)?;
                source::pixel_colors(doc, &product.borrow().locations, rep, action, part)?
            }
            Self::Pixel {
                rep,
                action,
                beat,
                canvas: [x, y],
            } => {
                let product = load(rep)?;
                let product = product.borrow();
                let SourceMap::Pixels { frames } = &product.locations else {
                    return Err("expected a pixel representation".into());
                };
                let (fi, map) = frames
                    .iter()
                    .enumerate()
                    .find(|(_, f)| f.action == *action && f.beat == *beat)
                    .ok_or("unknown frame")?;
                let card = product.bundle.cards.first().ok_or("missing card")?;
                if *x >= card.width || *y >= card.height {
                    return Err("outside canvas".into());
                }
                let pixels = card
                    .decode_true_color_frame_rgba(fi)
                    .ok_or("missing decoded frame")?;
                let i = (usize::from(*y) * usize::from(card.width) + usize::from(*x)) * 4;
                let contributors:Vec<_>=map.parts.iter().filter_map(|(part,r)|r.source_pixel(*x,*y).map(|xy|json!({
                    "part":part,"source_pixel":xy,"source_frame":r.source_frame,"visible":r.visible,"anchors":r.anchors
                }))).collect();
                json!({"units":"canvas_px","beat":beat,"time_ms":map.time_ms,"image_id":map.image_id,"rgba":&pixels[i..i+4],"contributors":contributors})
            }
            Self::Pick {
                rep,
                origin,
                direction,
                detail,
            } => {
                let hit = load(rep)?.borrow().pick(*origin, *direction, *detail)?;
                let marker = hit.as_ref().map(|h| {
                    Marker::from_hit(&h.part, &h.patch, h.point_id.as_deref(), h.section, h.uv)
                });
                json!({"space":"model_rest","detail":detail,"hit":hit,"marker":marker})
            }
            Self::Section {
                rep,
                origin,
                normal,
                detail,
            } => {
                json!({"space":"model_rest","detail":detail,"intersecting_discs":load(rep)?.borrow().section(*origin,*normal,*detail)?})
            }
            Self::Coverage {
                rep,
                target,
                detail,
            } => json!(model(rep)?.coverage(load(rep)?.borrow(), target, *detail)?),
            Self::Fit {
                rep,
                ring,
                shaft,
                detail,
            } => json!(model(rep)?.fit(load(rep)?.borrow(), ring, shaft, *detail)?),
            Self::Motion { rep, goal } => {
                let p = load(rep)?;
                let p = p.borrow();
                json!(goal.measure_action(doc, rep, p, &actor(p)?, &[])?)
            }
            Self::Trace {
                rep,
                action,
                marker,
                times_ms,
            } => {
                let p = load(rep)?;
                let p = p.borrow();
                let actor = actor(p)?;
                let mut replay = Replay::new(&p.bundle);
                replay.play(&actor, action)?;
                let schedule = Schedule::new(doc, rep, action, [marker.part.as_str()])?;
                let mut samples = vec![];
                for &t in times_ms {
                    let frame = replay.at(t)?;
                    let pose = frame.actor(&actor)?;
                    let location = locate(&p.bundle, &p.locations, &frame, pose, marker)?;
                    let mut at = schedule.at(t);
                    if let SourceMap::Pixels { frames } = &p.locations {
                        at.check_pose_drawing(
                            doc,
                            pose,
                            &frames[location.frame.ok_or("missing card frame")?],
                        )?;
                    }
                    let mut sample = json!(at);
                    sample["requested_clip"] = json!(pose.requested);
                    sample["clip"] = json!(pose.resolved);
                    if let Some(basis) = &pose.variant_basis {
                        sample["variant_basis"] = json!(basis);
                    }
                    sample["progress"] = json!(pose.progress);
                    sample["location"] = json!(location);
                    samples.push(sample);
                }
                json!({"actor":actor,"marker":marker,"samples":samples})
            }
        };
        Ok(json!({"entity_id":doc.entity_id,"revision":revision,"evidence":evidence}))
    }
}
