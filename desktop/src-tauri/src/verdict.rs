// SPDX-License-Identifier: Apache-2.0
//! One index state out of the two shapes core 0.4.2 uses for it: an error from
//! `repo_status`, or a successful `project_map` that says so inside (UI design, 2 and 2.1).

use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum IndexState {
    Fresh,
    Stale {
        reasons: Vec<String>,
    },
    NoIndex,
    SchemaOlder,
    SchemaNewer,
    /// A value this viewer does not know is shown as it came.
    Unknown {
        status: String,
        reasons: Vec<String>,
    },
}

/// A tool error of one of the index kinds, if it is one.
pub fn from_error(kind: &str) -> Option<IndexState> {
    match kind {
        "schema_outdated" => Some(IndexState::SchemaOlder),
        "schema_ahead" => Some(IndexState::SchemaNewer),
        "no_index" => Some(IndexState::NoIndex),
        _ => None,
    }
}

fn classify(status: &str, reasons: &Value) -> IndexState {
    let reasons: Vec<String> = reasons
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r.as_str().map(String::from))
        .collect();
    match status {
        "fresh" => IndexState::Fresh,
        "stale" => IndexState::Stale { reasons },
        "no-index" => IndexState::NoIndex,
        "unknown" if reasons.iter().any(|r| r == "no-index") => IndexState::NoIndex,
        _ => IndexState::Unknown {
            status: status.into(),
            reasons,
        },
    }
}

/// `riltra_repo_status` success payload.
pub fn from_status(payload: &Value) -> IndexState {
    let index = &payload["index_status"];
    classify(
        index["freshness"].as_str().unwrap_or("missing"),
        &index["reasons"],
    )
}

/// `riltra_project_map` success payload.
pub fn from_map(payload: &Value) -> IndexState {
    let snapshot = &payload["snapshot"];
    let status = snapshot["status"].as_str().unwrap_or("missing");
    if status == "unsupported-schema" {
        // The direction is only in `next_actions`.
        for action in payload["next_actions"].as_array().into_iter().flatten() {
            match action["kind"].as_str() {
                Some("refresh_index") => return IndexState::SchemaOlder,
                Some("use_compatible_build") => return IndexState::SchemaNewer,
                _ => {}
            }
        }
    }
    classify(status, &snapshot["reasons"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status(freshness: &str, reasons: &[&str]) -> Value {
        json!({"index_status": {"freshness": freshness, "reasons": reasons}})
    }

    fn map(status: &str, reasons: &[&str], next: &str) -> Value {
        json!({"snapshot": {"status": status, "reasons": reasons},
               "next_actions": [{"kind": next, "reason": "x"}]})
    }

    #[test]
    fn status_payloads() {
        assert_eq!(from_status(&status("fresh", &[])), IndexState::Fresh);
        assert_eq!(
            from_status(&status("unknown", &["no-index"])),
            IndexState::NoIndex
        );
        assert_eq!(
            from_status(&status("stale", &["head-changed"])),
            IndexState::Stale {
                reasons: vec!["head-changed".into()]
            }
        );
        assert_eq!(
            from_status(&status("later", &["new"])),
            IndexState::Unknown {
                status: "later".into(),
                reasons: vec!["new".into()]
            }
        );
    }

    #[test]
    fn error_kinds() {
        assert_eq!(from_error("schema_outdated"), Some(IndexState::SchemaOlder));
        assert_eq!(from_error("schema_ahead"), Some(IndexState::SchemaNewer));
        assert_eq!(from_error("no_index"), Some(IndexState::NoIndex));
        assert_eq!(from_error("store_error"), None);
    }

    #[test]
    fn a_successful_map_is_never_read_as_an_empty_result() {
        assert_eq!(
            from_map(&map("no-index", &["no-index"], "build_index")),
            IndexState::NoIndex
        );
        let old = map(
            "unsupported-schema",
            &["unsupported-schema:5"],
            "refresh_index",
        );
        assert_eq!(from_map(&old), IndexState::SchemaOlder);
        let new = map(
            "unsupported-schema",
            &["unsupported-schema:7"],
            "use_compatible_build",
        );
        assert_eq!(from_map(&new), IndexState::SchemaNewer);
        assert_eq!(from_map(&map("fresh", &[], "x")), IndexState::Fresh);
        assert_eq!(
            from_map(&map("stale", &["branch-changed"], "x")),
            IndexState::Stale {
                reasons: vec!["branch-changed".into()]
            }
        );
    }
}
