use std::fs;
use std::path::PathBuf;
use voxlet_authoring::guard::{Policy, Status};
use voxlet_compiler::entity::Document;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

const UPGRADED_CATALOG: &[&str] = &[
    "voxbot",
    "song-bianjing/citizen",
    "song-bianjing/cargo-ship",
    "song-bianjing/river-punt",
    "song-bianjing/tavern-banner",
    "song-bianjing/willow-curtain",
    "shanhai/baize",
    "shanhai/bifang",
    "shanhai/danfeng",
    "shanhai/dijiang",
    "shanhai/feifei",
    "shanhai/feiyi",
    "shanhai/huodou",
    "shanhai/jiuwei",
    "shanhai/kun",
    "shanhai/yinglong",
    "deepseek-whale",
];

#[test]
fn upgraded_authoring_v2_catalog_validates_and_passes_all_policies() {
    let base = repo_root().join("examples/authoring");

    // Non-commercial third-party/showcase families keep per-directory NOTICE.md.
    assert!(base.join("song-bianjing/NOTICE.md").is_file());
    assert!(base.join("deepseek-whale/NOTICE.md").is_file());

    let mut total_rules = 0usize;
    for rel in UPGRADED_CATALOG {
        let dir = base.join(rel);
        let doc_raw = fs::read_to_string(dir.join("entity.json"))
            .unwrap_or_else(|e| panic!("failed reading {rel}/entity.json: {e}"));
        let doc: Document = serde_json::from_str(&doc_raw)
            .unwrap_or_else(|e| panic!("invalid v2 document in {rel}: {e}"));
        doc.validate()
            .unwrap_or_else(|e| panic!("document validation failed for {rel}: {e}"));

        let policy_raw = fs::read_to_string(dir.join("checks.json"))
            .unwrap_or_else(|e| panic!("failed reading {rel}/checks.json: {e}"));
        let policy: Policy = serde_json::from_str(&policy_raw)
            .unwrap_or_else(|e| panic!("invalid policy in {rel}: {e}"));
        assert!(
            !policy.rules.is_empty(),
            "{rel}/checks.json must define at least one policy rule"
        );

        let report = policy
            .inspect(&doc)
            .unwrap_or_else(|e| panic!("policy evaluation failed for {rel}: {e}"));
        for (rule, finding) in &report.checks {
            assert_eq!(
                finding.status, Status::Pass,
                "{rel}: rule '{rule}' did not pass ({:?}): {}",
                finding.status, finding.evidence
            );
        }
        total_rules += report.checks.len();
    }
    assert_eq!(total_rules, 76);
}
