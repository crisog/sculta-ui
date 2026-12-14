use std::path::Path;

use serde_json::Value;

pub fn compact_export_targets(args: &Value) -> String {
    if let Some(arr) = args.get("paths").and_then(Value::as_array) {
        let names: Vec<&str> = arr
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|p| Path::new(p).extension().and_then(|e| e.to_str()))
            .collect();
        if !names.is_empty() {
            return names.join(" + ").to_uppercase();
        }
    }
    if let Some(p) = args.get("path").and_then(Value::as_str)
        && let Some(ext) = Path::new(p).extension().and_then(|e| e.to_str())
    {
        return ext.to_uppercase();
    }
    String::new()
}

pub fn infer_label(code: &str, ok: bool, err_summary: Option<&str>) -> String {
    if !ok {
        if let Some(msg) = err_summary.map(str::trim).filter(|m| !m.is_empty()) {
            return truncate_str(&format!("Retry · {msg}"), 34);
        }
        return "Strict rollback · retrying".to_string();
    }
    for line in code.lines() {
        let t = line.trim();
        if let Some(comment) = t.strip_prefix('#') {
            let c = comment.trim();
            if !c.is_empty() {
                return truncate_str(c, 30);
            }
        }
    }
    let mut names = Vec::new();
    for line in code.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with('|') {
            continue;
        }
        if let Some((lhs, _)) = t.split_once('=') {
            let var = lhs.trim();
            if !var.is_empty() && !var.contains(' ') && !var.starts_with('_') {
                names.push(var);
            }
        }
    }
    if !names.is_empty() {
        let joined = names.join(", ");
        return truncate_str(&format!("Built {joined}"), 30);
    }
    "Updated geometry".to_string()
}

pub fn truncate_str(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{}...", out.trim_end())
    } else {
        out
    }
}

/// Converts a watched filename like `agent-01_planetary-gearbox.jsonl` into
/// `(display_name, source_tag)`.
pub fn derive_agent_labels(path: &Path) -> (String, String) {
    let raw_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("agent");

    let base = if raw_stem.eq_ignore_ascii_case("session") || raw_stem.eq_ignore_ascii_case("mcp") {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or(raw_stem)
    } else {
        raw_stem
    };

    let pretty = base
        .replace(['_', '-'], " ")
        .split_whitespace()
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), cs.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");

    let display = if pretty.is_empty() {
        "Agent".to_string()
    } else {
        truncate_str(&pretty, 24)
    };
    let tag = truncate_str(base, 18);
    (display, tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_clean_agent_labels() {
        let (name, tag) = derive_agent_labels(Path::new("/tmp/sessions/bracket-agent.jsonl"));
        assert_eq!(name, "Bracket Agent");
        assert_eq!(tag, "bracket-agent");

        let (name2, tag2) =
            derive_agent_labels(Path::new("/tmp/sessions/drone_frame/session.jsonl"));
        assert_eq!(name2, "Drone Frame");
        assert_eq!(tag2, "drone_frame");
    }
}
