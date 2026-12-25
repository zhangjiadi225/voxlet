use super::*;
use crate::commands::mcp::{handle_mcp_request, McpSession};
use image::RgbaImage;
use std::{
    fs, io,
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};
use voxlet_format::media::{LayerSample, MediaTimeBase};
use voxlet_gpu::GpuError;

fn rpc(session: &mut McpSession, i: usize, args: Value) -> Value {
    let response = handle_mcp_request(
        session,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":NAMES[i],"arguments":args}}),
    )
    .unwrap();
    response["result"].clone()
}

fn payload(response: &Value) -> Value {
    assert_eq!(response["isError"], false, "{response}");
    serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn assert_png(result: &Value) {
    assert_eq!(result["content"][1]["mimeType"], "image/png");
    assert!(result["content"][1]["data"]
        .as_str()
        .unwrap()
        .starts_with("iVBOR"));
}

fn await_job(session: &mut McpSession, id: &Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let status = payload(&rpc(session, 4, json!({"job_id":id})));
        if matches!(
            status["status"].as_str(),
            Some("completed" | "cancelled" | "failed")
        ) {
            return status;
        }
        assert!(Instant::now() < deadline, "{status}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn target() -> Value {
    json!({"track_id":"item","entity_id":"item-id","label":"item","kind":"subject","blend":"over",
        "prompts":[{"frame":0,"bbox_xywh":[0,0,32,24]}]})
}

#[test]
fn open_review_annotate_extract_job_qa_promote_search() {
    if ["ffmpeg", "ffprobe"]
        .iter()
        .any(|p| Command::new(p).arg("-version").output().is_err())
    {
        eprintln!("skipping video ingest test: FFmpeg unavailable");
        return;
    }
    let root = std::env::temp_dir().join(format!("voxlet-video-mcp-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let src = root.join("input.mp4");
    assert!(Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=32x24:rate=25",
            "-frames:v",
            "3",
            "-c:v",
            "libx264"
        ])
        .arg(&src)
        .status()
        .unwrap()
        .success());
    let dir = root.join("shots.vxvideo");
    let lib = root.join("objects.vxlib");
    let mut session = McpSession::default();
    let opened = payload(&rpc(
        &mut session,
        0,
        json!({"input_path":src,"project_dir":dir,"shot_threshold":1.0}),
    ));
    assert_eq!(opened["frame_count"], 3);
    let review = rpc(&mut session, 1, json!({"project_dir":dir,"range":[0,2]}));
    assert_png(&review);
    let sheet = payload(&review);
    assert_eq!(sheet["cells"][1]["canvas_rect"]["width"], 32);
    let annotations =
        json!({"project_dir":dir,"annotations":[target()],"base_revision":sheet["revision"]});
    assert_eq!(
        payload(&rpc(&mut session, 2, annotations.clone()))["revision"],
        2
    );
    assert_eq!(rpc(&mut session, 2, annotations)["isError"], true);
    let invalid = json!({"project_dir":dir,"base_revision":2,"annotations":[target(),target()]});
    assert_eq!(rpc(&mut session, 2, invalid)["isError"], true);
    assert_eq!(video::project(&dir).unwrap().revision, 2);
    let job = payload(&rpc(
        &mut session,
        3,
        json!({"project_dir":dir,"adapter_id":"builtin-box","anchor":"top-left"}),
    ));
    let id = &job["job_id"];
    let status = await_job(&mut session, id);
    assert_eq!(status["status"], "completed", "{status}");
    assert_eq!(status["progress"], 1.);
    assert_eq!(status["revision"], 3);
    let saved = payload(&rpc(
        &mut McpSession::default(),
        4,
        json!({"project_dir":dir,"job_id":id}),
    ));
    assert_eq!(saved, status);
    let p = video::project(&dir).unwrap();
    let sample: &LayerSample = &p.layers[0].samples[0];
    assert_eq!(sample.anchor_px, [0., 0.]);
    let qa = rpc(
        &mut session,
        5,
        json!({"project_dir":dir,"layer_id":"item"}),
    );
    if qa["isError"] == true {
        assert_eq!(qa["content"][0]["text"], GpuError::NoAdapter.to_string());
        eprintln!("skipping GPU pixel assertions: no adapter");
    } else {
        let metrics = payload(&qa);
        assert_png(&qa);
        assert_eq!(metrics["particle_return_max_err"], 0);
        assert_eq!(metrics["frames_evaluated"], 3);
        assert_eq!(metrics["max_channel_err"], 0);
        assert_eq!(fs::read_dir(dir.join("work/qa")).unwrap().count(), 11);
    }
    let promoted = payload(&rpc(
        &mut session,
        6,
        json!({"project_dir":dir,"library_dir":lib,"all_tracks":true}),
    ));
    assert_eq!(promoted["asset_dirs"].as_array().unwrap().len(), 1);
    let search = payload(&rpc(
        &mut session,
        7,
        json!({"library_dir":lib,"entity_id":"item-id","kind":"character_clip"}),
    ));
    assert_eq!(search["assets"][0]["id"], "item-shot_0000");
    video::Manifest::Library.validate(&lib).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn extraction_rejects_agent_programs_and_unsafe_job_ids() {
    let mut session = McpSession::default();
    for params in [
        json!({"project_dir":".","adapter_bin":"untrusted"}),
        json!({"project_dir":".","adapter_id":"unregistered-program"}),
        json!({"project_dir":".","adapter_id":"builtin-box","args":["--agent-arg"]}),
    ] {
        let err = rpc(&mut session, 3, params);
        assert_eq!(err["isError"], true);
        let text = err["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("unknown field") || text.contains("unregistered"),
            "{text}"
        );
    }
    let err = rpc(
        &mut session,
        4,
        json!({"job_id":"../../project","project_dir":"."}),
    );
    assert_eq!(err["isError"], true);
}

struct PauseAdapter(mpsc::Sender<()>, mpsc::Receiver<()>);
impl VideoAdapter for PauseAdapter {
    fn id(&self) -> &str {
        "test"
    }
    fn run(&self, request: &AdapterRequest<'_>) -> io::Result<AdapterResult> {
        self.0.send(()).unwrap();
        self.1.recv_timeout(Duration::from_secs(5)).unwrap();
        BuiltinLumaMatteAdapter.run(request)
    }
}

#[test]
fn cancellation_during_adapter_preserves_project_and_reports_issues_on_failure() {
    let dir = std::env::temp_dir().join(format!("voxlet-cancel-{}.vxvideo", std::process::id()));
    ingest_frames_as_video_project(
        &[RgbaImage::new(32, 24)],
        &dir,
        MediaTimeBase { num: 1, den: 30 },
        &IngestOptions::default(),
    )
    .unwrap();
    let (ready, started) = mpsc::channel();
    let (resume, paused) = mpsc::channel();
    let mut session = McpSession::default();
    let options = ExtractOptions {
        targets: vec![serde_json::from_value(target()).unwrap()],
        ..Default::default()
    };
    let job = session
        .media_jobs
        .start(
            dir.clone(),
            Box::new(PauseAdapter(ready, paused)),
            vec![],
            options,
        )
        .unwrap();
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let id = &job["job_id"];
    let status = payload(&rpc(&mut session, 4, json!({"job_id":id,"cancel":true})));
    resume.send(()).unwrap();
    assert_eq!(status["status"], "cancelling");
    assert_eq!(await_job(&mut session, id)["status"], "cancelled");
    assert_eq!(video::project(&dir).unwrap().revision, 1);
    let job = payload(&rpc(
        &mut session,
        3,
        json!({"project_dir":dir,"shot_ids":["missing"]}),
    ));
    let failed = await_job(&mut session, &job["job_id"]);
    assert_eq!(failed["status"], "failed");
    assert!(failed["issues"][0]
        .as_str()
        .unwrap()
        .contains("unknown shot"));
    fs::remove_dir_all(dir).unwrap();
}
