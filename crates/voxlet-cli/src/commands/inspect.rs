use std::collections::BTreeMap;
use std::io::{self, Write};

use voxlet_compiler::inspect_world_bundle;
use voxlet_format::{grid::GridAddress, SpatialInspectReport};

use super::{bundle_summary_json, load_or_compile_world};

fn write_report<W: Write>(
    out: &mut W,
    report: &SpatialInspectReport,
    as_json: bool,
) -> io::Result<()> {
    if as_json {
        let json = serde_json::to_string_pretty(report)
            .map_err(|e| io::Error::other(format!("failed to serialize report: {e}")))?;
        return writeln!(out, "{json}");
    }

    let mut kind_counts: BTreeMap<String, usize> = BTreeMap::new();
    for node in &report.scene_graph.nodes {
        *kind_counts.entry(format!("{:?}", node.kind)).or_insert(0) += 1;
    }
    let mut edge_counts: BTreeMap<String, usize> = BTreeMap::new();
    for edge in &report.scene_graph.edges {
        *edge_counts
            .entry(format!("{:?}", edge.relation))
            .or_insert(0) += 1;
    }

    writeln!(out, "Scene Graph: '{}'", report.scene_graph.bundle_id)?;
    writeln!(
        out,
        "  World Bounds: [{:.1}, {:.1}, {:.1}] .. [{:.1}, {:.1}, {:.1}]",
        report.scene_graph.world_min[0],
        report.scene_graph.world_min[1],
        report.scene_graph.world_min[2],
        report.scene_graph.world_max[0],
        report.scene_graph.world_max[1],
        report.scene_graph.world_max[2],
    )?;
    writeln!(
        out,
        "  Nodes ({}): {}",
        report.scene_graph.nodes.len(),
        kind_counts
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ")
    )?;
    writeln!(
        out,
        "  Edges ({}): {}",
        report.scene_graph.edges.len(),
        if edge_counts.is_empty() {
            "none".to_string()
        } else {
            edge_counts
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    )?;

    if !report.camera_framing.is_empty() {
        writeln!(out, "  Camera Framing:")?;
        for cam in &report.camera_framing {
            writeln!(
                out,
                "    - {}: visible={}/{}, primary_coverage={:.2}, occluded={}",
                cam.preset_id,
                cam.visible_actors,
                cam.total_actors,
                cam.primary_coverage_ratio,
                cam.occluded
            )?;
        }
    }

    if report.issues.is_empty() {
        writeln!(out, "  Issues: none")?;
    } else {
        writeln!(out, "  Issues ({}):", report.issues.len())?;
        for issue in &report.issues {
            writeln!(
                out,
                "    - [{:?}] {}: {}",
                issue.severity, issue.code, issue.message
            )?;
        }
    }

    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut input: Option<String> = None;
    let mut as_json = false;
    let mut summary = false;

    let mut particle = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--particle" => {
                let raw = args.next().ok_or("missing grid address after --particle")?;
                particle = Some(
                    serde_json::from_str::<GridAddress>(raw)
                        .map_err(|e| format!("invalid grid address: {e}"))?,
                );
            }
            "--json" => as_json = true,
            "--summary" => summary = true,
            other if !other.starts_with('-') => input = Some(other.to_string()),
            other => return Err(format!("unknown option '{other}'")),
        }
    }

    if summary && particle.is_some() {
        return Err("choose either --summary or --particle".into());
    }
    let target = input.ok_or("missing <scene.json | bundle.vxc>")?;
    let bundle = load_or_compile_world(&target)?;

    let stdout = io::stdout();
    let mut out = stdout.lock();
    if let Some(at) = particle {
        let color = at.read(&bundle).map_err(|e| e.to_string())?;
        return match writeln!(
            out,
            "{}",
            serde_json::json!({"at": at, "color": color, "occupied": color.occupied()})
        ) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            Err(e) => Err(format!("failed writing particle: {e}")),
        };
    }
    if summary {
        let val = bundle_summary_json(&bundle, Some(&target));
        let res = if as_json {
            serde_json::to_string_pretty(&val)
                .map_err(|e| io::Error::other(format!("failed to serialize summary: {e}")))
                .and_then(|s| writeln!(out, "{s}"))
        } else {
            write_summary(&mut out, &val)
        };
        return match res {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            Err(e) => Err(format!("failed writing inspect summary: {e}")),
        };
    }

    let report = inspect_world_bundle(&bundle);
    emit_report(&mut out, &report, as_json)
}

fn write_summary<W: Write>(out: &mut W, val: &serde_json::Value) -> io::Result<()> {
    writeln!(
        out,
        "Voxlet Summary: '{}' ({} bytes)",
        val["bundle_id"].as_str().unwrap_or(""),
        val["file_bytes"].as_u64().unwrap_or(0)
    )?;
    let c = &val["counts"];
    writeln!(
        out,
        "  Counts: chunks={}, bricks={}, cards={} ({} frames), surfels={} ({} pts), actors={}",
        c["chunks"],
        c["bricks"],
        c["cards"],
        c["card_frames"],
        c["surfels"],
        c["surfel_points"],
        c["actors"]
    )?;
    if let Some(actors) = val["actors"].as_array() {
        writeln!(out, "  Actors ({}):", actors.len())?;
        for a in actors {
            let clips: Vec<&str> = a["clips"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|cl| cl["id"].as_str())
                .collect();
            let sockets: Vec<&str> = a["sockets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|sk| sk["id"].as_str())
                .collect();
            writeln!(
                out,
                "    - {} (rig={}, active_clip='{}', clips=[{}], sockets=[{}])",
                a["id"].as_str().unwrap_or(""),
                a["rig_id"].as_str().unwrap_or(""),
                a["active_clip"].as_str().unwrap_or(""),
                clips.join(", "),
                sockets.join(", ")
            )?;
        }
    }
    if let Some(presets) = val["camera_presets"].as_array() {
        let ids: Vec<&str> = presets.iter().filter_map(|p| p.as_str()).collect();
        writeln!(out, "  Camera Presets: [{}]", ids.join(", "))?;
    }
    if let Some(snippet) = val["quick_embed"]["web_tsx"].as_str() {
        writeln!(out, "  Quick Embed: {snippet}")?;
    }
    Ok(())
}

fn emit_report<W: Write>(
    out: &mut W,
    report: &SpatialInspectReport,
    as_json: bool,
) -> Result<(), String> {
    match write_report(out, report, as_json) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(format!("failed writing inspect report: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::SemanticSceneGraph;

    struct BrokenPipeWriter;

    impl Write for BrokenPipeWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "pipe closed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn inspect_ignores_broken_pipe_cleanly() {
        let report = SpatialInspectReport {
            scene_graph: SemanticSceneGraph {
                bundle_id: "pipe-test".into(),
                world_min: [0.0; 3],
                world_max: [16.0; 3],
                nodes: vec![],
                edges: vec![],
            },
            issues: vec![],
            camera_framing: vec![],
        };
        assert!(emit_report(&mut BrokenPipeWriter, &report, true).is_ok());
        assert!(emit_report(&mut BrokenPipeWriter, &report, false).is_ok());
    }
}
