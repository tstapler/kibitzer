//! The MCP architecture queries as values, so the same query function runs on the batch model
//! (in the MCP process) or on the daemon's resident model. Off by default: without
//! `architecture.incremental` this is the batch path and nothing is recorded.

use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::arch_model::{ArchModel, ModelCache, load_cached_model};
use crate::arch_telemetry::{QueryRecord, append_query, query_log_path};
use crate::mcp::{
    CallDirection, CallTraversalRequest, GetArchitectureNodeRequest, ImpactRequest,
    ListArchitectureSymbolsRequest, TypeHierarchyDirection, TypeHierarchyRequest,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub(crate) enum ArchQuery {
    ListSymbols {
        req: ListArchitectureSymbolsRequest,
    },
    GetNode {
        req: GetArchitectureNodeRequest,
    },
    Calls {
        req: CallTraversalRequest,
        direction: CallDirection,
    },
    Impact {
        req: ImpactRequest,
    },
    Types {
        req: TypeHierarchyRequest,
        direction: TypeHierarchyDirection,
    },
}

impl ArchQuery {
    /// The MCP tool name, for the query log.
    pub(crate) fn tool(&self) -> &'static str {
        match self {
            Self::ListSymbols { .. } => "list_architecture_symbols",
            Self::GetNode { .. } => "get_architecture_node",
            Self::Calls {
                direction: CallDirection::Callers,
                ..
            } => "list_callers",
            Self::Calls { .. } => "list_callees",
            Self::Impact { .. } => "get_impact",
            Self::Types {
                direction: TypeHierarchyDirection::Supertypes,
                ..
            } => "list_supertypes",
            Self::Types { .. } => "list_subtypes",
        }
    }

    /// Which pruned model the query reads.
    pub(crate) fn include_private(&self) -> bool {
        match self {
            Self::ListSymbols { req } => req.include_private,
            // Callers/callees and node lookup read the default, exported-only model.
            Self::GetNode { .. } | Self::Calls { .. } => false,
            Self::Impact { req } => req.include_private,
            Self::Types { req, .. } => req.include_private,
        }
    }

    pub(crate) fn answer(&self, model: &ArchModel) -> String {
        match self {
            Self::ListSymbols { req } => crate::mcp::list_symbols_response(model, req),
            Self::GetNode { req } => crate::mcp::node_response(model, req),
            Self::Calls { req, direction } => {
                crate::mcp::call_traversal_response(model, req, *direction)
            }
            Self::Impact { req } => crate::mcp::impact_response(model, req),
            Self::Types { req, direction } => {
                crate::mcp::type_hierarchy_response(model, req, *direction)
            }
        }
    }

    fn batch(&self, cache: &ModelCache, repo_root: &Path) -> Result<String, String> {
        load_cached_model(cache, repo_root, self.include_private())
            .map(|model| self.answer(&model))
            .map_err(|e| format!("error building architecture model: {e}"))
    }
}

fn resident_enabled(repo_root: &Path) -> bool {
    matches!(
        crate::config::find_config(repo_root),
        Ok(Some((config, _))) if config.architecture.resident.incremental
    )
}

/// Answers `query`: from the daemon's resident model when the repo opted in and it can, else
/// from the batch path. Blocking.
pub(crate) fn run(
    cache: &ModelCache,
    repo_root: &Path,
    query: &ArchQuery,
) -> Result<String, String> {
    if !resident_enabled(repo_root) {
        return query.batch(cache, repo_root);
    }
    let resident = |root: &Path, q: &ArchQuery| crate::daemon::query_resident_model(root, q);
    run_opted_in(cache, repo_root, query, &resident, &query_log_path())
}

/// The daemon's answer, or why there is none.
type Resident<'a> = &'a dyn Fn(&Path, &ArchQuery) -> Result<String, String>;

