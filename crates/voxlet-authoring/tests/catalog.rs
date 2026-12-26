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
    "examples/authoring/voxbot",
    "examples/authoring/shanhai/baize",
    "examples/authoring/shanhai/bifang",
    "examples/authoring/shanhai/danfeng",
    "examples/authoring/shanhai/dijiang",
    "examples/authoring/shanhai/feifei",
    "examples/authoring/shanhai/feiyi",
    "examples/authoring/shanhai/huodou",
    "examples/authoring/shanhai/jiuwei",
    "examples/authoring/shanhai/kun",
    "examples/authoring/shanhai/yinglong",
    "showcase/authoring/deepseek-whale",
];

#[test]
fn upgraded_authoring_v2_catalog_validates_and_passes_all_policies() {
    let root = repo_root();

    // Non-commercial third-party showcase keeps per-directory NOTICE.md.
    assert!(root.join("showcase/authoring/deepseek-whale/NOTICE.md").is_file());

    let mut total_rules = 0usize;
    for rel in UPGRADED_CATALOG {
        let dir = root.join(rel);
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
    assert_eq!(total_rules, 60);
}
