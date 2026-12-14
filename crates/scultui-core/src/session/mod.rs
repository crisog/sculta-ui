pub mod labels;

use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use sculta_core::Scene;
use sculta_lang::{Dialect, eval_script_typed};
use serde::Deserialize;
use serde_json::Value;

use crate::agent::{AgentStatus, RecordedFrame};
use crate::geometry::{MeshBundle, extract_mesh_bundle};

pub use labels::derive_agent_labels;

#[derive(Clone, Debug)]
pub struct JournalError {
    pub message: String,
    pub snippet: String,
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "malformed MCP journal line ({}): {}",
            self.snippet, self.message
        )
    }
}

impl std::error::Error for JournalError {}

/// Stateful in-process Sculta scene replay engine (one per watched headless agent).
pub struct SessionReplay {
    scene: Scene,
    step_count: usize,
    last_mesh: Option<(u64, Arc<MeshBundle>)>,
}

impl Default for SessionReplay {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionReplay {
    pub fn new() -> Self {
        Self {
            scene: Scene::new(),
            step_count: 0,
            last_mesh: None,
        }
    }

    fn current_mesh(&mut self) -> Arc<MeshBundle> {
        let rev = self.scene.revision();
        if let Some((cached_rev, ref bundle)) = self.last_mesh
            && cached_rev == rev
        {
            return Arc::clone(bundle);
        }
        let bundle = Arc::new(extract_mesh_bundle(&self.scene));
        self.last_mesh = Some((rev, Arc::clone(&bundle)));
        bundle
    }

    /// Replay one flushed JSONL line written by `sculta-mcp --log <path>`.
    ///
    /// Returns `Ok(None)` for blank lines and `Err(JournalError)` for malformed JSON.
    pub fn apply_mcp_journal_line(
        &mut self,
        line: &str,
    ) -> Result<Option<RecordedFrame>, JournalError> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let rec: McpJournalRecord = serde_json::from_str(trimmed).map_err(|e| JournalError {
            message: e.to_string(),
            snippet: labels::truncate_str(trimmed, 48),
        })?;
        self.step_count += 1;

        let t0 = Instant::now();
        let mut ok = rec.ok;
        let label = match rec.tool.as_str() {
            "eval" => {
                let code = rec.args.get("code").and_then(Value::as_str).unwrap_or("");
                let strict = rec
                    .args
                    .get("strict")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let prev = self.scene.strict_manifold;
                self.scene.strict_manifold = strict;
                let eval_res = eval_script_typed(&mut self.scene, Dialect::Pipe, code);
                self.scene.strict_manifold = prev;
                let err_msg = eval_res.as_ref().err().map(|e| first_line(&e.to_string()));
                ok = eval_res.is_ok() && rec.ok;
                labels::infer_label(code, ok, err_msg.as_deref())
            }
            "tx" => {
                let action = rec
                    .args
                    .get("action")
                    .and_then(Value::as_str)
                    .unwrap_or("undo");
                let tag = rec.args.get("tag").and_then(Value::as_str);
                match action {
                    "checkpoint" => self.scene.checkpoint(tag.unwrap_or("default")),
                    "rollback" => {
                        let res = match tag {
                            Some(t) => self.scene.rollback(t),
                            None => self.scene.rollback_latest().map(|_| ()),
                        };
                        ok = res.is_ok() && rec.ok;
                    }
                    "undo" => {
                        ok = self.scene.undo().is_ok() && rec.ok;
                    }
                    "reset" => {
                        self.scene = Scene::new();
                        self.last_mesh = None;
                    }
                    _ => {}
                }
                match (action, tag) {
                    ("checkpoint", Some(t)) => format!("Checkpoint '{t}'"),
                    ("rollback", Some(t)) => format!("Rollback '{t}'"),
                    ("undo", _) => "Undo mutation".to_string(),
                    ("reset", _) => "Reset scene".to_string(),
                    _ => format!("tx {action}"),
                }
            }
            "export" => {
                let suffix = labels::compact_export_targets(&rec.args);
                if suffix.is_empty() {
                    "Exported model".to_string()
                } else {
                    format!("Exported {suffix}")
                }
            }
            "inspect" => "Inspected geometry".to_string(),
            other => other.to_string(),
        };

        let elapsed_ms = if rec.ms > 0.0 {
            rec.ms
        } else {
            t0.elapsed().as_secs_f64() * 1000.0
        };
        let status = if !ok {
            AgentStatus::Retrying
        } else if rec.tool == "export" {
            AgentStatus::Done
        } else {
            AgentStatus::Working
        };

        let mesh = self.current_mesh();
        Ok(Some(RecordedFrame {
            rev: self.scene.revision(),
            step_label: label,
            elapsed_ms,
            status,
            mesh,
        }))
    }

    /// Evaluate a standalone `.sculta` script file saved by a CLI agent.
    pub fn eval_script_file(&mut self, src: &str) -> RecordedFrame {
        self.step_count += 1;
        self.scene = Scene::new();
        self.last_mesh = None;
        let t0 = Instant::now();
        let eval_res = eval_script_typed(&mut self.scene, Dialect::Pipe, src);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let err_msg = eval_res.as_ref().err().map(|e| first_line(&e.to_string()));
        let ok = eval_res.is_ok();
        let mesh = self.current_mesh();
        RecordedFrame {
            rev: self.step_count as u64,
            step_label: labels::infer_label(src, ok, err_msg.as_deref()),
            elapsed_ms: ms,
            status: if ok {
                AgentStatus::Working
            } else {
                AgentStatus::Retrying
            },
            mesh,
        }
    }
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or(s).trim().to_string()
}

#[derive(Deserialize)]
struct McpJournalRecord {
    #[serde(default)]
    tool: String,
    #[serde(default)]
    ms: f64,
    #[serde(default = "default_true")]
    ok: bool,
    #[serde(default)]
    args: Value,
}

fn default_true() -> bool {
    true
}
