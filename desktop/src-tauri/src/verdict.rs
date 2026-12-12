// SPDX-License-Identifier: Apache-2.0
//! One index state out of the two shapes core 0.4.3 uses for it: an error from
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
    /// Knowledge answers do not depend on the code index.
    NotApplicable,
    /// `changes` kept its Git facts but read nothing from the index.
    Unavailable {
        reasons: Vec<String>,
    },
    /// A value this viewer does not know is shown as it came.
    Unknown {
        status: String,
        reasons: Vec<String>,
    },
}

/// The core's own guidance for repairing an index, copied as it came: nothing here is worded
/// or composed by the viewer. `message` and `command` are absent when the core sent none
/// (a core older than the repair contract sends no `repair` at all, which is not an
/// answer of "nothing to repair").
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Repair {
    pub condition: String,
    pub message: Option<String>,
    pub command: Option<String>,
}

fn copy_repair(object: &Value, message_key: &str) -> Option<Repair> {
    Some(Repair {
        condition: object["condition"].as_str()?.to_string(),
        message: object[message_key].as_str().map(String::from),
        command: object["command"].as_str().map(String::from),
    })
}

/// `riltra_repo_status`: `index_status.repair`, an object or null.
pub fn repair_of_status(payload: &Value) -> Option<Repair> {
    copy_repair(&payload["index_status"]["repair"], "message")
}

/// `riltra_project_map`: the first next action that carries a `condition`.
pub fn repair_of_map(payload: &Value) -> Option<Repair> {
    payload["next_actions"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|action| copy_repair(action, "reason"))
}

/// A tool error that carries `condition` (and `command`) beside `kind` and `message`.
pub fn repair_of_error(payload: &Value) -> Option<Repair> {
    copy_repair(payload, "message")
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

/// `riltra_code_changes` and `riltra_change_checks` success payloads: a schema mismatch is
/// only in the reasons, under `unavailable` (changes) or `unknown` (checks).
pub fn from_change(payload: &Value) -> IndexState {
    let index = &payload["index_freshness"];
    let status = index["status"].as_str().unwrap_or("missing");
    match classify(status, &index["reasons"]) {
        IndexState::Unknown { status, reasons } => {
            if reasons.iter().any(|r| r == "schema-outdated") {
                IndexState::SchemaOlder
            } else if reasons.iter().any(|r| r == "schema-ahead") {
                IndexState::SchemaNewer
            } else if status == "unavailable" {
                IndexState::Unavailable { reasons }
            } else {
                IndexState::Unknown { status, reasons }
            }
        }
        known => known,
    }
}

/// A success payload of a code tool: search and query say `freshness` as a string, the
/// relation tools as an object, a packet per anchor. An ambiguous anchor has none.
pub fn from_code(payload: &Value) -> IndexState {
    let anchor = &payload["anchors"][0];
    if anchor["status"] == "no-index" {
        return IndexState::NoIndex;
    }
    let (status, reasons) = if payload["freshness"].is_string() {
        (&payload["freshness"], &payload["reasons"])
    } else if payload["freshness"].is_object() {
        (
            &payload["freshness"]["status"],
            &payload["freshness"]["reasons"],
        )
    } else {
        let evidence = &anchor["context_evidence"];
        (&evidence["freshness"], &evidence["freshness_reasons"])
    };
    classify(status.as_str().unwrap_or("not-reported"), reasons)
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
    fn code_payloads_report_freshness_in_three_shapes() {
        let stale = IndexState::Stale {
            reasons: vec!["r".into()],
        };
        for payload in [
            json!({"freshness": "stale", "reasons": ["r"]}),
            json!({"freshness": {"status": "stale", "reasons": ["r"]}}),
            json!({"anchors": [{"status": "resolved",
                   "context_evidence": {"freshness": "stale", "freshness_reasons": ["r"]}}]}),
        ] {
            assert_eq!(from_code(&payload), stale, "{payload}");
        }
        assert_eq!(
            from_code(&json!({"freshness": "unknown", "reasons": ["no-index"]})),
            IndexState::NoIndex
        );
        assert_eq!(
            from_code(&json!({"anchors": [{"status": "no-index"}]})),
            IndexState::NoIndex
        );
    }

    #[test]
    fn change_payloads() {
        let with = |status: &str, reasons: &[&str]| {
            from_change(&json!({"index_freshness": {"status": status, "reasons": reasons}}))
        };
        assert_eq!(with("no-index", &[]), IndexState::NoIndex);
        assert_eq!(
            with("unavailable", &["schema-outdated"]),
            IndexState::SchemaOlder
        );
        assert_eq!(with("unknown", &["schema-ahead"]), IndexState::SchemaNewer);
        assert_eq!(
            with("unavailable", &["graph-proof-incompatible"]),
            IndexState::Unavailable {
                reasons: vec!["graph-proof-incompatible".into()]
            }
        );
        assert!(matches!(with("later", &[]), IndexState::Unknown { .. }));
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

    #[test]
    fn repair_is_copied_from_the_core_and_never_made_up() {
        let status = json!({"index_status": {"freshness": "stale", "reasons": [],
            "repair": {"condition": "stale", "message": "m", "command": "c"}}});
        assert_eq!(
            repair_of_status(&status),
            Some(Repair {
                condition: "stale".into(),
                message: Some("m".into()),
                command: Some("c".into())
            })
        );
        // A core older than the contract sends no `repair`; a null one has nothing to repair.
        assert_eq!(repair_of_status(&json!({"index_status": {}})), None);
        assert_eq!(
            repair_of_status(&json!({"index_status": {"repair": null}})),
            None
        );
        let map = json!({"next_actions": [
            {"kind": "read_instructions", "reason": "r0"},
            {"kind": "use_compatible_build", "reason": "r1", "condition": "schema_newer"}]});
        assert_eq!(
            repair_of_map(&map),
            Some(Repair {
                condition: "schema_newer".into(),
                message: Some("r1".into()),
                command: None
            })
        );
        let error = json!({"kind": "concept_not_built", "message": "m", "condition": "concept_not_built", "command": "c"});
        assert_eq!(
            repair_of_error(&error).unwrap().command.as_deref(),
            Some("c")
        );
        assert_eq!(
            repair_of_error(&json!({"kind": "other", "message": "m"})),
            None
        );
    }
}