fn run_opted_in(
    cache: &ModelCache,
    repo_root: &Path,
    query: &ArchQuery,
    resident: Resident<'_>,
    log: &Path,
) -> Result<String, String> {
    let start = Instant::now();
    let (answer, fallback) = match resident(repo_root, query) {
        Ok(answer) => (Ok(answer), None),
        Err(reason) => (query.batch(cache, repo_root), Some(reason)),
    };
    let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    append_query(
        log,
        &QueryRecord::new(repo_root, query.tool(), fallback.as_deref(), ms),
    );
    answer
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::arch_resident::{ArchRegistry, Lookup};
    use crate::arch_telemetry::{Markers, read_queries};
    use crate::config::ResidentConfig;
    use crate::test_dir::TestDir;

    fn repo() -> (TestDir, PathBuf) {
        let dir = TestDir::new("kibitzer-arch-query-");
        let root = dir.canonicalize().unwrap().join("repo");
        std::fs::create_dir_all(root.join("a")).unwrap();
        let mut git = crate::git_cmd::git_command(&root);
        assert!(git.args(["init", "-q"]).output().unwrap().status.success());
        std::fs::write(root.join("go.mod"), "module example.com/m\n\ngo 1.21\n").unwrap();
        std::fs::write(
            root.join("a/a.go"),
            "package a\n\ntype Base struct{}\n\ntype T struct{ Base }\n\nfunc Run() { helper() }\n\n\
             func helper() {}\n\nfunc Top() { Run() }\n",
        )
        .unwrap();
        (dir, root)
    }

    fn queries(root: &Path) -> Vec<ArchQuery> {
        let path = root.display().to_string();
        let call = |direction, node: &str| ArchQuery::Calls {
            req: serde_json::from_value(
                serde_json::json!({"path": path, "node": node, "depth": 3}),
            )
            .unwrap(),
            direction,
        };
        let types = |direction, node: &str| ArchQuery::Types {
            req: serde_json::from_value(serde_json::json!({"path": path, "node": node})).unwrap(),
            direction,
        };
        vec![
            ArchQuery::ListSymbols {
                req: serde_json::from_value(serde_json::json!({"path": path})).unwrap(),
            },
            ArchQuery::GetNode {
                req: serde_json::from_value(
                    serde_json::json!({"path": path, "node": "example.com/m/a::helper"}),
                )
                .unwrap(),
            },
            call(CallDirection::Callers, "example.com/m/a::Run"),
            call(CallDirection::Callees, "example.com/m/a::Top"),
            ArchQuery::Impact {
                req: serde_json::from_value(
                    serde_json::json!({"path": path, "node": "example.com/m/a::helper"}),
                )
                .unwrap(),
            },
            ArchQuery::Impact {
                req: serde_json::from_value(serde_json::json!({"path": path, "file": "a/a.go"}))
                    .unwrap(),
            },
            types(TypeHierarchyDirection::Supertypes, "example.com/m/a::T"),
            types(TypeHierarchyDirection::Subtypes, "example.com/m/a::Base"),
        ]
    }

    #[test]
    fn every_query_should_answer_identically_from_resident_and_batch_models() {
        let (dir, root) = repo();
        let registry = Arc::new(ArchRegistry::new(Markers::at(dir.join("m.json"))));
        let config = ResidentConfig {
            incremental: true,
            ..ResidentConfig::default()
        };
        let cache = ModelCache::new();
        for query in queries(&root) {
            // Over the wire, as the daemon receives it.
            let sent = serde_json::to_string(&query).unwrap();
            let received: ArchQuery = serde_json::from_str(&sent).unwrap();
            let resident = loop {
                match registry.lookup(&root, received.include_private(), &config, |m| {
                    received.answer(m)
                }) {
                    Lookup::Answer(answer) => break answer,
                    Lookup::NoAnswerYet => std::thread::sleep(Duration::from_millis(5)),
                    Lookup::Skipped(reason) => panic!("{reason:?}"),
                }
            };
            let batch = query.batch(&cache, &root).unwrap();
            assert!(!batch.contains("\"error\""), "{batch}");
            assert_eq!(resident, batch, "{}", query.tool());
        }
    }

    #[test]
    fn opted_in_queries_should_record_resident_and_fallback() {
        let (dir, root) = repo();
        let log = dir.join("q.jsonl");
        let query = &queries(&root)[2];
        let cache = ModelCache::new();
        let served = |_: &Path, _: &ArchQuery| Ok("served".to_string());
        assert_eq!(
            run_opted_in(&cache, &root, query, &served, &log).unwrap(),
            "served"
        );
        let cold = |_: &Path, _: &ArchQuery| Err("no_answer_yet".to_string());
        let batch = run_opted_in(&cache, &root, query, &cold, &log).unwrap();
        assert!(batch.contains("\"edges\""), "{batch}");
        let records = read_queries(&log);
        let fallbacks: Vec<_> = records.iter().map(|r| r.fallback.as_deref()).collect();
        assert_eq!(fallbacks, [None, Some("no_answer_yet")]);
        assert!(records.iter().all(|r| r.tool == "list_callers"));
    }

    #[test]
    fn a_repo_that_did_not_opt_in_should_use_the_batch_path_only() {
        let (_dir, root) = repo();
        assert!(!resident_enabled(&root));
    }
}
