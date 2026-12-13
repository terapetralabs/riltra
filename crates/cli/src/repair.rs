// SPDX-License-Identifier: Apache-2.0
//! The single author of index-repair guidance: which condition a non-fresh
//! index is in, and the exact CLI command (if any) that repairs it.
//!
//! A command is only offered for a condition the backend verified. A client
//! (the desktop viewer, an agent) displays these strings and never composes
//! its own. The repository name is quoted for the shell of the platform this
//! binary runs on, as every other command string in the core is.

use crate::json;
use crate::provider_setup::{quote, Shell};

pub const NO_INDEX: &str = "no_index";
pub const STALE: &str = "stale";
pub const SCHEMA_OLDER: &str = "schema_older";
pub const SCHEMA_NEWER: &str = "schema_newer";
pub const SCHEMA_NEWER_GUIDANCE: &str =
    "keep the store untouched and use a Riltra build that supports it; do not reindex";
pub const GRAPH_PROOF_INCOMPATIBLE: &str = "graph_proof_incompatible";
pub const CONCEPT_NOT_BUILT: &str = "concept_not_built";

fn quoted(repo: &str) -> String {
    quote(Shell::current(), repo)
}

/// Build or rebuild the index of `repo`.
pub fn index_command(repo: &str) -> String {
    format!("riltra index --repo {}", quoted(repo))
}

/// Rebuild the index of `repo` from scratch.
pub fn index_full_command(repo: &str) -> String {
    format!("riltra index --full --repo {}", quoted(repo))
}

/// Open the store with the migrating path (writes the store; needs approval).
pub fn index_status_command(repo: &str) -> String {
    format!("riltra index status --repo {}", quoted(repo))
}

/// The repair of one verified condition. `command` is `None` when the right
/// action is not a command (a newer schema: do not reindex).
#[derive(Debug, Clone, PartialEq)]
pub struct Repair {
    pub condition: &'static str,
    pub message: &'static str,
    pub command: Option<String>,
}

/// The repair for an `index status` verdict, or `None` when the verdict does
/// not establish a condition that a command repairs (`fresh`, or `unknown`
/// for a reason such as an unreadable root, which a reindex may not fix).
pub fn for_freshness(repo: &str, status: &str, reasons: &[String]) -> Option<Repair> {
    let has = |reason: &str| reasons.iter().any(|r| r == reason);
    if has("no-index") || has("no-snapshot") {
        return Some(Repair {
            condition: NO_INDEX,
            message: "no index snapshot exists for this repository; build one with the command",
            command: Some(index_command(repo)),
        });
    }
    if status == "stale" && rebuild_can_clear(reasons) {
        return Some(Repair {
            condition: STALE,
            message:
                "the indexed snapshot no longer matches the source; rebuild it with the command",
            command: Some(index_command(repo)),
        });
    }
    None
}

/// Whether a `stale` verdict has a reason a rebuild removes. A dirty worktree
/// or unavailable Git alone is not repaired by rebuilding the index.
pub fn rebuild_can_clear(reasons: &[String]) -> bool {
    reasons
        .iter()
        .any(|r| !matches!(r.as_str(), "dirty" | "git-unavailable" | "git-unverifiable"))
}

/// `null`, or `{"condition":..,"message":..,"command":..|null}`.
pub fn json(repair: Option<&Repair>) -> String {
    match repair {
        None => "null".to_string(),
        Some(r) => format!(
            "{{\"condition\":\"{}\",\"message\":\"{}\",\"command\":{}}}",
            r.condition,
            json::escape(r.message),
            match &r.command {
                Some(c) => format!("\"{}\"", json::escape(c)),
                None => "null".to_string(),
            }
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reasons(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn commands_quote_the_repo_name() {
        assert_eq!(index_command("demo"), "riltra index --repo demo");
        assert_eq!(
            index_full_command("demo"),
            "riltra index --full --repo demo"
        );
        assert_eq!(
            index_status_command("demo"),
            "riltra index status --repo demo"
        );
        assert!(index_command("x; y").ends_with("'x; y'"));
        assert!(index_full_command("it's").contains("--repo"));
    }

    #[test]
    fn missing_index_and_snapshot_are_no_index() {
        for reason in ["no-index", "no-snapshot"] {
            let r = for_freshness("demo", "unknown", &reasons(&[reason])).unwrap();
            assert_eq!(r.condition, NO_INDEX);
            assert_eq!(r.command.as_deref(), Some("riltra index --repo demo"));
        }
    }

    #[test]
    fn stale_status_is_stale() {
        let r = for_freshness("demo", "stale", &reasons(&["content-changed"])).unwrap();
        assert_eq!(r.condition, STALE);
        assert_eq!(r.command.as_deref(), Some("riltra index --repo demo"));
    }

    #[test]
    fn fresh_and_unverifiable_have_no_repair() {
        assert!(for_freshness("demo", "fresh", &[]).is_none());
        assert!(for_freshness("demo", "stale", &reasons(&["dirty"])).is_none());
        assert!(for_freshness("demo", "stale", &reasons(&["dirty", "git-unavailable"])).is_none());
        assert!(for_freshness(
            "demo",
            "stale",
            &reasons(&["git-unavailable", "content-changed"])
        )
        .is_some());
        assert!(for_freshness("demo", "stale", &reasons(&["dirty", "head-changed"])).is_some());
        for reason in ["root-unreadable", "db-unreadable", "content-unverifiable"] {
            assert!(for_freshness("demo", "unknown", &reasons(&[reason])).is_none());
        }
        assert_eq!(json(None), "null");
    }

    #[test]
    fn json_has_fixed_key_order_and_null_command() {
        let r = Repair {
            condition: SCHEMA_NEWER,
            message: "m",
            command: None,
        };
        assert_eq!(
            json(Some(&r)),
            "{\"condition\":\"schema_newer\",\"message\":\"m\",\"command\":null}"
        );
    }
}
