use std::sync::Arc;

use scultui_core::{AgentStatus, SessionReplay};

#[test]
fn replays_mcp_eval_error_caching_and_export() {
    let mut replay = SessionReplay::new();

    assert!(replay.apply_mcp_journal_line("   ").unwrap().is_none());
    assert!(replay.apply_mcp_journal_line("{not valid json").is_err());

    let f1 = replay
        .apply_mcp_journal_line(
            r#"{"t":1,"tool":"eval","ms":2.5,"ok":true,"args":{"code":"base = box(2,2,1)"}}"#,
        )
        .unwrap()
        .unwrap();
    assert_eq!(f1.status, AgentStatus::Working);
    assert!(f1.mesh.total_tris >= 12);

    // Read-only inspect reuses the exact same Arc<MeshBundle> without re-extracting.
    let f_inspect = replay
        .apply_mcp_journal_line(r#"{"t":2,"tool":"inspect","ms":0.4,"ok":true,"args":{}}"#)
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(&f1.mesh, &f_inspect.mesh));

    // Failed eval marks Retrying, surfaces the Sculta error summary, and preserves geometry.
    let f_err = replay
        .apply_mcp_journal_line(
            r#"{"t":3,"tool":"eval","ms":1.1,"ok":false,"args":{"code":"bad = ???"}}"#,
        )
        .unwrap()
        .unwrap();
    assert_eq!(f_err.status, AgentStatus::Retrying);
    assert!(
        f_err.step_label.starts_with("Retry"),
        "expected error summary label, got: {}",
        f_err.step_label
    );
    assert!(Arc::ptr_eq(&f1.mesh, &f_err.mesh));

    let f_exp = replay
        .apply_mcp_journal_line(
            r#"{"t":4,"tool":"export","ms":3.0,"ok":true,"args":{"paths":["/tmp/part.glb","/tmp/part.step"]}}"#,
        )
        .unwrap()
        .unwrap();
    assert_eq!(f_exp.status, AgentStatus::Done);
    assert!(f_exp.step_label.contains("GLB"));
    assert!(f_exp.step_label.contains("STEP"));
    assert!(Arc::ptr_eq(&f1.mesh, &f_exp.mesh));

    // Reset clears cached geometry.
    let f_reset = replay
        .apply_mcp_journal_line(
            r#"{"t":5,"tool":"tx","ms":0.2,"ok":true,"args":{"action":"reset"}}"#,
        )
        .unwrap()
        .unwrap();
    assert_eq!(f_reset.mesh.total_tris, 0);
    assert!(!Arc::ptr_eq(&f1.mesh, &f_reset.mesh));
}
