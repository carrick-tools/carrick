pub mod builder;

use swc_common::{FileName, SourceMap, SourceMapper, Spanned, sync::Lrc};
use swc_ecma_ast::TsTypeAnn;

use crate::{
    app_context::AppContext,
    config::Config,
    findings::{Finding, PackageVersionRef, tier},
    mount_graph::MountGraph,
    operation::{OperationKey, TypeVerdict},
    packages::Packages,
    type_manifest::parse_file_location,
    url_normalizer::UrlNormalizer,
    utils::join_prefix_and_path,
    visitor::{FunctionDefinition, Json, Mount, OwnerType, TypeReference},
};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::LazyLock;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tracing::{debug, warn};

// Regexes are compiled once and reused across every endpoint/type-string pass.
static IMPORT_PATH_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"import\("([^"]+)"\)\.(\w+)"#).unwrap());
static ARRAY_GENERIC_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"Array<([^>]+)>").unwrap());

// Type aliases to reduce complexity
/// A verified (matched) producer endpoint for the report: display label +
/// A verified producer endpoint: a display label + name (`(method, path)` for
/// HTTP, `(KIND, field)` / `(direction, event)` / `("PUBSUB", topic)` for
/// non-HTTP), the producer's provenance so the verified table can mark
/// mock/test handlers (#380), and the aggregated per-endpoint type verdict.
///
/// `type_verdict` is `None` when the matchers build the entry (they run before
/// the compat overlay) and is filled in `get_results` by joining
/// `cross_repo_matches` — see [`ApiAnalyzer::attach_verified_type_verdicts`].
#[derive(Clone, Debug, PartialEq)]
pub struct VerifiedEndpointEntry {
    pub method: String,
    pub path: String,
    pub provenance: crate::operation::EndpointProvenance,
    pub type_verdict: Option<crate::operation::TypeVerdict>,
    /// The endpoint is `Compatible` and at least one of its pairs agreed only
    /// once its handler's return was read with no literal widened
    /// (carrick#1516): the producer's published type is wider than what it
    /// sends.
    pub producer_wider: bool,
    /// The dispatch case this operation is, when it is one of several behind
    /// its route (carrick#831). Part of the row's IDENTITY, not decoration:
    /// without it the nine operations behind one route collapse to one
    /// verified row, and eight operations nothing calls read as consumed
    /// because a ninth was.
    pub dispatch: Option<crate::dispatch::Dispatch>,
}

impl VerifiedEndpointEntry {
    /// Build an entry with no verdict yet — the matcher-time constructor.
    fn new(method: String, path: String, provenance: crate::operation::EndpointProvenance) -> Self {
        Self {
            method,
            path,
            provenance,
            type_verdict: None,
            producer_wider: false,
            dispatch: None,
        }
    }

    /// The same, for one case of a body-dispatching route.
    fn with_dispatch(mut self, dispatch: Option<crate::dispatch::Dispatch>) -> Self {
        self.dispatch = dispatch;
        self
    }
}
/// Result of `analyze_matches_with_mount_graph` and
/// `analyze_exact_key_matches`: `(findings, verified_endpoints,
/// cross_repo_matches)`.
type MatcherOutput = (
    Vec<Finding>,
    Vec<VerifiedEndpointEntry>,
    Vec<CrossRepoMatch>,
);

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum ConflictSeverity {
    Critical, // Major version differences (1.x vs 2.x)
    Warning,  // Minor version differences (1.1.x vs 1.2.x)
    Info,     // Patch version differences (1.1.1 vs 1.1.2)
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct DependencyConflict {
    pub package_name: String,
    pub repos: Vec<RepoPackageInfo>,
    pub severity: ConflictSeverity,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct RepoPackageInfo {
    pub repo_name: String,
    pub version: String,
    /// The specifier as written ([`crate::packages::PackageInfo::spec`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spec: String,
    pub source_path: PathBuf,
}

/// The wire tier of a conflict's severity: `Critical` (a semver major spread)
/// → `major`; `Warning`/`Info` only reach a conflict for pins that didn't
/// parse as comparable semver (see `is_reportable_conflict`), so both map to
/// `unparseable`.
fn conflict_tier_of(severity: &ConflictSeverity) -> &'static str {
    match severity {
        ConflictSeverity::Critical => tier::MAJOR,
        ConflictSeverity::Warning | ConflictSeverity::Info => tier::UNPARSEABLE,
    }
}

/// Project a [`DependencyConflict`] into its wire finding.
fn dependency_conflict_finding(conflict: &DependencyConflict) -> Finding {
    let mut versions: Vec<PackageVersionRef> = conflict
        .repos
        .iter()
        .map(|repo| PackageVersionRef {
            repo: repo.repo_name.clone(),
            version: repo.version.clone(),
            spec: repo.spec.clone(),
            // A blob uploaded before paths were relativized at the
            // source carries the runner checkout here; strip it so the
            // conflict row cites `package.json`, not a runner path.
            source: strip_ci_workspace_prefix(&repo.source_path.display().to_string()).to_string(),
        })
        .collect();
    // The repos arrive in map order, which moves between runs of one scan;
    // the posted row must not (carrick#3103's A/B compares whole results).
    versions
        .sort_by(|a, b| (&a.repo, &a.source, &a.version).cmp(&(&b.repo, &b.source, &b.version)));
    Finding::dependency_conflict(
        conflict.package_name.clone(),
        conflict_tier_of(&conflict.severity),
        versions,
    )
}

/// A structured producer→consumer edge captured at the matching site. This is
/// the load-bearing cross-repo signal the eval scorer reads (contract §2): an
/// endpoint owned by one service identity matched by an outbound call from
/// another, with the type-compatibility verdict for that producer endpoint.
/// Both sides are identified by the `service_name ?? repo_name` id (#368), so
/// in a monorepo the two sides can be different services of ONE git repo and
/// still form a real edge. An HTTP pair whose two ends are one service
/// (`producer_repo == consumer_repo`) is an edge like any other
/// (carrick#1926): a service calling its own route is a consumer of it, and
/// the equal ids are the pair's only mark. The exact-key matcher still drops
/// the same-identity pair for GraphQL, socket and pub/sub.
///
/// `type_compatible == None` is deliberate and load-bearing: it means compat
/// was never evaluated for this edge (e.g. the type sidecar was unavailable, so
/// the check did not run), as distinct from `Some(true)` "evaluated, compatible".
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CrossRepoMatch {
    /// Repo id of the producer endpoint (service_name ?? repo_name).
    pub producer_repo: String,
    /// `OperationKey::canonical()` of the producer endpoint (mount-resolved path).
    pub producer_key: String,
    /// Repo id of the consumer call (service_name ?? repo_name — the SAME
    /// convention as `producer_repo`, so the two sides of an edge join on one
    /// identity; #368).
    pub consumer_repo: String,
    /// `OperationKey::canonical()` of the consumer call (URL-normalized path).
    pub consumer_key: String,
    /// Source location of the consumer call (`"<file>:<line>[:<col>]"`), the join
    /// key that attributes a per-pair compat verdict to THIS consumer rather than
    /// smearing one producer's first verdict across all its consumers (#260). It
    /// shares the consumer manifest entry's source — both derive from the same
    /// call `file_location` — so after `parse_file_location` normalization the
    /// edge and the outcome's consumer location agree on `(path, line)`. Set
    /// for every edge a consumer call backs, HTTP and exact-key protocol edges
    /// alike: both constructors fill it from the call's `file_path`, and the
    /// overlay iterates all of them. `Option` only to leave room for an edge
    /// source with no call.
    pub consumer_location: Option<String>,
    /// Matcher confidence in `[0, 1]`. `1.0` for an exact normalized-key match
    /// (the only kind captured today; there is no finer score yet).
    pub match_score: f64,
    /// `None` = compat NOT evaluated for this edge; `Some(b)` = evaluated.
    pub type_compatible: Option<bool>,
    /// Three-way per-pair verdict, set by `apply_pair_outcomes` from the same
    /// v2 pair outcomes as `type_compatible` but WITHOUT the lossy collapse:
    /// `Unverifiable` stays distinct from "never evaluated" (`None`), which
    /// `type_compatible` cannot express (both map to `None` there). Downstream
    /// "Verified" bucketing reads this so a matched-but-unverifiable pair is
    /// not silently labelled compiler-compared (#260). `None` = not evaluated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_verdict: Option<crate::operation::TypeVerdict>,
    /// `Some(..)` iff `type_compatible == Some(false)`; human-readable reason.
    pub mismatch_reason: Option<String>,
    /// Whether the producer side of this edge is a real route or a mock/test
    /// handler (#380). Carried from the producer endpoint's structural
    /// classification so downstream surfaces can present a mismatch against a
    /// mock with the right amount of trust. When several producers share one
    /// exact key, route-wins (`EndpointProvenance::min`). Orthogonal to
    /// `relationship`: provenance says where the producer-side entry was
    /// written; relationship says what the pair means. A
    /// shared-external-contract edge still carries the producer side's
    /// provenance (a mock call-site is conceivable and the tags compose).
    #[serde(default)]
    pub producer_provenance: crate::operation::EndpointProvenance,
    /// What this pair means, classified by evidence kind
    /// (`carrick_match::classify_relationship`, #379). `ProducerConsumer` is
    /// the ordinary case: the producer side is a route definition. For
    /// `SharedExternalContract` the producer side's evidence was itself a
    /// call site — both sides encode the same externally-served contract, and
    /// the `producer_*`/`consumer_*` field names carry NO role meaning (they
    /// only say which side sat in the endpoint index vs the call index);
    /// renderers must not label either side producer or consumer, and
    /// type-compat verdicts are never overlaid on these edges (they would be
    /// request-vs-request comparisons mislabelled as producer-contract
    /// verdicts).
    pub relationship: carrick_match::MatchRelationship,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ApiEndpointDetails {
    // owner is Option as we store both call ands endpoints in this data structure.
    // It might make sense to split this out into its own type
    pub owner: Option<OwnerType>,
    pub key: OperationKey,
    #[allow(dead_code)]
    pub params: Vec<String>,
    // - For endpoints, `request_body` is what the server expects to receive
    // - For calls, `request_body` is what the client is sending
    // - For endpoints, `response_body` is what the server sends back
    // - For calls, `response_body` is what the client expects to receive
    pub request_body: Option<Json>,
    pub response_body: Option<Json>,
    pub handler_name: Option<String>,
    pub request_type: Option<TypeReference>,
    pub response_type: Option<TypeReference>,
    pub file_path: PathBuf,
    /// Owning repo, stamped during the cross-repo merge from
    /// `CloudRepoData::repo_name`. `None` outside cross-repo mode (single-repo
    /// data is not repo-tagged). Non-HTTP (GraphQL/socket) matching reads this to
    /// attribute a matched producer/consumer pair to its repos for a
    /// `CrossRepoMatch` edge — HTTP ops get repo identity from the repo-tagged
    /// mount graph instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_name: Option<String>,
    /// Owning service (monorepo `serviceName`), stamped during the cross-repo
    /// merge. Preferred over `repo_name` for the edge repo id (matches the
    /// cloud's `service_name ?? repo_name` convention). `None` when no
    /// `serviceName`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_name: Option<String>,
    /// For endpoints: whether the evidence is a real route or a mock/test
    /// handler, classified structurally from the source path at extraction
    /// (#380). For calls the field is meaningless and stays at its `Route`
    /// default. `default` so index blobs written before the field existed
    /// deserialize as `Route`.
    #[serde(default)]
    pub provenance: crate::operation::EndpointProvenance,
    /// Which layer stated this operation, and for a deterministic row which
    /// pass (carrick#660). Projected from the mount-graph row this operation
    /// was built from, so the index can say whether a row is a fact the source
    /// states outright or the model's own reading of the file.
    ///
    /// `None` on an operation that does not come from the HTTP emit/join phase
    /// (GraphQL, socket and pub/sub ops are indexed by their own extractions)
    /// and on every blob written before the field existed, except the model's
    /// own pub/sub rows, which say `model` (carrick#1626). Absence reads as
    /// "not stated by this scan", never as "the model said it". Nothing in
    /// matching or type compatibility reads it; the findings fold does
    /// ([`crate::findings::EdgeSource::fold`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_source: Option<crate::agents::file_analyzer_agent::ResolutionSource>,
    /// For endpoints: whether the module serving the route also renders a
    /// view (it exports a handler and a default export). Read off the export
    /// list by the file-based route pass (carrick#704); `false` for every
    /// other producer and meaningless for calls. `default` so an index blob
    /// written before the field existed deserializes. Skipped on the wire when
    /// false, like the `resolution_source` line above: it is a marker on a
    /// minority of rows, not a field every row carries.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view_module: bool,
    /// The dispatch case this operation is (carrick#831). On an ENDPOINT
    /// entry: the request field the handler switches on and the literal this
    /// case answers. On a CALL entry: the literal that call sends for it.
    /// `None` on both sides is a plain route, which is nearly every row.
    ///
    /// This is the one field on this struct that is part of the operation's
    /// IDENTITY: `POST /types/check-or-upload {action=upload-logs}` and
    /// `{action=search-by-intent}` are two operations with two request
    /// contracts, and a bookkeeping map keyed on method and path alone folds
    /// them into one. Carried from the mount-graph row, projected to the
    /// index, and read by matching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispatch: Option<crate::dispatch::Dispatch>,
    /// The procedure this row is, when it is a procedure of an RPC router
    /// (tRPC and similar): its key path and the router that declares it
    /// (the router is named by
    /// [`crate::request_summary::decided_sites::router_holder`]). It is the
    /// row's IDENTITY where present: the base, the mount and the method are
    /// transport. `None` on every row that is not a procedure, which is
    /// nearly every row. Same pattern as `dispatch`: `default`, skipped when
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub procedure: Option<carrick_match::ProcedureKey>,
    /// On a GraphQL CALL entry: which schema identity the document it was
    /// parsed from is bound to (carrick#1134). `served` when a schema a
    /// service in this repository serves holds the document's fields, so an
    /// operation no producer has is a real missing operation; `no_local_schema`
    /// when no schema this repository holds has any of them, so the server may
    /// be a repository the project does not index. Documents bound to an
    /// external schema, or unresolved, are not call entries at all.
    ///
    /// `None` on every other entry (HTTP, socket, pub/sub, endpoints) and on
    /// every blob written before the field existed. Nothing in the scanner's
    /// own matching reads it; the cloud grades an unmatched GraphQL call by it
    /// (cloud#946). Wire path: `calls[].schema_binding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_binding: Option<crate::graphql::SchemaBinding>,
    /// On a GraphQL CALL entry bound to a served schema: the fields its
    /// operation selects under this row's field that the schema does not
    /// declare, the schema file, and why that file may not be the whole schema
    /// served, when it may not ([`crate::graphql_selection`]). A server rejects
    /// such an operation whatever either side's types say, so the pair's
    /// response verdict reads it ([`Analyzer::set_pair_outcomes`]).
    ///
    /// `None` on every other entry and whenever every selected field is
    /// declared, which is nearly every row. Wire path:
    /// `calls[].undeclared_selection`, omitted when `None`.
    #[serde(
        default,
        skip_serializing_if = "crate::graphql_selection::states_nothing"
    )]
    pub undeclared_selection: Option<crate::graphql_selection::UndeclaredSelection>,
    /// Where the handler function sits in `file_path`'s file, 1-based and
    /// inclusive (cloud#948). Carried from the mount-graph row an HTTP endpoint
    /// is projected from; `None` on calls, on non-HTTP operations, on a handler
    /// the scan could not place, and on rows written before the field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler_span: Option<crate::mount_graph::HandlerSpan>,
    /// The file `handler_span` is in when it is not `file_path`'s file
    /// (carrick#4244); carried from the mount-graph row like `handler_span`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler_file: Option<String>,
    /// Where `carrick.json` declares this operation, `carrick.json:<line>`;
    /// set only on a row a written (not generated) `operations` block produced
    /// from a tracked `carrick.json`. Retention only: matching never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_at: Option<String>,
    /// On a pub/sub or socket row stated through verified library claims
    /// (`resolution_source: library_claim`, carrick#1662): where its name
    /// means something. `global` pairs across services, any other scope
    /// only within its own service; two namespaces never pair
    /// ([`carrick_match::names_pair`]). The operation key keeps the literal
    /// name. `None` on every other row and on every blob written before the
    /// field (contract carrick#1564, section 4). Read as leniently as the
    /// cloud's `readNameScope` ([`read_name_scope`]): a peer row's
    /// malformed scope never fails the blob it arrives in.
    #[serde(
        default,
        deserialize_with = "read_name_scope",
        skip_serializing_if = "Option::is_none"
    )]
    pub name_scope: Option<carrick_match::NameScope>,
    /// The claim ids such a row rests on, every maker of a set included
    /// (carrick#1662). Empty, and skipped on the wire, on every other row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub library_semantics: Vec<String>,
    /// What the site questions said about this row (carrick#2439): on a row
    /// an answer stated (`resolution_source: model`), the answer; on a reader
    /// row an answer below the fold band disagreed with, that answer as
    /// `alternative`. `None` on every other row and on every service the site
    /// pass never read ([`crate::site_rows`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inference: Option<crate::site_rows::Inference>,
    /// On a row a kept house claim stated ([`crate::house_claims`]): the
    /// wrapper it was read from and how its base was read. Such a row is
    /// `model` and never the per-file reader's. Absent on every other row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<crate::house_claims::ClaimMark>,
}

/// Every optional field absent, every flag off. `key` and `file_path` have no
/// honest default, so this fills them with placeholders: a literal sets them
/// and takes the rest from here with `..Default::default()`, which keeps a
/// field added later from breaking it.
impl Default for ApiEndpointDetails {
    fn default() -> Self {
        Self {
            owner: None,
            key: OperationKey::Http {
                method: String::new(),
                path: String::new(),
            },
            params: Vec::new(),
            request_body: None,
            response_body: None,
            handler_name: None,
            request_type: None,
            response_type: None,
            file_path: PathBuf::new(),
            repo_name: None,
            service_name: None,
            provenance: crate::operation::EndpointProvenance::default(),
            resolution_source: None,
            view_module: false,
            dispatch: None,
            procedure: None,
            schema_binding: None,
            undeclared_selection: None,
            handler_span: None,
            handler_file: None,
            declared_at: None,
            name_scope: None,
            library_semantics: Vec::new(),
            inference: None,
            claim: None,
        }
    }
}

/// `name_scope` off a row, read exactly as the cloud's `readNameScope`
/// (carrick-cloud `lambdas/mcp-server/src/utils/name-scope.ts`) reads it: an
/// object with a non-empty string `scope` is a scope, and its `namespace` is
/// the string it holds or `None`; anything else states no scope. A scope
/// this build has no word for is kept, and restricts like `service`
/// ([`carrick_match::NameScope::crosses_services`]). Never an error, so one
/// malformed row from a peer cannot fail the fetch it arrives in.
fn read_name_scope<'de, D>(deserializer: D) -> Result<Option<carrick_match::NameScope>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    let raw = serde_json::Value::deserialize(deserializer)?;
    let serde_json::Value::Object(fields) = raw else {
        return Ok(None);
    };
    let Some(scope) = fields
        .get("scope")
        .and_then(serde_json::Value::as_str)
        .filter(|scope| !scope.is_empty())
    else {
        return Ok(None);
    };
    Ok(Some(carrick_match::NameScope {
        scope: scope.to_string(),
        namespace: fields
            .get("namespace")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
    }))
}

/// A GraphQL, socket or pub/sub key in the forms the pairing pool reads
/// (carrick#3496): protocol label, name and direction, as
/// [`carrick_match::Producer`] documents them. An HTTP key has no exact key
/// and projects to `None`s; it pairs through the mount graph's pool.
pub(crate) fn exact_key_fields(key: &OperationKey) -> (String, Option<String>, Option<String>) {
    match key {
        OperationKey::Http { .. } => ("http".to_string(), None, None),
        OperationKey::Graphql { kind, field } => (
            "graphql".to_string(),
            Some(format!("{}|{}", kind.as_str(), field)),
            None,
        ),
        OperationKey::Socket { event, direction } => (
            "socket".to_string(),
            Some(event.clone()),
            Some(
                match direction {
                    crate::operation::SocketDirection::ClientToServer => "client_to_server",
                    crate::operation::SocketDirection::ServerToClient => "server_to_client",
                    crate::operation::SocketDirection::Unknown => "unknown",
                }
                .to_string(),
            ),
        ),
        OperationKey::Pubsub { topic } => ("pubsub".to_string(), Some(topic.clone()), None),
    }
}

impl ApiEndpointDetails {
    /// The service this row belongs to, `service_name ?? repo_name`, as the
    /// cross-repo merge stamps it and the cloud reads it. `None` outside
    /// cross-repo mode, where every row is the one scanned service's.
    fn service_id(&self) -> Option<&str> {
        self.service_name.as_deref().or(self.repo_name.as_deref())
    }

    /// This row as one side of a name-scope check
    /// ([`carrick_match::names_pair`]) for a verdict join. An unattributed
    /// row reads as the empty service, so two of them are one service, as
    /// they are in a single-service run.
    fn scoped(&self) -> carrick_match::ScopedRow<'_> {
        carrick_match::ScopedRow {
            service: self.service_id().unwrap_or_default(),
            name_scope: self.name_scope.as_ref(),
        }
    }

    /// This producer row as a pairing-pool producer. An unattributed row
    /// reads as the empty service, so two of them are one service, as they
    /// are in a single-service run.
    fn exact_key_producer(&self) -> carrick_match::Producer {
        let (protocol, name, direction) = exact_key_fields(&self.key);
        carrick_match::Producer {
            service: self.service_id().unwrap_or_default().to_string(),
            protocol,
            name,
            direction,
            name_scope: self.name_scope.clone(),
            ..Default::default()
        }
    }

    /// This call row as a pairing-pool call, attributed as
    /// [`Self::exact_key_producer`] attributes a producer.
    fn exact_key_call(&self) -> carrick_match::Call {
        let (protocol, name, direction) = exact_key_fields(&self.key);
        carrick_match::Call {
            service: self.service_id().unwrap_or_default().to_string(),
            protocol,
            name,
            direction,
            name_scope: self.name_scope.clone(),
            ..Default::default()
        }
    }
}

pub struct ApiAnalysisResult {
    pub endpoints: Vec<ApiEndpointDetails>,
    pub calls: Vec<ApiEndpointDetails>,
    /// Typed findings, in the wire shape the PR-result payload sends and the
    /// formatter renders (type/method mismatches, missing/orphaned endpoints,
    /// env-var calls, dependency conflicts).
    pub findings: Vec<Finding>,
    /// The structured dependency conflicts behind the `dependency_conflict`
    /// findings, kept alongside because the eval contract (§4) scores the full
    /// Critical/Warning/Info severity, which the wire tier collapses to
    /// major/unparseable.
    pub dependency_conflicts: Vec<DependencyConflict>,
    /// Endpoints that were successfully matched by at least one consumer
    /// call, with their method + canonical path + producer provenance (real
    /// route vs mock/test handler). Surfaced so users see what *worked* in
    /// the PR comment, not just what's broken — clean runs otherwise produce
    /// no positive signal.
    pub verified_endpoints: Vec<VerifiedEndpointEntry>,
    /// SDK-mediated consumer edges for this run (carrick#466). Not produced by
    /// the analyzer — the join needs the peer blobs, which the analyzer does
    /// not keep — so the engine fills these in from
    /// [`crate::sdk_edges::join`] before the report is rendered. Empty
    /// everywhere else.
    pub sdk_edges: Vec<crate::cloud_storage::SdkEdge>,
    /// Why the remaining SDK calls produced no edge, aggregated per package
    /// and reason. Filled in alongside `sdk_edges`.
    pub sdk_unresolved: Vec<crate::cloud_storage::SdkUnresolved>,
    /// Source files this scan could not read (carrick#3748), from the run's
    /// one unread list (`scan_health`). Not produced by the analyzer: the
    /// engine fills it before the report is rendered, so the result block
    /// never says every call matches while a file went unread. Empty
    /// everywhere else.
    pub unread_files: Vec<crate::findings::FileNotRead>,
    /// GraphQL libraries detected across all scanned repos (subset of
    /// `detected_data_fetchers`). When libraries are present but no
    /// operations were extracted, the formatter suggests committing an
    /// emitted schema (code-first schemas and Relay artifacts are not
    /// statically extractable).
    pub detected_graphql_libraries: Vec<String>,
    /// Whether any GraphQL operations (schema fields or documents) made it
    /// into the index. Gates the "no GraphQL extracted" banner.
    pub graphql_operations_indexed: bool,
    /// Structured producer→consumer edges captured at the matching site, with
    /// per-edge type-compat verdicts. Populated by `get_results`; consumed by
    /// the eval projection (it has no effect on the human Markdown report).
    pub cross_repo_matches: Vec<CrossRepoMatch>,
    /// Every consumer call this run holds that no producer answers, keyed as
    /// [`Analyzer::build_cross_repo_match`] keys a matched call's side, so a
    /// PR run can tell which of them lost a pairing main had (carrick#3092).
    /// Scan-local: never uploaded. A protocol with no producer at all still
    /// lists its calls here, though it reports no `missing_endpoint`.
    pub unpaired_calls: Vec<crate::pr_baseline::UnpairedCall>,
    /// Every GraphQL, socket and pub/sub producer row no call reaches, one
    /// per row (carrick#3092). An HTTP route is not listed: a removed HTTP
    /// caller is never a break.
    pub unpaired_producers: Vec<crate::pr_baseline::UnpairedReceiver>,
}

/// The delta identities of the routes that hold a call open (its winners, or
/// the routed producers that agreed on a literal when it has none): what the
/// lost-pairing marking compares with the operations the PR added
/// (carrick#4277).
fn held_by_routes(
    pairing: &carrick_match::Pairing,
    endpoints: &[crate::mount_graph::ResolvedEndpoint],
) -> Vec<String> {
    let producers: Vec<usize> = if pairing.winners.is_empty() {
        pairing
            .routed
            .iter()
            .filter(|routed| routed.agreement > 0)
            .map(|routed| routed.producer)
            .collect()
    } else {
        pairing.winners.iter().map(|w| w.producer).collect()
    };
    producers
        .into_iter()
        .map(|index| {
            let endpoint = &endpoints[index];
            OperationKey::http(
                &endpoint.method,
                carrick_match::route_identity(&endpoint.full_path),
            )
            .canonical()
        })
        .collect()
}

/// The file of a call or registration location, as a lost pairing compares
/// it on both sides (carrick#3092): the runner checkout and the line dropped,
/// so a call that moved within its file is the same call.
pub(crate) fn location_file(location: &str) -> String {
    parse_file_location(strip_ci_workspace_prefix(location)).0
}

/// Return the subset of `data_fetchers` that are GraphQL libraries.
/// Comparison is case-insensitive to handle package-name casing variations.
pub fn filter_graphql_libraries(data_fetchers: &[String]) -> Vec<String> {
    // Known GraphQL client/server libraries per framework-coverage.md §4.3.
    // Match against the lowercased package name — substring or equality.
    data_fetchers
        .iter()
        .filter(|name| {
            let lower = name.to_lowercase();
            lower == "graphql"
                || lower == "graphql-request"
                || lower == "graphql-tag"
                || lower == "relay-runtime"
                || lower.starts_with("@apollo/")
                || lower.starts_with("@urql/")
                || lower == "urql"
                || lower == "apollo-client"
                || lower == "apollo-server"
        })
        .cloned()
        .collect()
}

/// Recover the verdict-join `(pseudo-method, identity)` from a canonical
/// producer key, for the protocols the type-compat check evaluates
/// (HTTP + socket + graphql + pub/sub). The v2 checker builds each
/// [`PairCheckOutcome`]'s `pseudo_method`/`identity` from the same canonical
/// key material, so the two sides agree by construction:
///
/// - HTTP (`"http|METHOD|path"`) → `("METHOD", "path")`, the HTTP join key.
/// - Socket (`"socket|DIRECTION|event"`) → `("SOCKET", "DIRECTION|event")`.
/// - GraphQL (`"graphql|KIND|field"`) → `("GRAPHQL", "KIND|field")`. The
///   `KIND` (`query`/`mutation`/`subscription`) stays lowercase here AND in
///   the outcome identity, so the two sides agree without any case folding.
/// - Pub/Sub (`"pubsub|topic"`) → `("PUBSUB", "topic")`. Unlike the other three
///   this canonical is 2-segment (topic-only; the broker is not part of
///   identity), so the third `splitn(3, '|')` field is `None`. (A topic
///   literally containing `|` would mis-split, but both sides split identically
///   so the exact-topic match still holds; topics with `|` are pathological and
///   left unguarded.)
///
/// Returns `None` for any other protocol: the check produced no verdict for it,
/// so its edge stays `None` rather than fabricating one.
fn parse_producer_key(key: &str) -> Option<(String, String)> {
    let mut parts = key.splitn(3, '|');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("http"), Some(method), Some(path)) if !method.is_empty() && !path.is_empty() => {
            Some((method.to_uppercase(), path.to_string()))
        }
        (Some("socket"), Some(direction), Some(event))
            if !direction.is_empty() && !event.is_empty() =>
        {
            Some(("SOCKET".to_string(), format!("{}|{}", direction, event)))
        }
        (Some("graphql"), Some(kind), Some(field)) if !kind.is_empty() && !field.is_empty() => {
            Some(("GRAPHQL".to_string(), format!("{}|{}", kind, field)))
        }
        (Some("pubsub"), Some(topic), None) if !topic.is_empty() => {
            Some(("PUBSUB".to_string(), topic.to_string()))
        }
        _ => None,
    }
}

/// The exact-key protocol a [`PairCheckOutcome`]'s pseudo-method names, the
/// inverse of the pseudo-methods [`parse_producer_key`] writes; `None` for an
/// HTTP verb.
fn exact_key_protocol(pseudo_method: &str) -> Option<crate::operation::Protocol> {
    use crate::operation::Protocol;
    match pseudo_method {
        "SOCKET" => Some(Protocol::Websocket),
        "GRAPHQL" => Some(Protocol::Graphql),
        "PUBSUB" => Some(Protocol::Pubsub),
        _ => None,
    }
}

/// The display `(method_or_label, path_or_name)` of a pair outcome's join form
/// (`pseudo_method`, `identity`), the labels every other finding carries
/// (carrick#3090): `("GRAPHQL", "query|order")` -> `("QUERY", "order")`,
/// `("SOCKET", "CLIENT->SERVER|order:update")` -> `("CLIENT->SERVER",
/// "order:update")`. An HTTP verb and a pub/sub topic are already display
/// form and pass through.
fn display_labels_for_pseudo(pseudo_method: &str, identity: &str) -> (String, String) {
    let canonical = match pseudo_method {
        "GRAPHQL" => format!("graphql|{identity}"),
        "SOCKET" => format!("socket|{identity}"),
        "PUBSUB" => format!("pubsub|{identity}"),
        _ => return (pseudo_method.to_string(), identity.to_string()),
    };
    producer_display_from_canonical(&canonical)
        .unwrap_or_else(|| (pseudo_method.to_string(), identity.to_string()))
}

/// A consumer row as a verdict names it (carrick#1626): its protocol, its
/// service (`service_name ?? repo_name`), its operation's join identity, and
/// its call site. Two rows on one line are told apart by protocol (an HTTP
/// request and a publish) and, for the exact-key protocols, by service (two
/// repos with the same repo-relative file) and operation (two publishes). An
/// HTTP row's service and identity are empty: it is keyed by its call site
/// alone, as before.
type ConsumerRowKey = (crate::operation::Protocol, String, String, String, u32);

/// What a verdict's fold reads off its consumer row: the source that stated
/// it, and the scope its name states, which decides the producer rows it
/// pairs with (carrick#1663). Two rows on one line with one key and two
/// namespaces share a [`ConsumerRowKey`], and the verdict cannot say which
/// it is about; the last one read wins.
#[derive(Clone, Copy)]
struct ConsumerRow<'a> {
    source: Option<crate::agents::file_analyzer_agent::ResolutionSource>,
    name_scope: Option<&'a carrick_match::NameScope>,
}

/// Read each GraphQL consumer row's undeclared selection
/// ([`ApiEndpointDetails::undeclared_selection`]) onto its response pair.
///
/// A server validates an operation against its schema before it runs it, so
/// a selected field the schema does not declare fails the whole operation
/// whatever the type check read: a resolver's record can still hold the
/// field (carrick#1875), and a generated client type marks it optional, so
/// the check reads such a pair compatible.
///
/// - When the scan holds the whole schema served, the pair is incompatible,
///   stated as a fact (`resolved`), with the fields as its diagnostic.
/// - When it may not, the reading is a doubt: a compatible pair becomes
///   unverifiable with the doubt as its reason. An incompatible or
///   unverifiable pair keeps the check's own answer.
/// - A selected field the PR retypes in a printed schema it serves
///   ([`crate::graphql_selection::SelectedTypes::retyped`]) makes the pair
///   incompatible, stated as a fact.
///
/// A same-service pair is left as the check left it (carrick#2053). An
/// outcome this changes is never settled from a stored copy
/// (`judged: false`): the selection is read from the rows on every run.
fn read_undeclared_selections(calls: &[ApiEndpointDetails], outcomes: &mut [PairCheckOutcome]) {
    use crate::operation::Protocol;
    use crate::services::type_sidecar::VerdictBucket;
    let rows: HashMap<ConsumerRowKey, &crate::graphql_selection::UndeclaredSelection> = calls
        .iter()
        .filter_map(|call| {
            let selection = call.undeclared_selection.as_ref()?;
            if call.key.protocol() != Protocol::Graphql {
                return None;
            }
            let service = call.service_id()?;
            let (_, identity) = parse_producer_key(&call.key.canonical())?;
            let (file, line) = consumer_identity(&call.file_path.display().to_string());
            Some((
                (
                    Protocol::Graphql,
                    service.to_string(),
                    carrick_match::route_identity(&identity),
                    file,
                    line,
                ),
                selection,
            ))
        })
        .collect();
    if rows.is_empty() {
        return;
    }
    for outcome in outcomes.iter_mut() {
        if outcome.type_kind != crate::cloud_storage::ManifestTypeKind::Response
            || exact_key_protocol(&outcome.pseudo_method) != Some(Protocol::Graphql)
            || outcome.producer_service == outcome.consumer_service
        {
            continue;
        }
        let key: ConsumerRowKey = (
            Protocol::Graphql,
            outcome.consumer_service.clone(),
            carrick_match::route_identity(&outcome.identity),
            outcome.consumer_file.clone(),
            outcome.consumer_line.max(1),
        );
        let Some(selection) = rows.get(&key) else {
            continue;
        };
        match selection.partial {
            // A field the PR retypes in the schema it serves is a break, and
            // stronger than any doubt about an undeclared one.
            _ if !selection.types.retyped.is_empty() => {
                outcome.bucket = VerdictBucket::Incompatible;
                outcome.resolved = true;
                outcome.unresolved_reason = None;
                outcome.diagnostic = Some(selection.retyped_sentence());
                outcome.decided_by_pr_diff = selection.decided_by_pr_diff();
            }
            // A row that holds only the types read from the head schema.
            _ if selection.fields.is_empty() => continue,
            None => {
                outcome.bucket = VerdictBucket::Incompatible;
                outcome.resolved = true;
                outcome.unresolved_reason = None;
                outcome.diagnostic = Some(selection.break_sentence());
                outcome.decided_by_pr_diff = selection.decided_by_pr_diff();
            }
            Some(partial) if outcome.bucket == VerdictBucket::Compatible => {
                outcome.bucket = VerdictBucket::Unverifiable;
                outcome.resolved = false;
                outcome.unresolved_reason = Some(selection.doubt_sentence(partial));
                outcome.diagnostic = None;
            }
            Some(_) => continue,
        }
        outcome.gate = None;
        outcome.notes.clear();
        outcome.consumer_reads.clear();
        outcome.left_to_consumer = false;
        outcome.judged = false;
    }
}

/// Reconstruct a verified endpoint's DISPLAY `(method_or_label, path_or_name)`
/// from a canonical `OperationKey` string, matching [`OperationKey::display_labels`]
/// byte-for-byte so a cross-repo edge joins to its verified row by plain string
/// equality — no path normalization, because a verified entry and the edges
/// pointing at it are both built from the SAME producer key/endpoint (the HTTP
/// matcher stamps `OperationKey::http(method, full_path).canonical()` on the
/// edge and the same `(method, full_path)` on the verified row; the exact-key
/// matcher shares one key across both sides), so their canonical strings are
/// already identical.
///
/// This differs from [`parse_producer_key`] (the verdict-JOIN key, which
/// pseudo-normalizes: `("GRAPHQL", "query|field")`, `("SOCKET", "dir|event")`);
/// here we produce the human display form (`("QUERY", "field")`,
/// `("dir", "event")`) instead. Returns `None` for any unrecognized key.
fn producer_display_from_canonical(key: &str) -> Option<(String, String)> {
    OperationKey::from_canonical(key).map(|key| key.display_labels())
}

/// Canonicalize a consumer source location (`"<file>:<line>[:<col>]"`) to the
/// `(path, line)` pair that joins a `CrossRepoMatch` edge to its per-pair
/// verdict (#260). Both sides feed the same `call.file_location` here: the
/// edge stores it verbatim (`path:line:col`), while the outcome carries the
/// manifest entry's `consumer_file`/`consumer_line`. Reducing both through
/// `parse_file_location` strips the divergent column/format suffix so the
/// verdict for one consumer can no longer smear onto another consumer of the
/// same producer endpoint.
fn consumer_identity(location: &str) -> (String, u32) {
    parse_file_location(location)
}

/// How far the type layer got on one pair, read off the outcome's own
/// `resolved` flag (carrick#734, cloud#599).
///
/// NOT the bucket. `Compatible` means the probe raised no assignment
/// diagnostic, and the probe gates are whole-type only: a producer carrying
/// `any` three members down clears every one of them and then reads compatible
/// against any counterparty shape at all. Calling that `Resolved` tells a
/// reader a comparison happened when none did. `resolved` (carrick#730) is
/// true only when a deep walk over both sides, run in the assembled workspace
/// after the pinned externals installed, found no `any`/`unknown` at any
/// depth — so it is the only field that answers this question. The one
/// exception is a request pair whose sides carry the decided root reason
/// `no_request_body` (carrick#2674): a top type there is a reading, not a gap,
/// and the pair is stored resolved.
///
/// A verdict that exists but is not resolved is `Unresolved`: it was
/// attempted and could not be reached. `NotChecked` is for a finding no
/// verdict bears on at all, and is set where such a finding is built, not
/// here.
fn verdict_state_for(outcome: &PairCheckOutcome) -> crate::findings::VerdictState {
    if outcome.resolved {
        crate::findings::VerdictState::Resolved
    } else {
        crate::findings::VerdictState::Unresolved
    }
}

/// Strip the GitHub Actions checkout prefix (`/home/runner/work/<repo>/<repo>/`)
/// from a stored location so PR-comment rows cite `server.ts:66`, not the
/// runner's absolute workspace path (#337). Anything else (local absolute
/// paths, already-relative paths) passes through unchanged.
///
/// READ-SIDE GUARD ONLY, for blobs uploaded before the scanner relativized
/// paths at the source (`engine::relativize_cloud_paths`). Fresh scans arrive
/// here already relative, so this is a no-op on them; it stays because the
/// index still holds older blobs, and a peer repo may not have re-scanned yet.
/// Never the fix for a new path field: match the repo root structurally at the
/// projection boundary instead — this pattern only knows GitHub-hosted runners.
///
/// Apply it where a stored location is RENDERED. Not where one is JOINED: the
/// compat-verdict join pairs a call's location against the manifest's
/// `consumer_file`, and stripping one side only would break the join.
/// What one side of a type-mismatch finding can be labelled with: its anchor
/// symbol, its expanded type text, and the display name its alias falls back
/// to.
struct SideLabel {
    symbol: Option<String>,
    text: Option<String>,
    display: String,
}

/// The producer and consumer labels a type-mismatch finding prints.
///
/// Each side prints its anchor symbol, else its expanded text, else its
/// display name. When both sides would print the same symbol, the name says
/// nothing about the difference (two repos that each declare `type Widget`
/// with different shapes would read `Widget` against `Widget`), so each side
/// prints its type text instead (carrick#2148).
fn mismatch_type_labels(producer: SideLabel, consumer: SideLabel) -> (String, String) {
    let same_name = producer.symbol.is_some() && producer.symbol == consumer.symbol;
    let label = |side: SideLabel| -> String {
        let symbol = if same_name { None } else { side.symbol };
        symbol.or(side.text).unwrap_or(side.display)
    };
    (label(producer), label(consumer))
}

pub(crate) fn strip_ci_workspace_prefix(location: &str) -> &str {
    location
        .strip_prefix("/home/runner/work/")
        .and_then(|rest| rest.split_once('/'))
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(_, rest)| rest)
        .filter(|rest| !rest.is_empty())
        .unwrap_or(location)
}

/// The spelling a pairing key stores a path in: [`carrick_match::route_identity`]
/// with every parameter token written `:param`, so keys already stored
/// (`/orders/:param`) keep reading the same. Identity JOINS call
/// `route_identity` directly (carrick#3496 R8); only a stored key goes through
/// this.
fn pairing_key_path(path: &str) -> String {
    carrick_match::route_identity(path)
        .split('/')
        .map(|seg| {
            if seg == ":" || seg == ":?" {
                ":param"
            } else {
                seg
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Map the structured v2 pair outcomes onto each cross-repo edge's
/// `type_compatible`, keyed per consumer (#260) and param-name-agnostic on
/// the path ([`carrick_match::route_identity`]). Pure over `(outcomes, matches)` so
/// the verdict join is unit-testable without running the checker.
///
/// Verdict precedence per edge key (multiple type_kinds collapse):
/// incompatible > unverifiable/gate-caught > compatible. An edge whose key
/// produced NO pair outcome stays `None` — compat was never evaluated for
/// it, and the old optimistic `Some(true)` default is gone: `Some(true)` now
/// requires an explicit compatible verdict.
/// The per-pair verdict key: producer `(METHOD, normalized identity)` plus the
/// consumer call-site identity `(file, line)`.
type VerdictKey = (String, String, (String, u32));

/// The consumer row an outcome's verdict was reached at, if the graph holds
/// one. The edge is the producer rows plus that one consumer call. The key is
/// the stored (unstripped) location, matching how the data calls are keyed;
/// `apply_pair_outcomes` reads a zero line as line 1, so this does too. It
/// names the protocol and, for an exact-key protocol, the consumer service and
/// the operation, so a row on the same line of another protocol, topic or repo
/// is never the one read (carrick#1626).
fn consumer_row_of<'a>(
    outcome: &PairCheckOutcome,
    rows: &HashMap<ConsumerRowKey, ConsumerRow<'a>>,
) -> Option<ConsumerRow<'a>> {
    let key: ConsumerRowKey = match exact_key_protocol(&outcome.pseudo_method) {
        Some(protocol) => (
            protocol,
            outcome.consumer_service.clone(),
            carrick_match::route_identity(&outcome.identity),
            outcome.consumer_file.clone(),
            outcome.consumer_line.max(1),
        ),
        None => (
            crate::operation::Protocol::Http,
            String::new(),
            String::new(),
            outcome.consumer_file.clone(),
            outcome.consumer_line.max(1),
        ),
    };
    rows.get(&key).copied()
}

/// The key an OUTCOME is filed under.
fn verdict_key_of_outcome(outcome: &PairCheckOutcome) -> VerdictKey {
    (
        outcome.pseudo_method.clone(),
        carrick_match::route_identity(&outcome.identity),
        (
            outcome.consumer_file.clone(),
            if outcome.consumer_line == 0 {
                1
            } else {
                outcome.consumer_line
            },
        ),
    )
}

/// The same key recovered from an EDGE, or `None` when the edge cannot carry a
/// verdict at all: a shared-external-contract pair (both sides are call sites),
/// a producer key from a protocol the check never ran on, or an edge with no
/// consumer location to attribute a verdict to.
///
/// One definition, so the verdict overlay and every later reader of a pair's
/// resolution join identically. Two spellings of this key would silently
/// disagree on exactly the parameterized routes the normalization exists for.
fn verdict_key_of_edge(edge: &CrossRepoMatch) -> Option<VerdictKey> {
    if edge.relationship != carrick_match::MatchRelationship::ProducerConsumer {
        return None;
    }
    let (method, path) = parse_producer_key(&edge.producer_key)?;
    let consumer = consumer_identity(edge.consumer_location.as_deref()?);
    Some((method, carrick_match::route_identity(&path), consumer))
}

/// The `TypeVerdict` a check bucket states. One definition, so the per-edge
/// overlay and the per-direction store can never disagree about what a bucket
/// means.
fn verdict_of_bucket(bucket: crate::services::type_sidecar::VerdictBucket) -> TypeVerdict {
    use crate::services::type_sidecar::VerdictBucket;
    match bucket {
        VerdictBucket::Incompatible => TypeVerdict::Incompatible,
        // A gate that caught a baked `any` is the check reaching the pair and
        // being unable to verify it, which is the third state, not silence.
        VerdictBucket::Unverifiable | VerdictBucket::GateCaughtBakedAny => {
            TypeVerdict::Unverifiable
        }
        // The values the producer sends fit the consumer; only its published
        // type is wider (carrick#1516). Compatible, with the class carried
        // beside it (`PairDirectionOutcome::producer_wider`).
        VerdictBucket::Compatible | VerdictBucket::ProducerWider => TypeVerdict::Compatible,
    }
}

/// One DIRECTION of one pair's check: what the probe returned, and whether it
/// returned it over two known types (carrick#730/#734/#822).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairDirectionOutcome {
    /// The three-way answer for this direction alone.
    pub verdict: TypeVerdict,
    /// The mismatch diagnostic, present iff `verdict == Incompatible`.
    pub reason: Option<String>,
    /// True only when the check's deep walk found no `any`/`unknown` on either
    /// side of THIS direction, so a comparison really happened between two
    /// known shapes.
    pub resolved: bool,
    /// Which side, and where in it, left this direction unresolved. `None`
    /// exactly when `resolved`.
    pub unresolved_reason: Option<String>,
    /// Observations about THIS direction's comparison that are neither the
    /// verdict nor an unresolution (carrick#1341). Empty on a direction with
    /// nothing to add; never a substitute for `reason`.
    pub notes: Vec<String>,
    /// A pair on this direction agreed only once the producer's handler
    /// return was read with no literal widened (carrick#1516). Set only on a
    /// `Compatible` direction.
    pub producer_wider: bool,
    /// What a kept pair-judge answer said of THIS direction and did to it
    /// (contract F-V). `None` unless every outcome publishing the
    /// direction's verdict carries an answer, so a compiler finding is never
    /// stated as a model's.
    pub model: Option<crate::engine::type_compat_v2::pair_judge::ModelVerdict>,
}

/// Both directions of one edge's check. Either may be absent: the check files
/// an outcome per `(pair, type_kind)`, and a pair with no request type on one
/// side produces no request outcome at all — which is not a verdict.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EdgeDirections {
    pub request: Option<PairDirectionOutcome>,
    pub response: Option<PairDirectionOutcome>,
    /// Which layer the rows behind this edge's pairing come from, the same
    /// fold its `type_mismatch` finding carries (plan B1, cloud#1421). `None`
    /// when unstated, and on directions built without an analyzer.
    pub edge_source: Option<crate::findings::EdgeSource>,
}

impl EdgeDirections {
    /// Whether the check filed anything at all for this edge.
    pub fn is_empty(&self) -> bool {
        self.request.is_none() && self.response.is_none()
    }

    /// Whether the check compared two known types on every direction it filed
    /// for this edge. False when it filed none. A `Compatible` verdict on an
    /// edge that is not resolved is the probe raising no diagnostic over an
    /// `any` or `unknown`, which is no comparison (see `verdict_state_for`).
    pub fn resolved(&self) -> bool {
        !self.is_empty()
            && [&self.request, &self.response]
                .into_iter()
                .flatten()
                .all(|direction| direction.resolved)
    }
}

/// Every checked pair's outcome, kept per DIRECTION and joined to an edge by
/// the same key the verdict overlay uses.
///
/// Per-direction because a pairing is two independent comparisons that share a
/// producer and a consumer, and folding them destroys the only thing a reader
/// can act on. The fold used to run two different ways at once — worst-bucket
/// for the verdict, conjunction for the resolution — so one row could state a
/// request-side mismatch and a response-side unresolution with nothing to say
/// which was which (carrick#822).
///
/// Read wherever a reader must say what the check found and whether it
/// compared anything: the blob's [`crate::cloud_storage::CompatVerdict`] and
/// [`crate::cloud_storage::SdkEdge`]. Kept OFF [`CrossRepoMatch`]
/// deliberately: that struct is the eval projection, and a field there would
/// move every recorded row without changing a single answer.
#[derive(Debug, Default)]
pub struct PairDirections {
    by_key: HashMap<(VerdictKey, crate::cloud_storage::ManifestTypeKind), PairDirectionOutcome>,
    /// Each edge's [`crate::findings::EdgeSource`] fold, filled by
    /// [`Analyzer::pair_directions_with_sources`], which holds the rows it
    /// folds over. Empty from [`Self::from_outcomes`].
    edge_sources: HashMap<VerdictKey, Option<crate::findings::EdgeSource>>,
}

impl PairDirections {
    /// Index the outcomes per `(edge key, type_kind)`.
    ///
    /// Several manifest pairs can still land on one direction of one edge. They
    /// collapse exactly as the per-edge overlay collapses them, but WITHIN the
    /// direction: the verdict is worst-wins by [`TypeVerdict::combine`], the
    /// diagnostic is the first incompatible one in outcome order (sorted by
    /// `pair_key` upstream), and `resolved` is the conjunction — one
    /// unresolved comparison means this direction is not a fact.
    ///
    /// `notes` is the UNION, deduped and sorted (carrick#1341), and that is a
    /// different rule from the other three on purpose. The verdict and the
    /// diagnostic answer "what is this direction", so a fold has to pick one.
    /// A note answers "what else is true of a comparison that happened", and
    /// every collapsed pair's comparison did happen: dropping one because a
    /// sibling call site went a different way would lose a true statement
    /// about a real pair. Sorted rather than kept in outcome order so the
    /// stored bytes do not depend on iteration order.
    pub fn from_outcomes(outcomes: &[PairCheckOutcome]) -> Self {
        let mut by_key: HashMap<
            (VerdictKey, crate::cloud_storage::ManifestTypeKind),
            PairDirectionOutcome,
        > = HashMap::new();
        // Each direction's (verdict, model, decided by a model, diagnostic)
        // per outcome, for the model fold below.
        type Judged = (
            TypeVerdict,
            Option<crate::engine::type_compat_v2::pair_judge::ModelVerdict>,
            bool,
            Option<String>,
        );
        let mut judged: HashMap<(VerdictKey, crate::cloud_storage::ManifestTypeKind), Vec<Judged>> =
            HashMap::new();
        for outcome in outcomes {
            let verdict = verdict_of_bucket(outcome.bucket);
            judged
                .entry((verdict_key_of_outcome(outcome), outcome.type_kind))
                .or_default()
                .push((
                    verdict,
                    outcome.judgement.as_ref().map(|j| j.model()),
                    outcome.judgement.as_ref().is_some_and(|j| {
                        j.effect == crate::engine::type_compat_v2::pair_judge::Effect::Decided
                    }),
                    outcome.diagnostic.clone().filter(|s| !s.is_empty()),
                ));
            let entry = by_key
                .entry((verdict_key_of_outcome(outcome), outcome.type_kind))
                .or_insert_with(|| PairDirectionOutcome {
                    verdict,
                    reason: None,
                    resolved: true,
                    unresolved_reason: None,
                    notes: Vec::new(),
                    producer_wider: false,
                    model: None,
                });
            entry.verdict = entry.verdict.combine(verdict);
            entry.notes.extend(outcome.notes.iter().cloned());
            entry.producer_wider |=
                outcome.bucket == crate::services::type_sidecar::VerdictBucket::ProducerWider;
            if verdict == TypeVerdict::Incompatible && entry.reason.is_none() {
                entry.reason = Some(
                    outcome
                        .diagnostic
                        .clone()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| {
                            "producer and consumer types are incompatible".to_string()
                        }),
                );
            }
            if !outcome.resolved && entry.resolved {
                entry.resolved = false;
                entry.unresolved_reason = outcome.unresolved_reason.clone();
            }
        }
        // A diagnostic only ever belongs to an incompatible verdict. When a
        // worse-wins collapse could not happen this is already true; the guard
        // states it so no later edit can leave a reason on a verdict that does
        // not mean one.
        for (key, entry) in by_key.iter_mut() {
            if entry.verdict != TypeVerdict::Incompatible {
                entry.reason = None;
            }
            // The direction states a model's answer only when every outcome
            // publishing its verdict carries one: a compiler finding beside a
            // model-decided sibling stays the compiler's. A mismatch's
            // diagnostic is the compiler's when any sibling has one.
            let publishing: Vec<&Judged> = judged
                .get(key)
                .into_iter()
                .flatten()
                .filter(|(verdict, ..)| *verdict == entry.verdict)
                .collect();
            // Among answers, `decided` is stated only when every publishing
            // outcome's verdict is the model's: a compiler mismatch a model
            // agreed with beside a decided sibling stays `agreed`.
            if publishing.iter().all(|(_, model, ..)| model.is_some()) {
                entry.model = publishing
                    .iter()
                    .find(|(_, _, decided, _)| !decided)
                    .or(publishing.first())
                    .and_then(|(_, model, ..)| model.clone());
            }
            if entry.verdict == TypeVerdict::Incompatible
                && publishing.iter().any(|(_, _, decided, _)| *decided)
                && let Some(found) = publishing
                    .iter()
                    .find(|(_, _, decided, diagnostic)| !decided && diagnostic.is_some())
                    .and_then(|(.., diagnostic)| diagnostic.clone())
            {
                entry.reason = Some(found);
            }
            // Only a direction that agreed can have agreed on the narrower
            // type; a sibling that broke or compared nothing decides it.
            if entry.verdict != TypeVerdict::Compatible {
                entry.producer_wider = false;
            }
            // Deliberately NOT gated on the verdict, unlike `reason` above: a
            // note is an observation about a comparison, not a qualifier on a
            // mismatch, and the compatible rows are the ones it exists for.
            entry.notes.sort();
            entry.notes.dedup();
        }
        Self {
            by_key,
            edge_sources: HashMap::new(),
        }
    }

    /// Every direction's `model`, in no order. For tests.
    #[cfg(test)]
    pub(crate) fn models_for_tests(
        &self,
    ) -> Vec<crate::engine::type_compat_v2::pair_judge::ModelVerdict> {
        self.by_key
            .values()
            .filter_map(|d| d.model.clone())
            .collect()
    }

    /// Every direction's `reason`, in no order. For tests.
    #[cfg(test)]
    pub(crate) fn reasons_for_tests(&self) -> Vec<Option<String>> {
        self.by_key.values().map(|d| d.reason.clone()).collect()
    }

    /// Set one edge's source, as [`Analyzer::pair_directions_with_sources`]
    /// would. For tests that build directions without an analyzer.
    #[cfg(test)]
    pub(crate) fn with_edge_source(
        mut self,
        edge: &CrossRepoMatch,
        source: Option<crate::findings::EdgeSource>,
    ) -> Self {
        if let Some(key) = verdict_key_of_edge(edge) {
            self.edge_sources.insert(key, source);
        }
        self
    }

    /// Both directions for one edge. Empty when no outcome was filed for it —
    /// the pair was never checked, which is not the same as unresolved.
    pub fn for_edge(&self, edge: &CrossRepoMatch) -> EdgeDirections {
        let Some(key) = verdict_key_of_edge(edge) else {
            return EdgeDirections::default();
        };
        use crate::cloud_storage::ManifestTypeKind;
        EdgeDirections {
            request: self
                .by_key
                .get(&(key.clone(), ManifestTypeKind::Request))
                .cloned(),
            response: self
                .by_key
                .get(&(key.clone(), ManifestTypeKind::Response))
                .cloned(),
            edge_source: self.edge_sources.get(&key).copied().flatten(),
        }
    }
}

pub(crate) fn apply_pair_outcomes(outcomes: &[PairCheckOutcome], matches: &mut [CrossRepoMatch]) {
    let mut incompatible: HashMap<VerdictKey, String> = HashMap::new();
    let mut unverifiable: HashSet<VerdictKey> = HashSet::new();
    let mut compatible: HashSet<VerdictKey> = HashSet::new();
    for outcome in outcomes {
        let key = verdict_key_of_outcome(outcome);
        // An edge's verdict is what the compiler proved. A pair a model
        // decided compatible is reached and not verified (PJ-S3): it must
        // not read as compiler-compared. The model's answer stays on the
        // direction (`resolved` false, `model`).
        let verdict = match verdict_of_bucket(outcome.bucket) {
            TypeVerdict::Compatible if model_decided(outcome) => TypeVerdict::Unverifiable,
            other => other,
        };
        match verdict {
            TypeVerdict::Incompatible => {
                // Multiple type_kinds for one pair collapse to the first
                // reason in outcome order (sorted by pair_key upstream).
                incompatible.entry(key).or_insert_with(|| {
                    outcome
                        .diagnostic
                        .clone()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| {
                            "producer and consumer types are incompatible".to_string()
                        })
                });
            }
            TypeVerdict::Unverifiable => {
                unverifiable.insert(key);
            }
            TypeVerdict::Compatible => {
                compatible.insert(key);
            }
        }
    }

    for edge in matches.iter_mut() {
        // A shared-external-contract edge has no producer contract to verify:
        // both sides are call sites, so any comparison keyed on the same
        // (method, path, consumer) would be request-vs-request. These edges
        // are verdict-exempt: `type_compatible` stays `None` (#379), and the
        // reason is cleared with it — `mismatch_reason` is only ever present
        // alongside `type_compatible == Some(false)`.
        // `verdict_key_of_edge` returns `None` for the three edges that can
        // carry no verdict: a shared-external-contract pair (both sides are
        // call sites, so any comparison would be request-vs-request), a
        // producer key from a protocol the check never ran on, and an edge
        // with no consumer identity to attribute a verdict to. All three leave
        // compat undetermined rather than fabricate `Some(true)` (#260, #379).
        let Some(key) = verdict_key_of_edge(edge) else {
            edge.type_compatible = None;
            edge.type_verdict = None;
            edge.mismatch_reason = None;
            continue;
        };
        // `type_verdict` carries the three-way result WITHOUT the `Option<bool>`
        // collapse: `Unverifiable` stays distinct from "never evaluated"
        // (`None`), which is exactly what the honest "Verified" buckets need.
        if let Some(reason) = incompatible.get(&key) {
            edge.type_compatible = Some(false);
            edge.type_verdict = Some(crate::operation::TypeVerdict::Incompatible);
            edge.mismatch_reason = Some(reason.clone());
        } else if unverifiable.contains(&key) {
            // Matched but unverifiable — compat undetermined (`type_compatible`
            // NOT `Some(true)`), but the pair WAS reached, so the verdict is a
            // real `Unverifiable`, not absent.
            edge.type_compatible = None;
            edge.type_verdict = Some(crate::operation::TypeVerdict::Unverifiable);
        } else if compatible.contains(&key) {
            edge.type_compatible = Some(true);
            edge.type_verdict = Some(crate::operation::TypeVerdict::Compatible);
        } else {
            // No pair outcome reached this edge: compat was not evaluated
            // for it. `None`, never a fabricated `Some(true)`.
            edge.type_compatible = None;
            edge.type_verdict = None;
        }
    }
}

/// Sort cross-repo edges into a deterministic order and drop exact duplicates,
/// keyed on the
/// `(producer_repo, producer_key, consumer_repo, consumer_key, consumer_location)`
/// identity tuple. The HTTP matcher and the non-HTTP matcher capture edges in
/// non-deterministic iteration order, and `get_results` re-runs this over the
/// combined set so every consumer (PR comment, dashboard, eval projection,
/// cassette gate) sees a stable order. `consumer_location` is part of the
/// identity so two distinct call sites in one consumer repo against the same
/// producer endpoint stay separate edges (each carries its own verdict).
fn sort_dedup_cross_repo_matches(matches: &mut Vec<CrossRepoMatch>) {
    // Relationship is part of edge identity: one repo can index BOTH a real
    // route definition and a call-site-evidence entry on the same key, and
    // the resulting producer/consumer and shared-external-contract edges are
    // distinct facts. Ordered as a stable tiebreaker (ProducerConsumer <
    // SharedExternalContract via the discriminant), never collapsed.
    let relationship_rank = |m: &CrossRepoMatch| match m.relationship {
        carrick_match::MatchRelationship::ProducerConsumer => 0u8,
        carrick_match::MatchRelationship::SharedExternalContract => 1u8,
    };
    matches.sort_by(|a, b| {
        (
            &a.producer_repo,
            &a.producer_key,
            &a.consumer_repo,
            &a.consumer_key,
            &a.consumer_location,
            relationship_rank(a),
        )
            .cmp(&(
                &b.producer_repo,
                &b.producer_key,
                &b.consumer_repo,
                &b.consumer_key,
                &b.consumer_location,
                relationship_rank(b),
            ))
    });
    matches.dedup_by(|a, b| {
        a.producer_repo == b.producer_repo
            && a.producer_key == b.producer_key
            && a.consumer_repo == b.consumer_repo
            && a.consumer_key == b.consumer_key
            && a.consumer_location == b.consumer_location
            && a.relationship == b.relationship
    });
}

/// Sort verified endpoints into a deterministic order and collapse same
/// `(method, path)` rows. Sorting orders by `(method, path, provenance)`, so a
/// `Route` entry sorts before a `Mock` one (`Route < Mock`) and `dedup_by`
/// keeps the first of each run — a key backed by BOTH a real route and a mock
/// reads as a route (#380). `type_verdict` is not yet set at any call site
/// (the matchers build entries verdict-free; the join runs later), so it plays
/// no part in the ordering or the dedup key.
fn sort_dedup_verified(verified: &mut Vec<VerifiedEndpointEntry>) {
    // The dispatch case is part of the key on both sides (carrick#831):
    // collapsing on `(method, path)` alone would fold the cases of one route
    // into whichever sorted first, and report eight unconsumed operations as
    // verified.
    verified.sort_by(|a, b| {
        (&a.method, &a.path, &a.dispatch, a.provenance).cmp(&(
            &b.method,
            &b.path,
            &b.dispatch,
            b.provenance,
        ))
    });
    verified.dedup_by(|a, b| a.method == b.method && a.path == b.path && a.dispatch == b.dispatch);
}

/// Aggregate the per-consumer type verdicts on the cross-repo edges onto each
/// verified producer endpoint. A verified row is per producer `(method, path)`;
/// a producer can have several consumer edges, each with its own verdict, so
/// they collapse by [`TypeVerdict::combine`] (honesty-first: `Compatible` only
/// when EVERY evaluated pair is compatible). Edges with no evaluated verdict
/// (`type_verdict == None` — compat never ran for that pair) contribute
/// nothing, so a row with zero evaluated pairs stays `None` ("types not
/// compared"), never a fabricated compatible.
///
/// The join is exact string equality between the edge's reconstructed producer
/// display ([`producer_display_from_canonical`]) and the verified row's
/// `(method, path)`: both derive from the same producer key, HTTP and non-HTTP
/// alike, so parameterized routes (`/orders/:id`) join without normalization.
fn attach_verified_type_verdicts(
    verified: &mut [VerifiedEndpointEntry],
    cross_repo_matches: &[CrossRepoMatch],
    directions: &PairDirections,
) {
    use std::collections::HashMap;
    let mut by_endpoint: HashMap<(String, String), (crate::operation::TypeVerdict, bool)> =
        HashMap::new();
    for edge in cross_repo_matches {
        let Some(verdict) = edge.type_verdict else {
            continue;
        };
        let Some(display) = producer_display_from_canonical(&edge.producer_key) else {
            continue;
        };
        let halves = directions.for_edge(edge);
        let wider = [halves.request, halves.response]
            .iter()
            .flatten()
            .any(|half| half.producer_wider);
        by_endpoint
            .entry(display)
            .and_modify(|(agg, agg_wider)| {
                *agg = agg.combine(verdict);
                *agg_wider |= wider;
            })
            .or_insert((verdict, wider));
    }
    for entry in verified.iter_mut() {
        let found = by_endpoint.get(&(entry.method.clone(), entry.path.clone()));
        entry.type_verdict = found.map(|(verdict, _)| *verdict);
        entry.producer_wider = found.is_some_and(|(verdict, wider)| {
            *wider && *verdict == crate::operation::TypeVerdict::Compatible
        });
    }
}

/// Order-preserving dedup of byte-identical findings rows, run once at the
/// `get_results` aggregation point so every renderer (PR comment, terminal
/// report, eval projection) sees each row once. A duplicated producer manifest
/// entry (same-key alias collision, #334) made ts_check emit the same mismatch
/// once per duplicate, which rendered as identical rows in the PR comment.
/// Full-struct equality only: findings differing in any field (call site,
/// detail, types) are legitimately distinct and kept. The `kept.contains`
/// check inside the loop makes this O(n^2), which is fine at findings scale
/// (tens of rows); `Finding` is not `Hash`, so a set-based pass isn't worth
/// the ceremony here.
fn dedup_findings(findings: &mut Vec<Finding>) {
    let mut kept: Vec<Finding> = Vec::with_capacity(findings.len());
    for finding in findings.drain(..) {
        if !kept.contains(&finding) {
            kept.push(finding);
        }
    }
    *findings = kept;
}

/// Accept only values whose *shape* is an extractable outgoing-call route, as
/// produced by the file-analyzer LLM's `target` field (see that lambda's
/// system prompt): an absolute path (`/users`), a full URL (`http(s)://…`), or
/// an env-var base form (`${VAR}/path`, `${process.env.VAR}/…`). Template
/// params like `${id}` are legal *inside* a path and are preserved.
///
/// Everything else — bare identifiers (`query`, `DynamoDB`, `CarrickApiKeys`),
/// member/call expressions (`res.json()`, `params.service`), SDK operation
/// tokens (`Service:Op`, `Service.Op`), and literals (`null`, `new`, `.`,
/// `unknown`) — is rejected. Pure string-shape logic: it names no framework,
/// client, or SDK. The shape-blind residue (a bare `${TABLE_NAME}` that is
/// really a datastore resource, not a base URL) is handled on the prompt side.
/// Collapse an inline fallback inside a template interpolation to the bare
/// reference: `${A ?? <expr>}` / `${A || <expr>}` -> `${A}` (equivalently
/// `${process.env.A ?? <expr>}` and dotted alias forms like
/// `${config.baseUrl || <expr>}`). Applies to every interpolation in the
/// target, so a mid-path `${id ?? 0}` also collapses to the plain `${id}`
/// param form.
///
/// The file-analyzer LLM sometimes renders a call target verbatim with its
/// source-level fallback (`${AUDIT_WEBHOOK_URL ?? "http://localhost:3099"}
/// /audit/events`, carrick#399); the whitespace inside the interpolation then
/// fails [`is_valid_route_shape`] and the call is silently dropped. The
/// env-var NAME is the classification signal (carrick#294) and the fallback
/// expression is noise, so both observed renderings of the same call site
/// normalize to the identical canonical key.
///
/// Deliberately tight: the collapse happens only when the left-hand side of a
/// top-level `??`/`||` (outside quotes, brackets, and parens) is a clean
/// reference (ASCII alphanumerics, `_`, `$`, `.`). Anything else — call
/// expressions, concatenation, plain whitespace junk — is left verbatim so
/// [`is_valid_route_shape`] still rejects it.
///
/// Returns `Some(normalized)` when at least one interpolation was collapsed,
/// `None` when the target has no collapsible fallback.
pub fn normalize_env_fallback_target(target: &str) -> Option<String> {
    let mut out = String::with_capacity(target.len());
    let mut rest = target;
    let mut changed = false;
    while let Some(start) = rest.find("${") {
        let (before, after) = rest.split_at(start);
        out.push_str(before);
        let inner = &after[2..];
        let Some(end) = interpolation_end(inner) else {
            // Unterminated interpolation: keep the tail verbatim.
            out.push_str(after);
            rest = "";
            break;
        };
        let content = &inner[..end];
        match fallback_reference(content) {
            Some(reference) => {
                out.push_str("${");
                out.push_str(reference);
                out.push('}');
                changed = true;
            }
            None => out.push_str(&after[..end + 3]),
        }
        rest = &inner[end + 1..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// Rewrite a target whose query string is appended by a conditional as the
/// last interpolation into the plain query form (carrick#1150):
/// `/v1/jobs${query ? `?${query}` : ""}` -> `/v1/jobs?${query}`.
///
/// A request that sends its query only when there is one is still one request
/// to one route, and the query string is not part of the route: every reader of
/// the target truncates at the `?` ([`is_valid_route_shape`],
/// `UrlNormalizer::clean_path`). Written as a ternary, though, that `?` sits
/// inside an interpolation, where it belongs to the expression rather than the
/// URL, and the interpolation's whitespace and quotes then fail the route-shape
/// gate, so the call was dropped as a non-route target.
///
/// Tight on purpose: the interpolation must END the target, be a top-level
/// ternary, and have one branch an empty string literal and the other a string
/// or template literal whose text starts with `?`. Anything else — a branch
/// that changes the PATH, a concatenation, a ternary mid-path — is left
/// verbatim. Returns `None` when nothing was rewritten.
pub fn strip_conditional_query_tail(target: &str) -> Option<String> {
    // A target the model wrapped in its own delimiter keeps it.
    let wrapper = target
        .chars()
        .next()
        .filter(|c| matches!(c, '`' | '"' | '\''));
    let body = match wrapper {
        Some(c) if target.len() > 1 && target.ends_with(c) => &target[1..target.len() - 1],
        _ => target,
    };

    // The last interpolation that closes exactly at the end of the body.
    let mut offset = 0;
    let mut tail: Option<(usize, &str)> = None;
    while let Some(found) = body[offset..].find("${") {
        let start = offset + found;
        let inner = &body[start + 2..];
        let end = interpolation_end(inner)?;
        if start + 2 + end + 1 == body.len() {
            tail = Some((start, &inner[..end]));
            break;
        }
        offset = start + 2 + end + 1;
    }
    let (start, content) = tail?;

    let (consequent, alternate) = top_level_ternary(content)?;
    let query = match (
        string_literal_text(consequent)?,
        string_literal_text(alternate)?,
    ) {
        (query, "") | ("", query) if query.starts_with('?') => query,
        _ => return None,
    };

    let head = &target[..target.len() - body.len() - wrapper.map_or(0, char::len_utf8)];
    let close = wrapper.map(String::from).unwrap_or_default();
    Some(format!("{head}{}{query}{close}", &body[..start]))
}

/// The two branches of a top-level `cond ? a : b`, trimmed. `None` when the
/// text is not one: the `?` and `:` must sit outside quotes and brackets, and
/// a `?` opening `?.` or `??` is not a ternary.
fn top_level_ternary(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut question: Option<usize> = None;
    for i in 0..bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' | b'`' => quote = Some(b),
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => depth = depth.saturating_sub(1),
            b'?' if depth == 0 && question.is_none() => {
                let next = bytes.get(i + 1).copied();
                let previous = i.checked_sub(1).map(|p| bytes[p]);
                if next == Some(b'?') || previous == Some(b'?') || next == Some(b'.') {
                    continue;
                }
                question = Some(i);
            }
            b':' if depth == 0 => {
                let q = question?;
                return Some((s[q + 1..i].trim(), s[i + 1..].trim()));
            }
            _ => {}
        }
    }
    None
}

/// The text of a whole string or template literal (`"x"`, `'x'`, `` `x` ``),
/// or `None` when `s` is anything else.
fn string_literal_text(s: &str) -> Option<&str> {
    let first = s.chars().next()?;
    if !matches!(first, '"' | '\'' | '`') || s.len() < 2 || !s.ends_with(first) {
        return None;
    }
    let inner = &s[1..s.len() - 1];
    // One literal, not two joined by an operator (`"?" + q + ""`).
    (!inner.contains(first)).then_some(inner)
}

/// Byte index of the `}` closing an interpolation whose `${` was already
/// consumed. Brace-depth, quote, and escape aware, so a `}` inside a quoted
/// fallback string (including behind an escaped quote, `"\"}"`) or a nested
/// `${...}` inside a backtick template does not terminate the scan early.
fn interpolation_end(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' | '`' => quote = Some(c),
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            },
        }
    }
    None
}

/// If the interpolation content is `<reference> ?? <expr>` or
/// `<reference> || <expr>` with the operator at the top level, return the
/// trimmed reference. `None` means "not a collapsible fallback" — the caller
/// keeps the content verbatim.
fn fallback_reference(content: &str) -> Option<&str> {
    let op = top_level_fallback_op(content)?;
    let reference = content[..op].trim();
    let expr = content[op + 2..].trim();
    (!reference.is_empty()
        && !expr.is_empty()
        && reference
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '.')))
    .then_some(reference)
}

/// Byte index of the first `??` or `||` outside quotes and outside any
/// bracket/paren/brace nesting. Escape aware inside quotes, so an escaped
/// quote never ends the string early and a `??`/`||` inside a string literal
/// never counts. Single `?`/`|` (ternary, optional chaining, bitwise-or)
/// never match.
fn top_level_fallback_op(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for i in 0..bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == q {
                    quote = None;
                }
            }
            None => match b {
                b'"' | b'\'' | b'`' => quote = Some(b),
                b'{' | b'(' | b'[' => depth += 1,
                b'}' | b')' | b']' => depth = depth.saturating_sub(1),
                b'?' | b'|' if depth == 0 && bytes.get(i + 1) == Some(&b) => {
                    // Match only the START of a `??`/`||` run.
                    if i > 0 && bytes[i - 1] == b {
                        continue;
                    }
                    return Some(i);
                }
                _ => {}
            },
        }
    }
    None
}

/// Byte index of the `?` that opens a target's query string: the first one
/// outside every `${…}` interpolation.
///
/// A `?` INSIDE an interpolation belongs to the substituted expression —
/// optional chaining, a ternary, a `??` fallback — and separates nothing, so
/// `${cfg?.url ?? 'x'}/p` has no query string and is judged whole.
pub(crate) fn query_string_start(route: &str) -> Option<usize> {
    let bytes = route.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        if depth == 0 && bytes[i] == b'$' && bytes.get(i + 1) == Some(&b'{') {
            depth = 1;
            i += 2;
            continue;
        }
        match bytes[i] {
            b'{' if depth > 0 => depth += 1,
            b'}' if depth > 0 => depth -= 1,
            b'?' if depth == 0 => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

/// A route with its plain-value `${…}` interpolations removed, so what remains
/// is the literal text the source states about the path itself.
///
/// Only a placeholder that is a plain value expression is elided: no
/// whitespace, no fallback operator, no string literal inside it. A call around
/// a value (`${encodeURIComponent(dataset)}`) qualifies — it is a path
/// parameter, and the normalizer reduces it to one. An un-collapsed inline
/// fallback (`${WEBHOOK_URL ?? "http://localhost:3099"}/events`) does not, and
/// stays judged whole: that rendering has to reach the collapse pass
/// (carrick#399) and be canonicalized before it is a route, or one call site
/// yields two keys.
///
/// Brace nesting is tracked, so a placeholder holding an object literal is
/// consumed whole rather than ending at its first inner `}`. An unterminated
/// `${` is left in place: the shape checks that call this reject it on their
/// own grounds.
fn route_skeleton(route: &str) -> String {
    let mut skeleton = String::new();
    let mut chars = route.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' || chars.peek() != Some(&'{') {
            skeleton.push(c);
            continue;
        }
        chars.next();
        let mut inner = String::new();
        let mut depth = 1usize;
        let mut closed = false;
        for c in chars.by_ref() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        closed = true;
                        break;
                    }
                }
                _ => {}
            }
            inner.push(c);
        }
        if closed && is_plain_interpolation(&inner) {
            continue;
        }
        skeleton.push_str("${");
        skeleton.push_str(&inner);
        if closed {
            skeleton.push('}');
        }
    }
    skeleton
}

/// Whether the text inside a `${…}` is a plain value expression, and so stands
/// for one path parameter rather than for source the scanner has yet to
/// resolve.
fn is_plain_interpolation(inner: &str) -> bool {
    !inner.is_empty()
        && !inner.chars().any(|c| c.is_whitespace())
        && !inner.contains("||")
        && !inner.contains("??")
        && !inner.contains('"')
        && !inner.contains('\'')
}

/// Each consumer call's resolved base (carrick#649), keyed the way the matcher
/// keys a call: its canonical key and its file location.
fn bases_by_call(
    graph: &MountGraph,
) -> HashMap<(String, String), &crate::call_base::CallBaseResolution> {
    graph
        .get_data_calls()
        .iter()
        .filter_map(|c| {
            Some((
                (
                    OperationKey::http(&c.method, c.canonical_path.clone()).canonical(),
                    c.file_location.clone(),
                ),
                c.base.as_ref()?,
            ))
        })
        .collect()
}

/// The environment variable a call's base reads, when its canonical key still
/// carries that base (carrick N14a).
///
/// Read off the base the AST stated (`CallBase`), not off the spelling of the
/// key. A base the key stripped (declared internal, or an injected base) is not
/// the key's base any more and states no variable here.
fn call_env_var(
    bases: &HashMap<(String, String), &crate::call_base::CallBaseResolution>,
    key: &str,
    file: &str,
    target: &str,
) -> Option<String> {
    let base = bases.get(&(key.to_string(), file.to_string()))?;
    if base.kind != crate::call_base::CallBaseKind::Env {
        return None;
    }
    let opens = target.trim_start_matches(['`', '"', '\'']);
    opens
        .starts_with(&base.written)
        .then(|| base.env_var.clone())
        .flatten()
}

/// Whether a call target opens on an interpolated origin, `${...}/route`.
///
/// The origin is a value the key cannot name, so a lookup of the remainder
/// would pair or miss a call whose host is unknown (carrick#378).
fn opens_on_interpolated_origin(target: &str) -> bool {
    target
        .trim_start_matches(['`', '"', '\''])
        .strip_prefix("${")
        .and_then(|rest| rest.split_once('}'))
        .is_some_and(|(_, after)| after.starts_with('/'))
}

/// Whether a consumer row's target is a route, read after the base the row
/// states (carrick oss1109 T1, ruling R6).
///
/// The stated base is where the request goes, not the route: a base built by
/// a call (`${config.apiUrl.replace(/\/$/, "")}`) says no less than
/// `${config.apiUrl}` does, so the shape question is asked of what follows
/// it. A base holding a fallback operator (`${URL ?? "http://…"}`) is still
/// judged whole: that rendering has to reach the collapse pass first
/// (carrick#399), exactly as [`is_plain_interpolation`] keeps it. A target
/// that is its base alone, or a row with no base, is judged whole.
pub fn is_valid_call_target(
    target: &str,
    base: Option<&crate::call_base::CallBaseResolution>,
) -> bool {
    if is_valid_route_shape(target) {
        return true;
    }
    let Some(written) = base.map(|base| base.written.as_str()) else {
        return false;
    };
    if written.is_empty() || written.contains("||") || written.contains("??") {
        return false;
    }
    target
        .trim()
        .trim_start_matches(['`', '"', '\''])
        .strip_prefix(written)
        .is_some_and(|rest| !rest.is_empty() && is_valid_route_shape(rest))
}

pub fn is_valid_route_shape(route: &str) -> bool {
    let route = route.trim();
    if route.is_empty() {
        return false;
    }
    // The query string is not part of the route. Every path the target then
    // travels — `UrlNormalizer::clean_path`, `consumer_call_path`, the call-site
    // extractor's `extract_path_from_url` — truncates at `?` before anything is
    // matched on it, so what a caller interpolates into a query VALUE cannot
    // make the route unresolvable: `/v1/runs?${params.toString()}` reaches
    // `/v1/runs` exactly as the bare form does. Judge the shape on the path
    // (carrick#588 finding 6).
    let route = match query_string_start(route) {
        Some(index) => route[..index].trim_end(),
        None => route,
    };
    if route.is_empty() {
        return false;
    }
    // No leftover JavaScript-source markers that prove the value is an
    // unresolved expression (`a || b`, a call/group) rather than a route.
    //
    // Judged on the route's SKELETON, with every `${…}` placeholder removed. A
    // placeholder is an interpolated value — a path parameter — and what stands
    // inside it is the source of that value, not of the route:
    // `/v1/ingest/${encodeURIComponent(dataset)}` is one parameter segment for
    // exactly the reason `/v1/ingest/${dataset}` is, and the normalizer already
    // reduces both to `:dataset` (`convert_interpolations_to_params`). Applying
    // the check to the whole target instead dropped the call outright, so an
    // ordinary encoder around a path value cost the row rather than the
    // parameter's name (carrick#829).
    let is_clean = |s: &str| {
        let skeleton = route_skeleton(s);
        !skeleton.contains("||")
            && !skeleton.contains('(')
            && !skeleton.contains(')')
            && !skeleton.chars().any(|c| c.is_whitespace())
    };

    // Explicit `ENV_VAR:NAME:/path` form (the analyzer's canonical env-var
    // route; the matcher reads the variable off the call's stated base).
    if let Some(rest) = route.strip_prefix("ENV_VAR:") {
        let mut parts = rest.splitn(2, ':');
        let name = parts.next().unwrap_or("");
        return match parts.next() {
            Some(path) => {
                !name.is_empty()
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && path.starts_with('/')
                    && is_clean(path)
                    && path.trim_start_matches('/') != name
            }
            None => false,
        };
    }
    // Env-var base form: `${VAR}/path`, `${process.env.VAR}/…`, bare `${VAR}`.
    if let Some(rest) = route.strip_prefix("${") {
        return rest.contains('}') && is_clean(route);
    }
    // Full URL.
    if route.starts_with("http://") || route.starts_with("https://") {
        return is_clean(route);
    }
    // Absolute path (may carry `${id}` / `:id` template params).
    if route.starts_with('/') {
        return is_clean(route);
    }
    // Bare identifier, member/call expression, `Service:Op`, `#…`, literal.
    false
}

/// The definition row a handler name refers to, given the file the route was
/// registered in.
///
/// The plain key is tried first, so a handler whose name nothing else claims
/// resolves exactly as it always did. On a miss the name may still be indexed
/// under a re-keyed row: a definition key two files both define is stored per
/// file (#582), and inline handlers make that ordinary — they are indexed under
/// a synthetic name derived from the route (`get_users_handler`), so two files
/// registering the same route produce the same key. Fall back to the row
/// defined in the endpoint's own file, which is where an inline handler is, and
/// give up rather than guess between same-named handlers elsewhere.
fn definition_for_handler<'a>(
    function_definitions: &'a HashMap<String, FunctionDefinition>,
    handler_name: &str,
    file_path: &std::path::Path,
) -> Option<&'a FunctionDefinition> {
    if let Some(def) = function_definitions.get(handler_name) {
        return Some(def);
    }
    function_definitions
        .values()
        .find(|def| def.name == handler_name && def.file_path == file_path)
}

pub struct Analyzer {
    // <Route, http_method, handler_name, source>
    pub imported_handlers: Vec<(String, String, String, String)>,
    pub function_definitions: HashMap<String, FunctionDefinition>,
    pub endpoints: Vec<ApiEndpointDetails>,
    pub calls: Vec<ApiEndpointDetails>,
    pub mounts: Vec<Mount>,
    pub apps: HashMap<String, AppContext>,
    config: Config,
    all_repo_packages: HashMap<String, Packages>, // repo_name -> packages
    detected_data_fetchers: Vec<String>,
    mount_graph: Option<MountGraph>, // Mount graph for framework-agnostic analysis
    /// Structured v2 check outcomes, one per matched manifest pair, set by
    /// the engine after `check_v2` runs. `None` = type compat was NOT
    /// evaluated this run (load-bearing: every edge stays `None`, and the
    /// scorer must never read absent compat data as "compatible").
    pair_outcomes: Option<Vec<PairCheckOutcome>>,
    /// Merged manifest entries across every participating repo, for the
    /// alias -> display-name map the findings projection uses.
    type_manifests: Vec<crate::cloud_storage::TypeManifestEntry>,
    /// The sides, as (service, alias), whose type was read at a place a model
    /// found (model-built index T3): a pair reading one is stated (R7).
    /// Keyed by service: an alias names a side only within its service.
    model_placed_sides: HashSet<(String, String)>,
    /// Each service's kept pair-judge answers as this run's apply left them,
    /// for the upload to write ([`crate::engine::type_compat_v2::pair_judge::attach`]).
    /// Empty on a run that read no answers against its sources.
    pair_judgement_records:
        std::collections::BTreeMap<String, crate::engine::type_compat_v2::pair_judge::Kept>,
}

/// One structured type-compat outcome for a matched (producer, consumer,
/// type_kind) manifest pair — the v2 replacement for ts_check's label-keyed
/// verdict JSON. Carries the full join identity, so the overlay matches an
/// edge by `(pseudo_method, normalized identity, consumer location)` without
/// re-parsing any human-readable string.
#[derive(Clone, Debug)]
pub struct PairCheckOutcome {
    /// Stable pair key (`<producer_service>/<producer_alias>~<consumer_service>/<consumer_alias>`).
    pub pair_key: String,
    /// `GET`/`POST`/... for HTTP; `SOCKET`/`GRAPHQL`/`PUBSUB` otherwise —
    /// exactly what `parse_producer_key` recovers from an edge.
    pub pseudo_method: String,
    /// Producer path (HTTP) or exact operation-key tail (other protocols).
    pub identity: String,
    /// Consumer call-site file, as recorded on the manifest entry.
    pub consumer_file: String,
    pub consumer_line: u32,
    /// Which direction of the pairing this outcome is about. Load-bearing on
    /// the wire since carrick#822: [`PairDirections`] keys on it, so the blob
    /// can say the request halves proved a mismatch while the response halves
    /// compared nothing. The per-EDGE overlay
    /// ([`apply_pair_outcomes`]) still collapses kinds deliberately — that
    /// struct is the eval projection and the findings input.
    pub type_kind: crate::cloud_storage::ManifestTypeKind,
    pub bucket: crate::services::type_sidecar::VerdictBucket,
    /// For gate buckets: which side and which gate fired.
    pub gate: Option<String>,
    /// Scrubbed compiler diagnostic or synthesized reason. On a same-service
    /// mismatch held back as unverifiable it is still what the check found, and
    /// only the run log reads it (carrick#2053).
    pub diagnostic: Option<String>,
    pub producer_alias: String,
    pub consumer_alias: String,
    #[allow(dead_code)]
    pub producer_service: String,
    pub consumer_service: String,
    /// Whether this verdict is a FACT about two known types (carrick#707,
    /// R1d) — the field a structured finding's verdict state reads.
    ///
    /// `bucket` cannot answer that on its own. `compatible` means the probe
    /// raised no assignment diagnostic, and a producer carrying `any` three
    /// members down clears every whole-type gate and then reads compatible
    /// against any counterparty shape at all. `resolved` is true only when the
    /// bucket is `compatible`/`incompatible` AND the check's deep walk, run
    /// after the pinned externals installed, found no `any`/`unknown` on
    /// either side.
    pub resolved: bool,
    /// Why `resolved` is false. `None` exactly when it is true.
    pub unresolved_reason: Option<String>,
    /// Observations the check made about this comparison that are neither the
    /// verdict nor an unresolution (carrick#1341), carried verbatim from the
    /// sidecar's `CheckVerdict.notes`. Empty when there is nothing to add.
    pub notes: Vec<String>,
    /// The lines of `consumer_file` where the consumer reads what the
    /// producer's response does not provide, as the retype check found them
    /// (carrick#1491). Set only on a pair the retype decided incompatible and
    /// empty on every other outcome. Such a consumer states no type of its
    /// own, so its finding names these reads instead (carrick#1517).
    pub consumer_reads: Vec<u32>,
    /// Lowercase hex SHA-256 of everything the pair was judged on
    /// (carrick#3104): equal hashes mean a stored outcome is this pair's.
    pub spec_hash: String,
    /// False when the outcome came from how the run went (a check or retype
    /// that did not run, a compiler that died of memory, a time limit), not
    /// from the two types (carrick#3104). Such an outcome is never settled.
    pub judged: bool,
    /// What the judge read for each side from its stub (carrick#3135):
    /// `BuiltPair`'s hashes, stored so a pull request run can settle a pair
    /// it reaches whose judge input is main's.
    pub producer_surface_hash: Option<String>,
    pub consumer_surface_hash: Option<String>,
    /// The judge left the pair to the consumer's own code (its retype), whose
    /// file no hash covers (carrick#3135).
    pub left_to_consumer: bool,
    /// The GraphQL selection read decided this pair from the PR's own diff of
    /// its schema ([`crate::graphql_selection::UndeclaredSelection::decided_by_pr_diff`]),
    /// so main had no break here (carrick#4670). Set only by
    /// [`read_undeclared_selections`] on a PR run; scan-local, never stored.
    pub decided_by_pr_diff: bool,
    /// The kept pair-judge answer that applied to this outcome, with the
    /// compiler's fields it replaced
    /// ([`crate::engine::type_compat_v2::pair_judge::apply`]). `None` on
    /// every outcome no answer reached.
    pub judgement: Option<crate::engine::type_compat_v2::pair_judge::PairJudgement>,
}

/// Whether a model's answer is this outcome's published verdict (the unsure
/// grade): its rows are then a candidate, as a model row's are (D3b).
fn model_decided(outcome: &PairCheckOutcome) -> bool {
    outcome.judgement.as_ref().is_some_and(|judgement| {
        judgement.effect == crate::engine::type_compat_v2::pair_judge::Effect::Decided
    })
}

/// The pairing a type-mismatch outcome is about (carrick-cloud#1369): the
/// producer service and operation, the consumer service and file, and the
/// direction. It leaves out the line, which a PR moves by editing the consumer
/// file above the call, and the aliases, which hash that line.
pub(crate) fn type_pair_key(outcome: &PairCheckOutcome) -> String {
    pair_key_of(
        &outcome.producer_service,
        &outcome.pseudo_method,
        &outcome.identity,
        &outcome.consumer_service,
        strip_ci_workspace_prefix(&outcome.consumer_file),
        outcome.type_kind,
    )
}

/// The one spelling of a type pairing, for a recomputed outcome and for a
/// stored verdict alike (carrick-cloud#1408). The route's parameter names are
/// normalised, as the verdict join normalises them, because an outcome names
/// the producer's operation as its manifest does and a stored verdict as the
/// edge's producer key does.
fn pair_key_of(
    producer_service: &str,
    pseudo_method: &str,
    identity: &str,
    consumer_service: &str,
    consumer_file: &str,
    direction: crate::cloud_storage::ManifestTypeKind,
) -> String {
    let direction = match direction {
        crate::cloud_storage::ManifestTypeKind::Request => "request",
        crate::cloud_storage::ManifestTypeKind::Response => "response",
    };
    format!(
        "{}|{}",
        pairing_key_of(
            producer_service,
            pseudo_method,
            identity,
            consumer_service,
            consumer_file
        ),
        direction
    )
}

/// The pairing of one producer operation and one consumer file, without a
/// direction (carrick#3092): [`pair_key_of`] minus its trailing `|direction`.
/// A pairing is one thing whichever of its request and response halves a
/// verdict is about, and a lost pairing has no type half at all.
pub(crate) fn pairing_key_of(
    producer_service: &str,
    pseudo_method: &str,
    identity: &str,
    consumer_service: &str,
    consumer_file: &str,
) -> String {
    format!(
        "{}|{}|{}~{}|{}",
        producer_service,
        pseudo_method,
        pairing_key_path(identity),
        consumer_service,
        consumer_file,
    )
}

/// The producer and consumer services a [`pair_key_of`] spelling names, or
/// `None` when `pair` is not one (carrick#3170).
pub(crate) fn pair_key_services(pair: &str) -> Option<(&str, &str)> {
    let (rest, direction) = pair.rsplit_once('|')?;
    if direction != "request" && direction != "response" {
        return None;
    }
    let (rest, _consumer_file) = rest.rsplit_once('|')?;
    let (producer_side, consumer) = rest.rsplit_once('~')?;
    let (producer, _operation) = producer_side.split_once('|')?;
    Some((producer, consumer))
}

/// The pairing a stored compat verdict's site is about, spelled as
/// [`type_pair_key`] spells an outcome's, or `None` for a producer key the
/// type check never pairs on.
pub(crate) fn stored_type_pair_key(
    producer_repo: &str,
    producer_key: &str,
    consumer_repo: &str,
    consumer_file: &str,
    direction: crate::cloud_storage::ManifestTypeKind,
) -> Option<String> {
    let (method, identity) = parse_producer_key(producer_key)?;
    Some(pair_key_of(
        producer_repo,
        &method,
        &identity,
        consumer_repo,
        consumer_file,
        direction,
    ))
}

/// A call site, `file:line`, with a CI runner's checkout prefix removed, as a
/// finding's `call_sites` carry it.
pub(crate) fn repo_relative_location(location: &str) -> String {
    strip_ci_workspace_prefix(location).to_string()
}

impl Analyzer {
    pub fn new(config: Config) -> Self {
        Analyzer {
            imported_handlers: Vec::new(),
            function_definitions: HashMap::new(),
            endpoints: Vec::new(),
            calls: Vec::new(),
            mounts: Vec::new(),
            apps: HashMap::new(),
            config,
            all_repo_packages: HashMap::new(),
            detected_data_fetchers: Vec::new(),
            mount_graph: None,
            pair_outcomes: None,
            type_manifests: Vec::new(),
            model_placed_sides: HashSet::new(),
            pair_judgement_records: Default::default(),
        }
    }

    /// Set the mount graph for framework-agnostic analysis
    pub fn set_mount_graph(&mut self, mount_graph: MountGraph) {
        self.mount_graph = Some(mount_graph);
    }

    /// Store the structured v2 check outcomes for this run. Not calling this
    /// leaves compat unevaluated: every edge keeps `type_compatible: None`.
    /// Every checked pair's outcome per direction, for a reader that must say
    /// what the check found on each half and whether that half compared
    /// anything (carrick#734/#822). Empty when the check never ran, which reads
    /// as "no pair was checked" rather than "no pair resolved".
    pub fn pair_directions(&self) -> PairDirections {
        match self.pair_outcomes.as_ref() {
            Some(outcomes) => PairDirections::from_outcomes(outcomes),
            None => PairDirections::default(),
        }
    }

    /// [`Self::pair_directions`] with each edge's source folded in, for the
    /// blob's stored verdict sites (plan B1, cloud#1421). Separate because the
    /// fold reads the producer rows per edge, and only the blob write needs
    /// it.
    ///
    /// The edge's source is folded over every outcome filed on it with
    /// [`crate::findings::EdgeSource::combine`]: a candidate anywhere makes it
    /// a candidate, an unstated one leaves it unstated, else a fact. Each
    /// distinct input to [`Self::edge_source_of`] is folded once, since many
    /// sites share a route and a consumer source.
    pub fn pair_directions_with_sources(&self) -> PairDirections {
        let mut directions = self.pair_directions();
        let Some(outcomes) = self.pair_outcomes.as_ref() else {
            return directions;
        };
        let consumer_rows = self.consumer_rows();
        let mut memo: HashMap<String, Option<crate::findings::EdgeSource>> = HashMap::new();
        for outcome in outcomes {
            let row = consumer_row_of(outcome, &consumer_rows);
            let input = format!(
                "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{:?}\u{1f}{}\u{1f}{}",
                outcome.pseudo_method,
                outcome.identity,
                outcome.producer_service,
                outcome.consumer_service,
                row.map(|row| (row.source, row.name_scope)),
                self.reads_model_place(outcome),
                model_decided(outcome),
            );
            let source = *memo
                .entry(input)
                .or_insert_with(|| self.edge_source_of(outcome, row));
            directions
                .edge_sources
                .entry(verdict_key_of_outcome(outcome))
                .and_modify(|held| *held = crate::findings::EdgeSource::combine(*held, source))
                .or_insert(source);
        }
        directions
    }

    /// Every type-check outcome of this analysis as one call site's answer,
    /// keyed as its type mismatch would be paired (carrick-cloud#1408). Empty
    /// when no check ran.
    pub(crate) fn type_sites(&self) -> Vec<crate::pr_baseline::MainTypeSite> {
        self.pair_outcomes
            .iter()
            .flatten()
            .map(|outcome| crate::pr_baseline::MainTypeSite {
                pair: type_pair_key(outcome),
                site: strip_ci_workspace_prefix(&format!(
                    "{}:{}",
                    outcome.consumer_file, outcome.consumer_line
                ))
                .to_string(),
                // A verdict on a side read at a model place is stated, never
                // main's judgement (A1): main's copy counts it as unjudged, so
                // it is never the ground for reading a pull request's
                // finding as already on main.
                incompatible: !self.reads_model_place(outcome)
                    && outcome.bucket == crate::services::type_sidecar::VerdictBucket::Incompatible,
                resolved: outcome.resolved && !self.reads_model_place(outcome),
                model_decided: model_decided(outcome),
            })
            .collect()
    }

    pub fn set_pair_outcomes(&mut self, mut outcomes: Vec<PairCheckOutcome>) {
        read_undeclared_selections(&self.calls, &mut outcomes);
        self.pair_outcomes = Some(outcomes);
    }

    /// Keep the records this run's pair-judge apply left, for the upload.
    pub(crate) fn set_pair_judgement_records(
        &mut self,
        records: std::collections::BTreeMap<
            String,
            crate::engine::type_compat_v2::pair_judge::Kept,
        >,
    ) {
        self.pair_judgement_records = records;
    }

    /// The records [`Self::set_pair_judgement_records`] kept.
    pub(crate) fn pair_judgement_records(
        &self,
    ) -> &std::collections::BTreeMap<String, crate::engine::type_compat_v2::pair_judge::Kept> {
        &self.pair_judgement_records
    }

    /// The type check's outcomes, as stored. Empty when no check ran.
    pub(crate) fn pair_outcomes(&self) -> &[PairCheckOutcome] {
        self.pair_outcomes.as_deref().unwrap_or_default()
    }

    /// Store the merged manifest entries (all repos) for display-name mapping.
    pub fn set_type_manifests(&mut self, entries: Vec<crate::cloud_storage::TypeManifestEntry>) {
        self.type_manifests = entries;
    }

    /// Store the sides of every participating service read at a model place
    /// (model-built index T3), from each service's own manifest.
    pub fn set_model_placed_sides(&mut self, services: &[crate::cloud_storage::CloudRepoData]) {
        self.model_placed_sides = services
            .iter()
            .flat_map(|service| {
                let id = service
                    .service_name
                    .clone()
                    .unwrap_or_else(|| service.repo_name.clone());
                service
                    .type_manifest
                    .iter()
                    .flatten()
                    .filter(|entry| entry.read_at_model_place())
                    .map(move |entry| (id.clone(), entry.type_alias.clone()))
            })
            .collect();
    }

    /// True when either side of `outcome` reads a type at a place a model
    /// found (model-built index T3).
    pub(crate) fn reads_model_place(&self, outcome: &PairCheckOutcome) -> bool {
        let side = |service: &str, alias: &str| {
            self.model_placed_sides
                .contains(&(service.to_string(), alias.to_string()))
        };
        side(&outcome.producer_service, &outcome.producer_alias)
            || side(&outcome.consumer_service, &outcome.consumer_alias)
    }

    pub fn add_repo_packages(&mut self, repo_name: String, packages: Packages) {
        self.all_repo_packages.insert(repo_name, packages);
    }

    pub fn analyze_dependencies(&self) -> Vec<DependencyConflict> {
        self.find_dependency_conflicts()
    }

    fn find_dependency_conflicts(&self) -> Vec<DependencyConflict> {
        let mut package_versions: HashMap<String, Vec<RepoPackageInfo>> = HashMap::new();

        // Collect all packages from all repositories
        for (repo_name, packages) in &self.all_repo_packages {
            for (package_name, package_info) in packages.get_dependencies() {
                let repo_package_info = RepoPackageInfo {
                    repo_name: repo_name.clone(),
                    version: package_info.version.clone(),
                    spec: package_info.spec.clone(),
                    source_path: package_info.source_path.clone(),
                };

                package_versions
                    .entry(package_name.clone())
                    .or_default()
                    .push(repo_package_info);
            }
        }

        // Find packages with conflicting versions
        let mut conflicts = Vec::new();
        for (package_name, repo_infos) in package_versions {
            if let Some(severity) = Self::conflict_severity(&repo_infos) {
                conflicts.push(DependencyConflict {
                    package_name,
                    repos: repo_infos,
                    severity,
                });
            }
        }

        conflicts
    }

    /// The severity one package's declarations conflict at, or `None` when
    /// they are no conflict: fewer than two services declare it, every
    /// version is the same string, or the difference is not reportable.
    fn conflict_severity(repo_infos: &[RepoPackageInfo]) -> Option<ConflictSeverity> {
        let first_version = &repo_infos.first()?.version;
        let has_conflicts = repo_infos.iter().any(|info| info.version != *first_version);
        (has_conflicts && Self::is_reportable_conflict(repo_infos))
            .then(|| Self::determine_conflict_severity(repo_infos))
    }

    /// The wire tier one package's declarations conflict at, or `None` when
    /// they are no conflict. The one grading rule: a PR run asks it again
    /// about main's declarations (`pr_baseline::mark_dependency_conflicts`).
    pub(crate) fn conflict_tier(repo_infos: &[RepoPackageInfo]) -> Option<&'static str> {
        Self::conflict_severity(repo_infos).map(|severity| conflict_tier_of(&severity))
    }

    /// A cross-service version difference is only worth reporting when the
    /// versions are semver-INCOMPATIBLE — i.e. they span more than one MAJOR
    /// version (`zod` 3.x vs 4.x). Differences confined to minor/patch within a
    /// single major (`typescript` 5.3 vs 5.4) are semver-compatible by
    /// construction and would be false positives: they don't cause the
    /// cross-service type/runtime breakage this report exists to surface, and on
    /// real org-wide installs they are pervasive noise that buries the genuine
    /// major-version conflicts. Versions that don't parse as semver fall back to
    /// "report it" — `has_conflicts` already established the raw strings differ,
    /// and a genuinely divergent non-semver pin (`workspace:*` vs a tag, a git
    /// URL) must never be silently dropped.
    fn is_reportable_conflict(repo_infos: &[RepoPackageInfo]) -> bool {
        use semver::Version;

        let parsed: Vec<Version> = repo_infos
            .iter()
            .filter_map(|info| Version::parse(&info.version).ok())
            .collect();

        // At least one version is not valid semver: report conservatively.
        if parsed.len() != repo_infos.len() {
            return true;
        }

        let first_major = parsed[0].major;
        parsed.iter().any(|v| v.major != first_major)
    }

    fn determine_conflict_severity(repo_infos: &[RepoPackageInfo]) -> ConflictSeverity {
        use semver::Version;

        let mut versions = Vec::new();
        for info in repo_infos {
            if let Ok(version) = Version::parse(&info.version) {
                versions.push(version);
            }
        }

        if versions.len() < 2 {
            return ConflictSeverity::Info;
        }

        // Check for major version differences
        let first_major = versions[0].major;
        if versions.iter().any(|v| v.major != first_major) {
            return ConflictSeverity::Critical;
        }

        // Check for minor version differences
        let first_minor = versions[0].minor;
        if versions.iter().any(|v| v.minor != first_minor) {
            return ConflictSeverity::Warning;
        }

        // Only patch differences remain
        ConflictSeverity::Info
    }

    fn byte_offset_to_utf16_offset(source: &str, byte_offset: usize) -> usize {
        source[..byte_offset].encode_utf16().count()
    }

    /// Normalize route by removing ENV_VAR prefixes and extracting the actual path
    fn normalize_route_for_type_name(route: &str) -> String {
        if route.contains("ENV_VAR:") {
            // Extract the actual path from ENV_VAR constructs
            // "ENV_VAR:COMMENT_SERVICE_URL:/api/comments" -> "/api/comments"
            let segments: Vec<&str> = route.split("ENV_VAR:").collect();
            let mut clean_path = String::new();

            // Add the part before any ENV_VAR marker
            clean_path.push_str(segments[0]);

            // Process each segment with an ENV_VAR marker
            for segment in segments.iter().skip(1) {
                let subparts: Vec<&str> = segment.splitn(2, ':').collect();
                if subparts.len() == 2 {
                    clean_path.push_str(subparts[1]);
                }
            }

            clean_path
        } else {
            route.to_string()
        }
    }

    /// Generate common type alias name for producer/consumer comparison
    /// This creates matching names that can be compared via ts-morph
    pub fn generate_common_type_alias_name(
        route: &str,
        method: &str,
        is_request_type: bool,
        is_consumer: bool,
    ) -> String {
        let suffix = if is_request_type {
            "Request"
        } else {
            "Response"
        };
        let role = if is_consumer { "Consumer" } else { "Producer" };
        let method_pascal = Self::method_to_pascal_case(method);

        // Normalize the route to handle env vars consistently
        let normalized_route = Self::normalize_route_for_type_name(route);
        let sanitized_route = Self::sanitize_route_for_dynamic_paths(&normalized_route);

        format!("{}{}{}{}", method_pascal, sanitized_route, suffix, role)
    }

    /// Helper method to convert HTTP method to PascalCase
    fn method_to_pascal_case(method: &str) -> String {
        if method.is_empty() {
            "UnknownMethod".to_string()
        } else {
            let lowercase_method = method.to_lowercase();
            let mut m = lowercase_method.chars();
            match m.next() {
                None => "UnknownMethod".to_string(),
                Some(f) => f.to_uppercase().collect::<String>() + m.as_str(),
            }
        }
    }

    fn sanitize_route_for_dynamic_paths(route: &str) -> String {
        // Strip query parameters first
        let route_without_query = if let Some(query_idx) = route.find('?') {
            &route[..query_idx]
        } else {
            route
        };

        route_without_query
            .split('/')
            .filter(|segment| !segment.is_empty()) // Remove empty segments
            .map(|segment| {
                if let Some(param_name) = segment.strip_prefix(':') {
                    // Convert :id -> ById, :userId -> ByUserId, :eventId -> ByEventId
                    format!("By{}", Self::to_pascal_case(param_name))
                } else if segment.starts_with("${") && segment.ends_with('}') {
                    // Handle template literal syntax: ${userId} -> ByUserid
                    // Extract the variable name from ${varName} or ${process.env.VAR}
                    let inner = &segment[2..segment.len() - 1]; // Remove ${ and }
                    // If it contains a dot (like process.env.VAR), take the last part
                    let param_name = inner.rsplit('.').next().unwrap_or(inner);
                    format!("By{}", Self::to_pascal_case(param_name))
                } else {
                    // Convert regular segments to PascalCase
                    Self::to_pascal_case(segment)
                }
            })
            .collect::<Vec<String>>()
            .join("")
    }

    fn to_pascal_case(input: &str) -> String {
        if input.is_empty() {
            return String::new();
        }

        let mut result = String::new();
        let mut capitalize_next = true;

        for ch in input.chars() {
            if ch.is_alphanumeric() {
                if capitalize_next {
                    result.push(ch.to_uppercase().next().unwrap_or(ch));
                    capitalize_next = false;
                } else {
                    result.push(ch.to_lowercase().next().unwrap_or(ch));
                }
            } else {
                // Non-alphanumeric characters trigger capitalization of next char
                capitalize_next = true;
            }
        }

        result
    }

    /// Helper to process a TsTypeAnn and produce a TypeReference.
    /// This function encapsulates the logic to find the correct span,
    /// calculate the UTF-16 offset, and build the TypeReference struct.
    pub fn create_type_reference_from_swc(
        type_ann_swc: &TsTypeAnn,
        cm: &Lrc<SourceMap>,
        func_def_file_path: &Path,
        alias: String,
    ) -> Option<TypeReference> {
        let type_ref_span = match &*type_ann_swc.type_ann {
            swc_ecma_ast::TsType::TsTypeRef(type_ref) => type_ref.span,
            _ => type_ann_swc.span, // fallback
        };

        let loc = cm.lookup_char_pos(type_ref_span.lo);
        let file_start_bytepos = loc.file.start_pos;
        if type_ref_span.lo < file_start_bytepos {
            warn!(
                "Span `lo` ({:?}) is before its supposed file's start_pos ({:?}) for file {:?}. This indicates a SourceMap or span issue.",
                type_ref_span.lo, file_start_bytepos, loc.file.name
            );
            return None; // Or handle as an error appropriately
        }
        let file_relative_byte_offset_u32 = (type_ref_span.lo - file_start_bytepos).0;

        let actual_span_file_path = match &*loc.file.name {
            FileName::Real(pathbuf) => pathbuf.clone(), // Clone to own PathBuf
            other => {
                warn!(
                    "Span found in a non-real file: {:?}. Cannot process.",
                    other
                );
                return None;
            }
        };

        let file_content = match std::fs::read_to_string(&actual_span_file_path) {
            Ok(content) => content,
            Err(e) => {
                warn!(
                    "Failed to read file {:?} for offset calculation: {}. Skipping.",
                    actual_span_file_path, e
                );
                return None;
            }
        };

        let utf16_offset = Self::byte_offset_to_utf16_offset(
            &file_content,
            file_relative_byte_offset_u32 as usize,
        );

        let composite_type_string = cm
            .span_to_snippet(type_ann_swc.type_ann.span())
            .unwrap_or_else(|_| "UnknownType".to_string());

        Some(TypeReference {
            file_path: func_def_file_path.to_path_buf(), // Use the function's file path
            type_ann: Some(Box::new(*type_ann_swc.type_ann.clone())), // Store the SWC AST node
            start_position: utf16_offset,
            composite_type_string,
            alias,
        })
    }

    pub fn resolve_types_for_endpoints(&mut self, cm: Lrc<SourceMap>) -> &mut Self {
        let mut request_types_map = HashMap::new();
        let mut response_types_map = HashMap::new();
        let mut seen = HashSet::new();

        // Routers that are mounted on routers can cause duplicate endpoints
        // Lets fix this through dedupe rather than editing the mounting
        self.endpoints.retain(|endpoint| {
            let key = (endpoint.key.clone(), endpoint.handler_name.clone());
            // returns true or false if the value in the set already exists
            seen.insert(key)
        });

        for endpoint in &self.endpoints {
            let Some((method, route)) = endpoint.key.as_http() else {
                continue;
            };
            if let Some(handler_name) = &endpoint.handler_name
                && let Some(func_def) = definition_for_handler(
                    &self.function_definitions,
                    handler_name,
                    &endpoint.file_path,
                )
                && func_def.arguments.len() >= 2
            {
                // Process Request Type (argument 0)
                if let Some(req_type_ann_swc) = &func_def.arguments[0].type_ann {
                    let alias = Self::generate_common_type_alias_name(
                        route, method, true,  // is_request_type
                        false, // is_consumer = false (endpoints are producers)
                    );
                    if let Some(type_ref) = Self::create_type_reference_from_swc(
                        req_type_ann_swc,
                        &cm,
                        &func_def.file_path,
                        alias,
                    ) {
                        request_types_map.insert(endpoint.key.clone(), type_ref);
                    }
                }

                // Process Response Type (argument 1)
                if let Some(res_type_ann_swc) = &func_def.arguments[1].type_ann {
                    let alias = Self::generate_common_type_alias_name(
                        route, method, false, // is_request_type = false
                        false, // is_consumer = false (endpoints are producers)
                    );
                    if let Some(type_ref) = Self::create_type_reference_from_swc(
                        res_type_ann_swc,
                        &cm,
                        &func_def.file_path,
                        alias,
                    ) {
                        response_types_map.insert(endpoint.key.clone(), type_ref);
                    }
                }
            }
        }

        // Update all endpoints with the resolved types
        for endpoint in &mut self.endpoints {
            if let Some(req_type) = request_types_map.get(&endpoint.key) {
                endpoint.request_type = Some(req_type.clone());
            }
            if let Some(resp_type) = response_types_map.get(&endpoint.key) {
                endpoint.response_type = Some(resp_type.clone());
            }
        }
        self
    }

    /// Framework-agnostic analysis using mount graph.
    /// Returns `(findings, verified_endpoints, cross_repo_matches)` — the
    /// second element captures (method, path) of every endpoint that at least
    /// one consumer call successfully matched (positive signal for the PR
    /// comment), and the third captures the structured producer→consumer
    /// edges (consumed only by the eval projection).
    #[cfg(test)]
    fn analyze_matches_with_mount_graph(&self, mount_graph: &MountGraph) -> MatcherOutput {
        self.http_matches(mount_graph).0
    }

    /// [`Self::analyze_matches_with_mount_graph`], with every call that
    /// lands in a `missing_endpoint` listed as unpaired (carrick#3092).
    fn http_matches(
        &self,
        mount_graph: &MountGraph,
    ) -> (MatcherOutput, crate::pr_baseline::RunUnpaired) {
        /// A wrong-verb call group awaiting resolution. Producers hold
        /// `(EXPECTED_METHOD, suppression key, declared full_path)` for every
        /// exact-path producer; resolution is deferred to after the call loop
        /// because "prefer an unverified producer" needs the complete
        /// verified set.
        #[derive(Default)]
        struct MismatchCandidate {
            call_sites: BTreeSet<String>,
            producers: Vec<(String, String, String)>,
            /// Which layer stated each consumer call folded into this
            /// candidate, for the finding's `edge_source` (cloud#599). Only
            /// calls the scan holds a data-call row for; a `None` here is a
            /// held row that states no source.
            consumer_sources: Vec<Option<crate::agents::file_analyzer_agent::ResolutionSource>>,
            /// A call in this group has no data-call row at its location, so
            /// the scan cannot state its source at all (carrick#1754).
            consumer_unheld: bool,
        }

        // Grouped accumulators, BTree-keyed so same-target call sites collapse
        // into one finding and the emitted order is deterministic.
        // (METHOD, path) → call sites.
        let mut missing: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        // (METHOD, consumer path) → wrong-verb candidate.
        let mut mismatch_candidates: BTreeMap<(String, String), MismatchCandidate> =
            BTreeMap::new();
        // (env_var, METHOD, path) → call sites.
        let mut env_var_calls: BTreeMap<(String, String, String), BTreeSet<String>> =
            BTreeMap::new();
        // The single producer each method-mismatch finding names: suppressed
        // from the orphan list so a wrong-verb call reports once, as a risk —
        // not as a missing+orphaned pair. Its exact-path siblings keep their
        // own verified/orphaned classification.
        let mut method_mismatched_producers: HashSet<String> = HashSet::new();
        // Structured producer→consumer edges for the eval projection.
        let mut cross_repo_matches: Vec<CrossRepoMatch> = Vec::new();
        // Shared-external-contract groups (#379): (METHOD, path) → (repo ids,
        // call sites) for matches whose "producer" side is itself call-site
        // evidence — no one in the pair defines the route, so the repos merely
        // encode the same externally-served contract. BTree-keyed for
        // deterministic emission; reported as one group finding per contract,
        // with no producer/consumer roles.
        type SharedGroup = (BTreeSet<String>, BTreeSet<String>);
        let mut shared_contract_groups: BTreeMap<(String, String), SharedGroup> = BTreeMap::new();

        // Consumer id lookup: a call's `(METHOD, canonical_path, file_location)`
        // → owning `service_name ?? repo_name` id — the SAME id convention the
        // producer side resolves through `endpoint.service_name ??
        // endpoint.repo_name`, so both sides of an edge join on one identity
        // (#368; a repo-only consumer id left monorepo rows asymmetric).
        // `merge_from_repos` tags each merged data call with its repo and
        // service; `self.calls` carry only `(key, file_path)`, so this
        // re-attaches the identity at the matching site. Keyed on `canonical_path` (NOT
        // the raw `target_url`) because that is exactly the path the matcher looks
        // up with — `self.calls[].key` is `OperationKey::http(method,
        // canonical_path)`, so `build_cross_repo_match`'s `target` is the bare
        // canonical path. Keying on the raw `${ENV}/path` here would never join
        // (they diverge whenever the host base is stripped). Keyed on the full
        // triple because two calls in one file can share a canonical path.
        let consumer_repo_by_call: HashMap<(String, String, String), String> = mount_graph
            .get_data_calls()
            .iter()
            .filter_map(|c| {
                c.service_name.as_ref().or(c.repo_name.as_ref()).map(|id| {
                    (
                        (
                            c.method.to_uppercase(),
                            c.canonical_path.clone(),
                            c.file_location.clone(),
                        ),
                        id.clone(),
                    )
                })
            })
            .collect();

        // Which layer stated each consumer call, keyed the way
        // `apply_pair_outcomes` keys a call site, and each producer row's
        // source keyed by the `METHOD:path` id the matcher already uses.
        // Both feed `EdgeSource::fold` (cloud#599).
        let consumer_source_by_call: HashMap<
            (String, u32),
            Option<crate::agents::file_analyzer_agent::ResolutionSource>,
        > = mount_graph
            .get_data_calls()
            .iter()
            .map(|c| (consumer_identity(&c.file_location), c.resolution_source))
            .collect();
        let mut producer_sources_by_key: HashMap<
            String,
            Vec<Option<crate::agents::file_analyzer_agent::ResolutionSource>>,
        > = HashMap::new();
        for endpoint in mount_graph.get_resolved_endpoints() {
            // Route definitions only, matching the `path_matches` filter that
            // picks the producer a wrong-verb risk names: a call-site-evidence
            // entry is not a producer (#379).
            if endpoint.evidence != carrick_match::MatchEvidence::RouteDefinition {
                continue;
            }
            producer_sources_by_key
                .entry(format!("{}:{}", endpoint.method, endpoint.full_path))
                .or_default()
                .push(endpoint.resolution_source);
        }

        // Track which endpoints have been matched
        let mut matched_endpoints: HashSet<String> = HashSet::new();
        // Each call that lands in `missing`, keyed as a matched call's edge
        // would key it (carrick#3092).
        let mut unpaired_calls: Vec<crate::pr_baseline::UnpairedCall> = Vec::new();

        // Deduplicate calls
        let mut unique_calls = Vec::new();
        let mut seen_calls = HashSet::new();
        for call in &self.calls {
            // A claim row whose base the resolver could not read pairs with
            // nothing, as an external call does: stored and shown, never
            // paired and never a finding (`house_claims::row_may_pair`).
            if !crate::house_claims::row_may_pair(call.claim.as_ref()) {
                continue;
            }
            // Drop HTTP calls whose target is not a real outgoing-call shape.
            // The file-analyzer LLM sometimes emits SDK ops, bare identifiers,
            // or member expressions as a call target (e.g. `DynamoDB:PutItem`,
            // `res.json()`); those never match a producer and would otherwise
            // flood the report as "missing endpoints" / env-var suggestions.
            // Non-HTTP operations (GraphQL/Socket) are keyed exactly and handled
            // by their own matchers, so this route-shape gate only applies to HTTP.
            // A procedure call (carrick#3186) states no path: its
            // procedure is what it calls, paired below by that key.
            if let Some((_, target)) = call.key.as_http()
                && call.procedure.is_none()
                && !is_valid_route_shape(target)
            {
                debug!("Skipping call with non-route value: {}", call.key);
                continue;
            }
            // Every query call of a file shares the key `http|GET|`: the
            // procedure is part of what tells two calls apart.
            let key = format!(
                "{}:{}{}",
                call.key.canonical(),
                call.file_path.display(),
                crate::mount_graph::procedure_suffix(call.procedure.as_ref())
            );
            if seen_calls.insert(key) {
                unique_calls.push(call);
            }
        }

        // Create URL normalizer once for all calls
        let normalizer = UrlNormalizer::new(&self.config);
        let call_bases = bases_by_call(mount_graph);
        // Every route in every service, indexed once for the whole call loop.
        let pool = mount_graph.http_pairing_pool();
        let pool_endpoints = mount_graph.get_resolved_endpoints();

        // For each call, try to find matching endpoint using mount graph.
        // This is the HTTP matcher: non-HTTP operations are dispatched to
        // their own matchers and skipped here.
        for call in &unique_calls {
            let Some((method, target)) = call.key.as_http() else {
                continue;
            };
            // A procedure call pairs by its procedure alone (carrick-match's
            // procedure arm), before any reading of its empty target: a
            // matched procedure is an edge, and one no row serves is no
            // missing endpoint.
            if let Some(procedure) = &call.procedure {
                let pairing = pool.pair(&carrick_match::Call {
                    service: consumer_repo_by_call
                        .get(&(
                            method.to_uppercase(),
                            target.to_string(),
                            call.file_path.display().to_string(),
                        ))
                        .cloned()
                        .unwrap_or_default(),
                    protocol: "http".to_string(),
                    method: Some(method.to_string()),
                    path: Some(target.to_string()),
                    procedure: Some(procedure.clone()),
                    ..Default::default()
                });
                // No row serves the procedure: never a missing endpoint, but
                // kept for the lost-pairing marking, which writes a row only
                // when main paired this very call site with a route the PR
                // removed (carrick#3778). Its label is the removed route's.
                if pairing.winners.is_empty()
                    && let Some(service) = consumer_repo_by_call.get(&(
                        method.to_uppercase(),
                        target.to_string(),
                        call.file_path.display().to_string(),
                    ))
                {
                    let site = strip_ci_workspace_prefix(&call.file_path.display().to_string())
                        .to_string();
                    unpaired_calls.push(crate::pr_baseline::UnpairedCall {
                        service: service.clone(),
                        key: OperationKey::http(method, target.to_string()).canonical(),
                        file: location_file(&site),
                        method: method.to_string(),
                        path: String::new(),
                        sites: vec![site],
                        source: consumer_source_by_call
                            .get(&consumer_identity(&call.file_path.display().to_string()))
                            .copied()
                            .flatten(),
                        held_open: false,
                        held_by: Vec::new(),
                        procedure: true,
                    });
                }
                for winner in &pairing.winners {
                    let endpoint = &pool_endpoints[winner.producer];
                    matched_endpoints.insert(format!(
                        "{}:{}{}",
                        endpoint.method,
                        endpoint.full_path,
                        crate::dispatch::Dispatch::key_suffix(endpoint.dispatch.as_ref())
                    ));
                    if let Some(edge) = Self::build_cross_repo_match(
                        call,
                        method,
                        target,
                        target,
                        endpoint,
                        &consumer_repo_by_call,
                    ) {
                        cross_repo_matches.push(edge);
                    }
                }
                continue;
            }
            // Rendered, not joined: `call_site` feeds the missing-endpoint,
            // wrong-verb, shared-contract and env-var rows. Blobs uploaded
            // before paths were relativized at the source carry the runner
            // checkout, so strip it here. The compat-verdict join keys below
            // (`consumer_location`, `consumer_repo_by_call`) deliberately keep
            // the stored text: their other side is the manifest's
            // `consumer_file`, which is not stripped, and stripping one side
            // would break the join.
            let call_site =
                strip_ci_workspace_prefix(&call.file_path.display().to_string()).to_string();

            // Env-var base URLs (framework-agnostic; smarter detection avoids
            // false positives on path parameters) look up by their canonical
            // `ENV_VAR:` route; everything else looks up the raw target.
            let (lookup_url, miss_path);
            let env_var_name = call_env_var(
                &call_bases,
                &call.key.canonical(),
                &call.file_path.display().to_string(),
                target,
            );
            let is_env_route = env_var_name.is_some();
            // A call whose key opens on an interpolated origin the AST stated
            // no base for names no host to look up and no variable to report:
            // it is neither an env-var finding nor a missing endpoint.
            if !is_env_route && opens_on_interpolated_origin(target) {
                continue;
            }
            if let Some(env_var_name) = env_var_name {
                let normalized_path = normalizer.extract_path(target);
                let canonical_env_var_route =
                    format!("ENV_VAR:{}:{}", env_var_name, normalized_path);

                if self.config.is_external_call(&canonical_env_var_route) {
                    continue;
                }
                if !self.config.is_internal_call(&canonical_env_var_route) {
                    env_var_calls
                        .entry((env_var_name, method.to_string(), normalized_path))
                        .or_default()
                        .insert(call_site);
                    continue;
                }
                lookup_url = canonical_env_var_route;
                miss_path = normalized_path;
            } else {
                lookup_url = target.to_string();
                miss_path = normalizer.extract_path(target);
            }
            // This call as a `missing_endpoint` holds it: the consumer side a
            // matched edge names (`build_cross_repo_match`), and the label
            // and site the row carries.
            let unpaired = |held_by: Option<Vec<String>>| {
                let normalized_path = if is_env_route {
                    miss_path.clone()
                } else {
                    normalizer.normalize(&lookup_url).path
                };
                let service = consumer_repo_by_call.get(&(
                    method.to_uppercase(),
                    target.to_string(),
                    call.file_path.display().to_string(),
                ))?;
                Some(crate::pr_baseline::UnpairedCall {
                    service: service.clone(),
                    key: OperationKey::http(method, normalized_path).canonical(),
                    file: location_file(&call_site),
                    method: method.to_string(),
                    path: miss_path.clone(),
                    sites: vec![call_site.clone()],
                    source: consumer_source_by_call
                        .get(&consumer_identity(&call.file_path.display().to_string()))
                        .copied()
                        .flatten(),
                    held_open: held_by.is_some(),
                    held_by: held_by.unwrap_or_default(),
                    procedure: false,
                })
            };

            // External targets, and a URL that was one opaque variable we
            // could not resolve (e.g. `${url}`), name no path to pair:
            // reporting them produces bogus "missing endpoint" noise.
            //
            // So is a literal host no service declares internal: a third
            // party, not a pair, a gap or a wrong verb (carrick#3468). A host
            // any service declares internal still pairs by its path, because
            // this normalizer reads the merged config.
            let normalized = normalizer.normalize(&lookup_url);
            if normalized.is_external
                || normalized.is_unresolved
                || normalizer.outside_origin(&lookup_url).is_some()
            {
                continue;
            }
            // The env-var edge keys on the extracted path (identical to the
            // pre-typed matcher); the plain edge re-normalizes the raw target.
            let normalized_path = if is_env_route {
                miss_path.clone()
            } else {
                normalized.path
            };
            // Which producers this call reaches, and what the call is to the
            // routes as a whole, is `carrick_match`'s one pairing rule
            // (carrick#3496): a call path with no literal segment pairs with
            // nothing (#537); the routes whose method serves the call are
            // ranked and only the most literal are kept (#381), so a
            // catch-all never shadows a concrete route and a route that
            // agrees on no literal (`GET /*`) routes the call without
            // pairing; each kept route answers for the dispatch case the
            // call states (carrick#831); and the answers decide the call
            // (carrick#2048). The cloud's MCP tools still run their own copy
            // of this rule until #3496 slice 4 moves them onto the same
            // pool over wasm.
            let pairing = pool.pair(&carrick_match::Call {
                service: consumer_repo_by_call
                    .get(&(
                        method.to_uppercase(),
                        target.to_string(),
                        call.file_path.display().to_string(),
                    ))
                    .cloned()
                    .unwrap_or_default(),
                protocol: "http".to_string(),
                method: Some(method.to_string()),
                path: Some(normalized_path.clone()),
                dispatch: crate::dispatch::Dispatch::key_of(call.dispatch.as_ref()),
                ..Default::default()
            });
            for routed in &pairing.routed {
                if matches!(
                    routed.verdict,
                    carrick_match::MatchVerdict::DispatchValueUnknown
                        | carrick_match::MatchVerdict::DispatchValueMismatch
                ) {
                    let endpoint = &pool_endpoints[routed.producer];
                    debug!(
                        "Dispatch case declined {} {} for {}: {:?}",
                        endpoint.method, endpoint.full_path, call_site, routed.verdict
                    );
                }
            }

            match pairing.outcome {
                // #537: the consumer's own path never resolved to a literal
                // segment (`/*`, a wholly-interpolated template, empty). The
                // call names no operation, so no producer may claim it, and
                // a catch-all producer would otherwise route every one of
                // them. Report it UNMATCHED: the reason is the extraction gap
                // on this side, not the absence of a producer.
                //
                // Or the call states a dispatch value no case of the route
                // answers (carrick#831): recorded UNMATCHED for the same
                // reason, or it matched nothing and is reported nowhere.
                carrick_match::PairOutcome::UnknownCallPath
                | carrick_match::PairOutcome::NoCaseAnswers => {
                    unpaired_calls.extend(unpaired(None));
                    missing
                        .entry((method.to_string(), miss_path))
                        .or_default()
                        .insert(call_site);
                }
                // #381: the best route agrees on no literal (a wildcard-only
                // or param-only producer absorbing an arbitrary call). The
                // call is ROUTED, so it is not a missing endpoint, but not
                // MATCHED: no verified mark, no cross-repo edge.
                //
                // `ProcedureUnserved`: the call names a procedure no row
                // serves. A reading gap or an unindexed service, never a
                // missing endpoint. A procedure call pairs above and never
                // reaches here.
                //
                // A call held only by routes whose literals it leaves to its
                // placeholders is kept for the lost-pairing marking
                // (carrick#4277); the edges and findings are unchanged.
                carrick_match::PairOutcome::NoLiteralAgreement
                | carrick_match::PairOutcome::ProcedureUnserved => {
                    if pairing.held_by_open_literals_only() {
                        unpaired_calls
                            .extend(unpaired(Some(held_by_routes(&pairing, pool_endpoints))));
                    }
                }
                carrick_match::PairOutcome::Matched
                | carrick_match::PairOutcome::RouteCaseUnknown => {
                    if pairing.held_by_open_literals_only() {
                        unpaired_calls
                            .extend(unpaired(Some(held_by_routes(&pairing, pool_endpoints))));
                    }
                    // The dispatch case is part of an operation's identity,
                    // so it is part of the consumed key: without it the nine
                    // operations behind one route are one verified endpoint,
                    // and eight of them read as consumed because a ninth was.
                    let consumed_key = |endpoint: &crate::mount_graph::ResolvedEndpoint| {
                        format!(
                            "{}:{}{}",
                            endpoint.method,
                            endpoint.full_path,
                            crate::dispatch::Dispatch::key_suffix(endpoint.dispatch.as_ref())
                        )
                    };
                    // `RouteCaseUnknown`: the call reaches a route that
                    // dispatches, and states no value its cases can be told
                    // apart by. The route exists, so this is never a missing
                    // endpoint: the call keeps an edge to the route, with its
                    // case unknown. An edge's key is the route's and holds no
                    // case, so the cases' edges for this call are one edge
                    // after `sort_dedup_cross_repo_matches`. Any case may be
                    // the one it sends, so none of them is reported as having
                    // no consumer.
                    let drawn: Vec<&crate::mount_graph::ResolvedEndpoint> = pairing
                        .winners
                        .iter()
                        .map(|winner| &pool_endpoints[winner.producer])
                        .collect();
                    for endpoint in &drawn {
                        matched_endpoints.insert(consumed_key(endpoint));
                    }
                    for endpoint in drawn {
                        let Some(edge) = Self::build_cross_repo_match(
                            call,
                            method,
                            target,
                            &normalized_path,
                            endpoint,
                            &consumer_repo_by_call,
                        ) else {
                            continue;
                        };
                        match edge.relationship {
                            carrick_match::MatchRelationship::ProducerConsumer => {
                                // A service calling its own route is a
                                // consumer of that route (carrick#1926), so
                                // the edge is kept whatever the two ids are.
                                // A pair whose two ends are one service is an
                                // ordinary edge with `producer_repo ==
                                // consumer_repo`, and that equality is its
                                // only mark. This reverses the HTTP half of
                                // #397; `analyze_exact_key_matches` still
                                // drops the same-identity pair for GraphQL,
                                // socket and pub/sub.
                                cross_repo_matches.push(edge);
                            }
                            carrick_match::MatchRelationship::SharedExternalContract => {
                                // Both sides are call-site encodings of the
                                // same external contract (#379): record group
                                // membership for the report. The edge's
                                // producer_/consumer_ fields carry no roles
                                // (see `CrossRepoMatch::relationship`); a
                                // same-repo pair (a repo re-matching its own
                                // double-extracted site) still counts toward
                                // the group but emits no self edge.
                                let (repos, sites) = shared_contract_groups
                                    .entry((method.to_string(), normalized_path.clone()))
                                    .or_default();
                                repos.insert(edge.producer_repo.clone());
                                repos.insert(edge.consumer_repo.clone());
                                sites.insert(call_site.clone());
                                // The endpoint-side entry is ITSELF a call
                                // site (that is what made the pair shared) —
                                // its source location is a group member too,
                                // so the report shows where every encoding
                                // lives, including the double-extracted one.
                                sites.insert(
                                    strip_ci_workspace_prefix(&endpoint.file_location).to_string(),
                                );
                                if edge.producer_repo != edge.consumer_repo {
                                    cross_repo_matches.push(edge);
                                }
                            }
                        }
                    }
                }
                carrick_match::PairOutcome::NoRoute => {
                    // No producer under this method — retry with an EXACT
                    // path match (param-name-agnostic, never wildcarding a
                    // param against a concrete segment) ignoring the method,
                    // to tell a wrong verb on a declared route (a contract
                    // risk) apart from a genuinely missing endpoint (a
                    // connectivity gap). A wildcard-only collision — e.g.
                    // `POST /users/:id` while `GET /users/list` is missing —
                    // stays a missing endpoint.
                    // Only route-definition evidence can back "the producer
                    // expects METHOD": a call-site-evidence entry (#379) is
                    // not a producer, so naming it here would fabricate the
                    // same role the shared-external-contract classification
                    // exists to remove.
                    let mut path_matches = mount_graph
                        .find_exact_path_matches_any_method(&lookup_url, &normalizer)
                        .unwrap_or_default();
                    path_matches.retain(|endpoint| {
                        endpoint.evidence == carrick_match::MatchEvidence::RouteDefinition
                    });
                    if path_matches.is_empty() {
                        unpaired_calls.extend(unpaired(None));
                        missing
                            .entry((method.to_string(), miss_path))
                            .or_default()
                            .insert(call_site);
                    } else {
                        let candidate = mismatch_candidates
                            .entry((method.to_string(), miss_path))
                            .or_default();
                        candidate.call_sites.insert(call_site);
                        match consumer_source_by_call
                            .get(&consumer_identity(&call.file_path.display().to_string()))
                        {
                            Some(source) => candidate.consumer_sources.push(*source),
                            // No data-call row at this call's location: a
                            // missed lookup, not a held row with no source
                            // (carrick#1754, as carrick#1735 for types).
                            None => candidate.consumer_unheld = true,
                        }
                        for endpoint in path_matches {
                            candidate.producers.push((
                                endpoint.method.to_uppercase(),
                                format!("{}:{}", endpoint.method, endpoint.full_path),
                                endpoint.full_path.clone(),
                            ));
                        }
                    }
                }
            }
        }

        // Resolve wrong-verb candidates now that the verified set is
        // complete: prefer a producer no consumer matched — the wrong verb
        // most plausibly aims at it, and it would otherwise double-report as
        // an orphan — falling back to the first in sorted order when every
        // exact-path producer is verified. Only the chosen producer is
        // suppressed from the orphan list. Keyed by the producer's DECLARED
        // path so N consumer spellings of one route collapse into one risk.
        #[derive(Default)]
        struct MethodMismatchRow {
            sites: BTreeSet<String>,
            /// Every held row the pairing rests on: the producer it names and
            /// each consumer call the scan holds a row for.
            sources: Vec<Option<crate::agents::file_analyzer_agent::ResolutionSource>>,
            /// Any consumer call folded in here had no row (carrick#1754).
            consumer_unheld: bool,
        }
        let mut method_mismatches: BTreeMap<(String, String, String), MethodMismatchRow> =
            BTreeMap::new();
        for ((method, _consumer_path), mut candidate) in mismatch_candidates {
            candidate.producers.sort();
            candidate.producers.dedup();
            let Some((expected, producer_key, declared_path)) = candidate
                .producers
                .iter()
                .find(|(_, key, _)| !matched_endpoints.contains(key))
                .or_else(|| candidate.producers.first())
                .cloned()
            else {
                continue;
            };
            // The one producer this finding names is the only producer row it
            // rests on; its exact-path siblings keep their own classification
            // and are not part of this pairing.
            let producer_sources = producer_sources_by_key
                .get(&producer_key)
                .cloned()
                .unwrap_or_default();
            method_mismatched_producers.insert(producer_key);
            let row = method_mismatches
                .entry((method, declared_path, expected))
                .or_default();
            row.sites.extend(candidate.call_sites);
            row.sources.extend(producer_sources);
            row.sources.extend(candidate.consumer_sources);
            row.consumer_unheld |= candidate.consumer_unheld;
        }

        // Findings order: risks (method mismatches) first, then gaps, then
        // advisories — mirrors the report's section order.
        let mut findings: Vec<Finding> = Vec::new();
        for (
            (method, path, expected),
            MethodMismatchRow {
                sites,
                sources,
                consumer_unheld,
            },
        ) in method_mismatches
        {
            // A call the scan holds no row for is a side it cannot see, so
            // the pairing is not a fact: a candidate, as a model row would
            // make it (carrick#1754). Not the fold's silence, which is a held
            // row that states no source and stays unstated, and enforced.
            let edge_source = if consumer_unheld {
                Some(crate::findings::EdgeSource::Candidate)
            } else {
                crate::findings::EdgeSource::fold(sources)
            };
            // The producer this verb misses and the verb the consumers send:
            // the matcher's own row key, and the pairing a PR run compares
            // with main's on (carrick-cloud#1369). Which files send it is
            // compared per call site, so it is not in the key.
            let pair = format!("{expected} {path}~{method}");
            findings.push(
                Finding::method_mismatch(method, path, None, sites.into_iter().collect(), expected)
                    .with_pair(Some(pair))
                    .with_edge_source(edge_source)
                    // A wrong verb on a declared route is a routing fact; no type
                    // verdict bears on it, which is not the same as one that could
                    // not be reached (cloud#599).
                    .with_verdict_state(Some(crate::findings::VerdictState::NotChecked)),
            );
        }
        for ((method, path), sites) in missing {
            findings.push(Finding::missing_endpoint(
                method,
                path,
                None,
                sites.into_iter().collect(),
            ));
        }

        // Find orphaned endpoints (not matched by any call), and capture
        // verified matches as (method, path, provenance) tuples for the
        // formatter.
        let mut verified: Vec<VerifiedEndpointEntry> = Vec::new();
        for endpoint in mount_graph.get_resolved_endpoints() {
            // Call-site-evidence entries are not producers (#379): matched or
            // not, they are neither "verified endpoints" (nothing was served)
            // nor "orphaned endpoints" (nothing was defined). Their matches
            // surface as shared-external-contract groups instead.
            if endpoint.evidence == carrick_match::MatchEvidence::CallSite {
                continue;
            }
            // Same key the match loop inserted, dispatch case and all
            // (carrick#831): eight unconsumed operations behind a route whose
            // ninth is consumed are eight orphans, not silence.
            let key = format!(
                "{}:{}{}",
                endpoint.method,
                endpoint.full_path,
                crate::dispatch::Dispatch::key_suffix(endpoint.dispatch.as_ref())
            );
            if matched_endpoints.contains(&key) {
                verified.push(
                    VerifiedEndpointEntry::new(
                        endpoint.method.clone(),
                        endpoint.full_path.clone(),
                        endpoint.provenance,
                    )
                    .with_dispatch(endpoint.dispatch.clone()),
                );
            } else if !method_mismatched_producers.contains(&key)
                && !carrick_match::is_catch_all_path(&endpoint.full_path)
                && carrick_match::path_literal_specificity(&endpoint.full_path) > 0
            {
                // A producer already surfaced in a method-mismatch risk is
                // neither verified nor re-reported as orphaned. Nor is a
                // catch-all mount (`/*`, `/api/**`) or a route with no
                // literal segment at all (`/:slug`): those absorb calls by
                // design (#381), so "no consumer matched" is not a meaningful
                // observation — they are routing infrastructure, not an
                // unconsumed contract.
                findings.push(
                    Finding::orphaned_endpoint(
                        endpoint.method.clone(),
                        endpoint.full_path.clone(),
                        // Prefer the monorepo service name, falling back to the repo
                        // (matches the cloud's service_name ?? repo_name convention).
                        endpoint
                            .service_name
                            .clone()
                            .or_else(|| endpoint.repo_name.clone()),
                    )
                    .with_producer_provenance(endpoint.provenance)
                    .with_view_module(endpoint.view_module),
                );
            }
        }
        for ((env_var, method, path), sites) in env_var_calls {
            findings.push(Finding::env_var_call(
                method,
                path,
                env_var,
                sites.into_iter().collect(),
            ));
        }
        // Shared-external-contract groups (#379): only groups spanning ≥2
        // repos are reported — "N repos encode the same external contract" is
        // signal; a single repo's own encoding (every SDK operation would
        // qualify) is noise, and unattributed single-repo runs collect no repo
        // ids at all.
        for ((method, path), (repos, sites)) in shared_contract_groups {
            if repos.len() < 2 {
                continue;
            }
            findings.push(Finding::shared_external_contract(
                method,
                path,
                repos.into_iter().collect(),
                sites.into_iter().collect(),
            ));
        }
        sort_dedup_verified(&mut verified);

        // Deterministic order for the projection (mirrors verified.sort()): the
        // matcher iterates calls/endpoints in a non-deterministic order, so sort
        // and dedup the captured edges on their identity tuple. The non-HTTP
        // edges added later in `get_results` are re-sorted there over the
        // combined set, so this is the HTTP-only first pass.
        sort_dedup_cross_repo_matches(&mut cross_repo_matches);

        (
            (findings, verified, cross_repo_matches),
            crate::pr_baseline::RunUnpaired {
                calls: unpaired_calls,
                receivers: Vec::new(),
            },
        )
    }

    /// Build a [`CrossRepoMatch`] from a matched consumer call + producer
    /// endpoint. Both sides carry the `service_name ?? repo_name` id (#368).
    /// Returns `None` only when the consumer cannot be attributed (no
    /// `service_name`/`repo_name` tag in the merged graph for this call) — an
    /// edge without both ids is not useful to the scorer.
    ///
    /// `match_score` is `1.0`: every edge captured here is an exact
    /// normalized-key match (there is no finer scorer yet). `type_compatible`
    /// is left `None` here; `get_results` overlays the per-endpoint compat
    /// verdict after type checking has (or has not) run.
    fn build_cross_repo_match(
        call: &ApiEndpointDetails,
        method: &str,
        target: &str,
        normalized_consumer_path: &str,
        endpoint: &crate::mount_graph::ResolvedEndpoint,
        consumer_repo_by_call: &HashMap<(String, String, String), String>,
    ) -> Option<CrossRepoMatch> {
        let producer_repo = endpoint
            .service_name
            .clone()
            .or_else(|| endpoint.repo_name.clone())?;
        let lookup_key = (
            method.to_uppercase(),
            target.to_string(),
            call.file_path.display().to_string(),
        );
        let consumer_repo = consumer_repo_by_call.get(&lookup_key).cloned()?;

        let producer_key = OperationKey::http(&endpoint.method, endpoint.full_path.clone());
        let consumer_key = OperationKey::http(method, normalized_consumer_path.to_string());

        Some(CrossRepoMatch {
            producer_repo,
            producer_key: producer_key.canonical(),
            consumer_repo,
            consumer_key: consumer_key.canonical(),
            // Classified by evidence kind (#379): the consumer side is always
            // a call site here; the producer side is whatever evidence backs
            // the matched endpoint entry.
            relationship: carrick_match::classify_relationship(
                endpoint.evidence,
                carrick_match::MatchEvidence::CallSite,
            ),
            // The consumer call's source location — the per-pair join key for the
            // compat verdict (#260). Shares the consumer manifest entry's source
            // (both come from this call's `file_location`), so the overlay can
            // attribute the outcome's consumer location to THIS edge.
            consumer_location: Some(call.file_path.display().to_string()),
            match_score: 1.0,
            type_compatible: None,
            type_verdict: None,
            mismatch_reason: None,
            producer_provenance: endpoint.provenance,
        })
    }

    /// Match consumers against producers of a protocol whose operations have
    /// exact key identity (GraphQL fields, socket events, pub/sub topics) — no
    /// URL or mount hierarchy to normalize. Returns `(findings, verified,
    /// cross_repo_matches)`.
    ///
    /// Which producer rows a call pairs with is
    /// [`carrick_match::PairingPool::pair`] (carrick#3496): keys equal and
    /// [`carrick_match::names_pair`] allows it, so a name scoped to one
    /// service pairs only inside it, and two namespaces never pair
    /// (carrick#1663). A row that states no `name_scope` adds no restriction,
    /// so an index written before the field pairs as it did. The cloud's MCP
    /// tools still run their own copy of the name-scope rule until #3496
    /// slice 4 moves them onto the same pool over wasm.
    ///
    /// If no producer of the protocol is indexed anywhere, consumers are
    /// skipped silently: the producing service may simply not be scanned,
    /// and guessing would create false "missing endpoint" noise. Unconsumed
    /// producers are reported as orphans, the same soft signal REST orphans
    /// get.
    ///
    #[cfg(test)]
    fn analyze_exact_key_matches(&self, protocol: crate::operation::Protocol) -> MatcherOutput {
        self.exact_key_matches(protocol).0
    }

    /// [`Self::analyze_exact_key_matches`], with every call no producer row
    /// pairs with and every producer row no call pairs with listed as
    /// unpaired (carrick#3092). The calls of a protocol with no producer at
    /// all are listed too: a PR that removes the last one leaves calls a
    /// pairing on main answered.
    fn exact_key_matches(
        &self,
        protocol: crate::operation::Protocol,
    ) -> (MatcherOutput, crate::pr_baseline::RunUnpaired) {
        let producers: Vec<&ApiEndpointDetails> = self
            .endpoints
            .iter()
            .filter(|endpoint| endpoint.key.protocol() == protocol)
            .collect();
        let no_producer = producers.is_empty();
        let mut unpaired = crate::pr_baseline::RunUnpaired::default();
        // The producer rows, indexed once: a winner's `producer` is its index
        // in `producers`. Several rows can legitimately share one key (two
        // services exposing the same GraphQL field, several listeners for one
        // socket event), and the pool's name-scope rule decides, row by row,
        // which of them a call pairs with (carrick#3496).
        let pool = carrick_match::PairingPool::new(
            producers
                .iter()
                .map(|endpoint| endpoint.exact_key_producer())
                .collect(),
        );

        // (label, name) → call sites, BTree-keyed so same-op call sites
        // collapse into one finding in deterministic order.
        let mut missing: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        let mut cross_repo_matches: Vec<CrossRepoMatch> = Vec::new();
        // Whether some call pairs with each producer row.
        let mut paired = vec![false; producers.len()];
        let mut seen_calls = HashSet::new();
        for call in &self.calls {
            if call.key.protocol() != protocol {
                continue;
            }
            // As the HTTP loop: an unresolved claim row pairs with nothing.
            if !crate::house_claims::row_may_pair(call.claim.as_ref()) {
                continue;
            }
            // One call per site. The call's service and scope are part of the
            // site: the name-scope rule pairs by them, so neither another
            // service's call at the same repo-relative path nor another kind of
            // id on the same line decides this one.
            let dedup = (
                format!("{}:{}", call.key.canonical(), call.file_path.display()),
                call.service_id(),
                call.name_scope.as_ref(),
            );
            if !seen_calls.insert(dedup) {
                continue;
            }
            let pairs_with: Vec<usize> = pool
                .pair(&call.exact_key_call())
                .winners
                .iter()
                .map(|winner| winner.producer)
                .collect();
            if pairs_with.is_empty() {
                let (label, name) = call.key.display_labels();
                let site =
                    strip_ci_workspace_prefix(&call.file_path.display().to_string()).to_string();
                if let Some(service) = call.service_id() {
                    unpaired.calls.push(crate::pr_baseline::UnpairedCall {
                        service: service.to_string(),
                        key: call.key.canonical(),
                        file: location_file(&site),
                        method: label.clone(),
                        path: name.clone(),
                        sites: vec![site.clone()],
                        source: call.resolution_source,
                        held_open: false,
                        held_by: Vec::new(),
                        procedure: false,
                    });
                }
                missing.entry((label, name)).or_default().insert(site);
                continue;
            }
            // Producer repo ids (service_name ?? repo_name) of the rows this
            // call pairs with, so the pair can be attributed for a
            // `CrossRepoMatch`. A row with no repo identity yields no edge (the
            // same guard the HTTP path applies). Collect ALL distinct producer
            // repos (a `BTreeMap` for deterministic order) and emit one edge per
            // producer↔consumer pair, rather than arbitrarily keeping the first
            // by iteration order. Each repo carries the producer's provenance;
            // when one repo has several paired rows, route-wins
            // (`EndpointProvenance::min`, #380).
            let mut producer_repos: BTreeMap<&str, crate::operation::EndpointProvenance> =
                BTreeMap::new();
            for &index in &pairs_with {
                paired[index] = true;
                let producer = producers[index];
                if let Some(repo) = producer.service_id() {
                    producer_repos
                        .entry(repo)
                        .and_modify(|provenance| {
                            *provenance = (*provenance).min(producer.provenance)
                        })
                        .or_insert(producer.provenance);
                }
            }
            // Emit the cross-repo edge. Exact-key protocols share one key on
            // both sides, so producer_key == consumer_key. For sockets the
            // producer is the listener (an endpoint) and the consumer is the
            // emitter (a call); this attribution follows directly from which
            // side the op sits on. `type_compatible` is left `None` —
            // `overlay_compat_verdicts` fills it in if compat ran.
            let Some(consumer_repo) = call.service_id() else {
                continue;
            };
            let canonical = call.key.canonical();
            for (producer_repo, producer_provenance) in producer_repos {
                // Same-repo publisher↔subscriber (or listener↔emitter) is an
                // intra-repo self-loop, not a cross-repo contract edge. Drop it
                // structurally on repo identity alone (never on topic-name or
                // library patterns) so a dead-letter retry loop or any
                // in-process fan-out doesn't surface as a self-match. A key that
                // OTHER repos also participate on still emits its genuine
                // cross-repo edges — only the producer==consumer pair is
                // skipped.
                if producer_repo == consumer_repo {
                    continue;
                }
                cross_repo_matches.push(CrossRepoMatch {
                    producer_repo: producer_repo.to_string(),
                    producer_key: canonical.clone(),
                    consumer_repo: consumer_repo.to_string(),
                    consumer_key: canonical.clone(),
                    // Exact-key producers are definition-side entries (SDL
                    // root fields, socket listeners, pub/sub subscribers), so
                    // the pair is a real producer/consumer edge.
                    relationship: carrick_match::classify_relationship(
                        carrick_match::MatchEvidence::RouteDefinition,
                        carrick_match::MatchEvidence::CallSite,
                    ),
                    // Exact-key protocols (GraphQL/socket) ARE type-checked,
                    // so this consumer location feeds the compat overlay
                    // (`apply_pair_outcomes`) and also keeps the dedup
                    // identity precise.
                    consumer_location: Some(call.file_path.display().to_string()),
                    match_score: 1.0,
                    type_compatible: None,
                    type_verdict: None,
                    mismatch_reason: None,
                    producer_provenance,
                });
            }
        }
        if no_producer {
            return ((Vec::new(), Vec::new(), Vec::new()), unpaired);
        }

        let mut findings: Vec<Finding> = missing
            .into_iter()
            .map(|((label, name), sites)| {
                Finding::missing_endpoint(label, name, None, sites.into_iter().collect())
            })
            .collect();
        // One verified entry for a key some call pairs with a row of, and one
        // orphan for a key with a row no call pairs with, each carrying the
        // provenance of the first such row. Without a stated scope every row
        // of a key is paired or none is, so a key is one or the other; with
        // one, a task and a stream sharing a name can be both.
        let mut verified = Vec::new();
        let mut seen_verified = HashSet::new();
        let mut seen_orphans = HashSet::new();
        for (index, endpoint) in producers.iter().enumerate() {
            if !paired[index]
                && let Some(service) = endpoint.service_id()
            {
                let (label, name) = endpoint.key.display_labels();
                unpaired
                    .receivers
                    .push(crate::pr_baseline::UnpairedReceiver {
                        service: service.to_string(),
                        key: endpoint.key.canonical(),
                        method: label,
                        path: name,
                        sites: vec![
                            strip_ci_workspace_prefix(&endpoint.file_path.display().to_string())
                                .to_string(),
                        ],
                        source: endpoint.resolution_source,
                    });
            }
            let first = if paired[index] {
                seen_verified.insert(&endpoint.key)
            } else {
                seen_orphans.insert(&endpoint.key)
            };
            if !first {
                continue;
            }
            let (label, name) = endpoint.key.display_labels();
            if paired[index] {
                verified.push(VerifiedEndpointEntry::new(label, name, endpoint.provenance));
            } else {
                // GraphQL/socket producers are not repo-tagged at this layer, so
                // the owning service is unknown.
                findings.push(
                    Finding::orphaned_endpoint(label, name, None)
                        .with_producer_provenance(endpoint.provenance),
                );
            }
        }
        sort_dedup_verified(&mut verified);

        ((findings, verified, cross_repo_matches), unpaired)
    }

    pub fn compute_full_paths_for_endpoint(
        endpoint: &ApiEndpointDetails,
        mounts: &[Mount],
        _apps: &std::collections::HashMap<String, AppContext>,
    ) -> Vec<String> {
        let mut results = Vec::new();

        // Defensive: skip endpoints with no owner
        let mut owner = match &endpoint.owner {
            Some(owner) => owner.clone(),
            None => return results,
        };

        // Mount-prefix resolution only applies to HTTP routes
        let Some((_, route)) = endpoint.key.as_http() else {
            return results;
        };
        let mut path = route.to_string();
        let mut visited = std::collections::HashSet::new();

        // Walk up the mount chain, prepending prefixes
        loop {
            // Prevent cycles
            if !visited.insert(owner.clone()) {
                break;
            }

            // Find the mount where this owner is the child
            if let Some(mount) = mounts.iter().find(|m| m.child == owner) {
                // Prepend the prefix
                path = join_prefix_and_path(&mount.prefix, &path);
                // Move up to the parent
                owner = mount.parent.clone();
                // If the parent is an app, we're done
                if let OwnerType::App(_) = owner {
                    results.push(path.clone());
                    break;
                }
            } else {
                // If owner is an app, just push the path
                if let OwnerType::App(_) = owner {
                    results.push(path.clone());
                }
                // No more parents, stop
                break;
            }
        }

        results
    }

    pub fn resolve_all_endpoint_paths(
        &self,
        endpoints: &[ApiEndpointDetails],
        mounts: &[Mount],
        apps: &std::collections::HashMap<String, AppContext>,
    ) -> Vec<ApiEndpointDetails> {
        let mut new_endpoints = Vec::new();
        for endpoint in endpoints {
            let Some((method, _)) = endpoint.key.as_http() else {
                new_endpoints.push(endpoint.clone());
                continue;
            };
            let method = method.to_string();
            let full_paths = Self::compute_full_paths_for_endpoint(endpoint, mounts, apps);
            for path in full_paths {
                let mut ep = endpoint.clone();
                ep.key = OperationKey::http(&method, path);
                new_endpoints.push(ep);
            }
        }
        new_endpoints
    }

    pub fn get_results(&self) -> ApiAnalysisResult {
        // Framework-agnostic analysis using mount graph (required)
        let mount_graph = self.mount_graph.as_ref()
            .expect("Mount graph must be set before calling get_results(). This is a framework-agnostic requirement.");

        let ((matcher_findings, mut verified_endpoints, mut cross_repo_matches), mut unpaired) =
            self.http_matches(mount_graph);
        // Findings order mirrors the report: contract risks first (type
        // mismatches, then the matchers' method mismatches), then gaps, then
        // advisories.
        let mut findings = self.get_type_mismatch_findings();
        findings.extend(matcher_findings);
        for protocol in [
            crate::operation::Protocol::Graphql,
            crate::operation::Protocol::Websocket,
            crate::operation::Protocol::Pubsub,
        ] {
            let (
                (protocol_findings, protocol_verified, protocol_cross_repo_matches),
                protocol_unpaired,
            ) = self.exact_key_matches(protocol);
            findings.extend(protocol_findings);
            verified_endpoints.extend(protocol_verified);
            cross_repo_matches.extend(protocol_cross_repo_matches);
            unpaired.calls.extend(protocol_unpaired.calls);
            unpaired.receivers.extend(protocol_unpaired.receivers);
        }
        // Route-wins per (method, path) over the combined HTTP + non-HTTP set.
        sort_dedup_verified(&mut verified_endpoints);
        // Re-sort/dedup over the combined HTTP + non-HTTP edge set so the final
        // ordering is stable regardless of which matcher produced an edge.
        sort_dedup_cross_repo_matches(&mut cross_repo_matches);
        // Sorted by package so the findings (and the eval projection's source
        // data) don't inherit HashMap iteration order.
        let mut dependency_conflicts = self.analyze_dependencies();
        dependency_conflicts.sort_by(|a, b| a.package_name.cmp(&b.package_name));
        findings.extend(dependency_conflicts.iter().map(dependency_conflict_finding));
        // Collapse byte-identical rows (#334) after every source has appended;
        // order-preserving, so the risks-then-gaps-then-advisories report
        // ordering above survives.
        dedup_findings(&mut findings);

        // Overlay the per-pair type-compat verdict onto the captured edges. The
        // verdict is keyed by the producer's (METHOD, full_path) AND the consumer's
        // source location, so each (producer, consumer) edge gets its own verdict
        // rather than sharing the producer's first verdict across all consumers
        // (#260).
        //
        // `type_compatible` stays `None` when compat was not evaluated (no
        // sidecar, so no pair outcomes were computed). This `None` is
        // load-bearing: the scorer must never read absent compat data as
        // "compatible".
        self.overlay_compat_verdicts(&mut cross_repo_matches);

        // Join the per-pair verdicts back onto each verified producer endpoint,
        // so the "Verified" surfaces (PR comment #455, terminal report #456) can
        // bucket rows honestly instead of blanket-claiming compiler comparison.
        // Runs AFTER the overlay so the edges carry their verdicts.
        attach_verified_type_verdicts(
            &mut verified_endpoints,
            &cross_repo_matches,
            &self.pair_directions(),
        );

        let detected_graphql_libraries = filter_graphql_libraries(&self.detected_data_fetchers);
        let graphql_operations_indexed = self
            .endpoints
            .iter()
            .chain(self.calls.iter())
            .any(|details| details.key.protocol() == crate::operation::Protocol::Graphql);

        // Canonical ordering: the analyzer collects endpoints/calls in a
        // non-deterministic order (HashMap iteration + concurrent file joins
        // upstream), so two scans of the same repo can emit the same set in a
        // different sequence. Sort here, at the single aggregation point, so
        // *every* consumer (PR comment, dashboard upload, eval projection, the
        // cassette hard gate) sees a stable order. Keyed on the canonical
        // operation key then the `<file>:<line>` location to fully disambiguate
        // same-key operations. Mirrors the adjacent `verified_endpoints.sort()`.
        // The key allocates (canonical() + owned path string), so use
        // sort_by_cached_key: it computes each element's key once, not once per
        // comparison.
        let sort_key = |d: &ApiEndpointDetails| {
            (
                d.key.canonical(),
                d.file_path.to_string_lossy().into_owned(),
            )
        };
        let mut endpoints = self.endpoints.clone();
        let mut calls = self.calls.clone();
        endpoints.sort_by_cached_key(&sort_key);
        calls.sort_by_cached_key(&sort_key);

        ApiAnalysisResult {
            endpoints,
            calls,
            findings,
            dependency_conflicts,
            verified_endpoints,
            // Filled in by the engine after cross-repo analysis: the join
            // reads the peer blobs, which the analyzer does not hold.
            sdk_edges: Vec::new(),
            sdk_unresolved: Vec::new(),
            unread_files: Vec::new(),
            detected_graphql_libraries,
            graphql_operations_indexed,
            cross_repo_matches,
            unpaired_calls: unpaired.calls,
            unpaired_producers: unpaired.receivers,
        }
    }

    /// Raw call targets for the eval projection, keyed by the same identity a
    /// consumer `ApiEndpointDetails` carries: `(canonical key, file location)`.
    /// The canonical key path is host-free by design (`consumer_call_path`
    /// strips a literal origin so the match key can join a producer route), so
    /// the raw source target (`http://comment-service/api/comments?...`) is the
    /// only place the host survives. The Tier-A scorer's `host_contains`
    /// labels assert against it; nothing in the product path reads this.
    pub fn call_raw_targets(&self) -> HashMap<(String, String), String> {
        self.mount_graph
            .as_ref()
            .map(|g| {
                g.get_data_calls()
                    .iter()
                    .map(|c| {
                        (
                            (
                                OperationKey::http(&c.method, c.canonical_path.clone()).canonical(),
                                c.file_location.clone(),
                            ),
                            c.target_url.clone(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// How each consumer call's base resolves (carrick#649), keyed exactly as
    /// [`Self::call_raw_targets`] is — `(canonical key, file location)` — so
    /// the eval projection can attach the field the persisted row carries
    /// without the mount-graph row and the projection row having to be the
    /// same type.
    pub fn call_bases(&self) -> HashMap<(String, String), crate::call_base::CallBaseResolution> {
        self.mount_graph
            .as_ref()
            .map(|g| {
                g.get_data_calls()
                    .iter()
                    .filter_map(|c| {
                        Some((
                            (
                                OperationKey::http(&c.method, c.canonical_path.clone()).canonical(),
                                c.file_location.clone(),
                            ),
                            c.base.clone()?,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What the member join could not follow for each consumer call
    /// (carrick#656), keyed exactly as [`Self::call_raw_targets`] is, so the
    /// eval projection can attach the field the persisted row carries.
    pub fn call_unfollowed_members(
        &self,
    ) -> HashMap<(String, String), crate::imported_request_member::UnfollowedMemberSites> {
        self.mount_graph
            .as_ref()
            .map(|g| {
                g.get_data_calls()
                    .iter()
                    .filter_map(|c| {
                        Some((
                            (
                                OperationKey::http(&c.method, c.canonical_path.clone()).canonical(),
                                c.file_location.clone(),
                            ),
                            c.consumers_not_resolved.clone()?,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The consumer calls a route of their own service matches
    /// (carrick#1926), keyed exactly as [`Self::call_raw_targets`] is, so the
    /// eval projection can attach the mark the persisted row carries.
    pub fn call_own_routes(&self) -> HashSet<(String, String)> {
        self.mount_graph
            .as_ref()
            .map(|g| {
                g.get_data_calls()
                    .iter()
                    .filter(|c| c.own_route)
                    .map(|c| {
                        (
                            OperationKey::http(&c.method, c.canonical_path.clone()).canonical(),
                            c.file_location.clone(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Overlay the type-compatibility verdict onto each captured cross-repo
    /// edge, keyed by the producer's `(METHOD, identity)` AND the consumer's
    /// source location — so each `(producer, consumer)` pair gets ITS OWN
    /// verdict (#260).
    ///
    /// When no pair outcomes were stored (the engine never ran `check_v2` —
    /// sidecar unavailable, or the run failed before checking), every edge
    /// keeps `type_compatible: None` (load-bearing — see [`CrossRepoMatch`]).
    fn overlay_compat_verdicts(&self, matches: &mut [CrossRepoMatch]) {
        let Some(outcomes) = self.pair_outcomes.as_ref() else {
            // Compat was not evaluated for this run — leave every edge `None`.
            return;
        };
        apply_pair_outcomes(outcomes, matches);
    }

    /// Alias -> human display name (`GET /users → Response`) from the merged
    /// manifests, for scrubbing synthetic `Endpoint_<hash>` names out of
    /// user-facing type/error strings.
    fn build_display_name_map(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for entry in &self.type_manifests {
            let type_kind = match entry.type_kind {
                crate::cloud_storage::ManifestTypeKind::Request => "request",
                crate::cloud_storage::ManifestTypeKind::Response => "response",
            };
            let display =
                crate::type_manifest::build_display_name(&entry.key, entry.role, type_kind);
            map.insert(entry.type_alias.clone(), display);
        }
        map
    }

    /// Project the incompatible v2 pair outcomes into typed
    /// [`Finding::TypeMismatch`]s. Returns empty when compat was not
    /// evaluated for this run. The producer/consumer type labels come from
    /// the manifest entries (real anchor symbol, else the expanded
    /// definition, else the display name), except that a consumer the retype
    /// check judged carries the lines it reads on instead of a type; the
    /// detail is the scrubbed compiler diagnostic.
    fn get_type_mismatch_findings(&self) -> Vec<Finding> {
        let Some(outcomes) = self.pair_outcomes.as_ref() else {
            return Vec::new();
        };
        let display_names = self.build_display_name_map();
        let manifest_by_alias: HashMap<&str, &crate::cloud_storage::TypeManifestEntry> = self
            .type_manifests
            .iter()
            .map(|e| (e.type_alias.as_str(), e))
            .collect();
        let side_label = |alias: &str| -> SideLabel {
            let entry = manifest_by_alias.get(alias);
            SideLabel {
                symbol: entry.and_then(|e| e.primary_type_symbol.clone()),
                text: entry.and_then(|e| e.expanded_definition.clone()),
                display: display_names
                    .get(alias)
                    .cloned()
                    .unwrap_or_else(|| alias.to_string()),
            }
        };

        let consumer_rows = self.consumer_rows();

        outcomes
            .iter()
            .filter(|o| o.bucket == crate::services::type_sidecar::VerdictBucket::Incompatible)
            .map(|outcome| {
                let method = outcome.pseudo_method.clone();
                let path = outcome.identity.clone();
                // The consumer call site is the actionable location — it's
                // where the broken read/write happens. In CI the manifest
                // carries the runner's absolute checkout path; strip it so
                // the risk row cites the repo-relative file.
                let location = format!("{}:{}", outcome.consumer_file, outcome.consumer_line);
                let call_sites = vec![strip_ci_workspace_prefix(&location).to_string()];
                // The edge is the producer rows plus the one consumer call
                // this verdict was reached at (see `consumer_row_of`).
                let consumer_row = consumer_row_of(outcome, &consumer_rows);
                // The consumer as a side of a name-scope pairing: the
                // producer rows this verdict rests on are the ones it pairs
                // with (carrick#1663), as the cloud folds a pair. A consumer
                // row not in this graph states no scope of its own.
                let consumer = carrick_match::ScopedRow {
                    service: &outcome.consumer_service,
                    name_scope: consumer_row.and_then(|row| row.name_scope),
                };
                let producer_provenance = self.producer_provenance_for(
                    &method,
                    &path,
                    &outcome.producer_service,
                    consumer,
                );
                let edge_source = self.edge_source_of(outcome, consumer_row);
                let detail = outcome
                    .diagnostic
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "producer and consumer types are incompatible".to_string());
                // A consumer the retype judged states no type: its side is
                // where it reads, not its generated alias (carrick#1517).
                let consumer_reads: Vec<String> = outcome
                    .consumer_reads
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .map(|line| {
                        let site = format!("{}:{}", outcome.consumer_file, line);
                        strip_ci_workspace_prefix(&site).to_string()
                    })
                    .collect();
                let (producer_label, consumer_label) = mismatch_type_labels(
                    side_label(&outcome.producer_alias),
                    side_label(&outcome.consumer_alias),
                );
                // The finding carries the operation's display labels, as every
                // other finding and the delta do (carrick#3090); the join form
                // above stays on the outcome for the lookups.
                let (display_method, display_path) = display_labels_for_pseudo(&method, &path);
                Finding::type_mismatch(
                    display_method,
                    display_path,
                    None,
                    call_sites,
                    self.clean_type_string(&producer_label, &display_names),
                    self.clean_type_string(&consumer_label, &display_names),
                    &self.clean_error_message(&detail, &display_names),
                )
                .with_consumer_reads(consumer_reads)
                .with_producer_provenance(producer_provenance)
                .with_edge_source(edge_source)
                .with_verdict_state(Some(verdict_state_for(outcome)))
                // Which half of the contract this outcome is about
                // (carrick#1033). The pair outcome knows it outright, so the
                // finding carries it rather than leaving a reader to infer a
                // direction from an alias name.
                .with_direction(Some(outcome.type_kind))
                // Its protocol (carrick#4770): a socket or pub/sub pair has no
                // request or response half, so the local join needs it to say
                // which side sends. An HTTP verb names no exact-key protocol.
                .with_protocol(Some(
                    exact_key_protocol(&outcome.pseudo_method)
                        .unwrap_or(crate::operation::Protocol::Http),
                ))
                // The pairing, for the PR run's comparison with main
                // (carrick-cloud#1369). Not `outcome.pair_key`: both of its
                // aliases hash a site's line, so an edit above the call would
                // read as a new pair.
                .with_pair(Some(type_pair_key(outcome)))
                // A break the PR's own schema diff proves (carrick#4670).
                .with_decided_by_pr_diff(outcome.decided_by_pr_diff)
                .with_model_decided(model_decided(outcome))
            })
            .collect()
    }

    /// The non-HTTP producer rows behind a compat verdict (carrick#1626): every
    /// endpoint of the verdict's producer service (`service_name ??
    /// repo_name`) whose canonical key recovers the outcome's `(pseudo-method,
    /// identity)` through [`parse_producer_key`], the join the edge overlay
    /// already uses, with the same param-agnostic normalization. Another
    /// service's producer of the same topic, event or field is not a row this
    /// verdict rests on; the cloud folds a pair the same way. Of the named
    /// service's rows, only those the consumer pairs with under the
    /// name-scope rule count ([`carrick_match::names_pair`], carrick#1663),
    /// so a task and a stream sharing a name are never folded together.
    /// Empty for an HTTP verb, whose producers are the mount graph's routes.
    fn exact_key_producers<'a>(
        &'a self,
        pseudo_method: &'a str,
        identity: &str,
        producer_service: &'a str,
        consumer: carrick_match::ScopedRow<'a>,
    ) -> impl Iterator<Item = &'a ApiEndpointDetails> + 'a {
        let want =
            exact_key_protocol(pseudo_method).map(|_| carrick_match::route_identity(identity));
        self.endpoints.iter().filter(move |endpoint| {
            let Some(want) = want.as_deref() else {
                return false;
            };
            endpoint.key.protocol() != crate::operation::Protocol::Http
                && endpoint.service_id() == Some(producer_service)
                && parse_producer_key(&endpoint.key.canonical()).is_some_and(|(method, path)| {
                    method == pseudo_method && carrick_match::route_identity(&path) == want
                })
                && carrick_match::names_pair(consumer, endpoint.scoped())
        })
    }

    /// Provenance of the producer behind a compat verdict, joined against
    /// the mount graph's resolved endpoints by `(METHOD, path)` — the same
    /// param-name-agnostic path normalization the compat overlay uses — or,
    /// for a socket, GraphQL or pub/sub verdict, against the named producer
    /// service's own rows ([`Self::exact_key_producers`]). When several
    /// producers share the key, route-wins (`.min()`); an unmatched key
    /// conservatively reads as `Route`.
    fn producer_provenance_for(
        &self,
        method: &str,
        path: &str,
        producer_service: &str,
        consumer: carrick_match::ScopedRow<'_>,
    ) -> crate::operation::EndpointProvenance {
        if exact_key_protocol(method).is_some() {
            return self
                .exact_key_producers(method, path, producer_service, consumer)
                .map(|endpoint| endpoint.provenance)
                .min()
                .unwrap_or_default();
        }
        let Some(mount_graph) = self.mount_graph.as_ref() else {
            return Default::default();
        };
        let want = carrick_match::route_identity(path);
        mount_graph
            .get_resolved_endpoints()
            .iter()
            .filter(|endpoint| {
                carrick_match::method_matches(&endpoint.method, method)
                    && carrick_match::route_identity(&endpoint.full_path) == want
            })
            .map(|endpoint| endpoint.provenance)
            .min()
            .unwrap_or_default()
    }

    /// Every producer row behind a compat verdict, as its stated resolution
    /// source — the same `(METHOD, path)` join `producer_provenance_for` uses.
    ///
    /// Returns one entry per matching producer, so the fold sees them all: two
    /// producers under one key are two rows the pairing rests on, and a model
    /// row among them makes the pairing a candidate however the other rows
    /// were stated. Empty when nothing matched, which the fold reads as
    /// "cannot say" rather than as a fact.
    ///
    /// A socket, GraphQL or pub/sub verdict reads the named producer service's
    /// own rows instead ([`Self::exact_key_producers`], carrick#1626). An
    /// HTTP verdict folds every route under its key, as it always has.
    fn producer_resolution_sources_for(
        &self,
        method: &str,
        path: &str,
        producer_service: &str,
        consumer: carrick_match::ScopedRow<'_>,
    ) -> Vec<Option<crate::agents::file_analyzer_agent::ResolutionSource>> {
        if exact_key_protocol(method).is_some() {
            return self
                .exact_key_producers(method, path, producer_service, consumer)
                .map(|endpoint| endpoint.resolution_source)
                .collect();
        }
        let Some(mount_graph) = self.mount_graph.as_ref() else {
            return Vec::new();
        };
        let want = carrick_match::route_identity(path);
        mount_graph
            .get_resolved_endpoints()
            .iter()
            .filter(|endpoint| {
                // Only a route definition is a producer. A call-site-evidence
                // entry (#379) is a consumer's own double-extracted call, and
                // it is usually a model row — folding it in would demote a
                // deterministic route that happens to share its key.
                endpoint.evidence == carrick_match::MatchEvidence::RouteDefinition
                    && carrick_match::method_matches(&endpoint.method, method)
                    && carrick_match::route_identity(&endpoint.full_path) == want
            })
            .map(|endpoint| endpoint.resolution_source)
            .collect()
    }

    /// Which layer the rows behind one outcome's pairing come from: the
    /// producer rows it pairs with and its consumer call, folded by
    /// [`crate::findings::EdgeSource::fold`]. The one fold both the
    /// `type_mismatch` finding and the stored verdict site read (plan B1,
    /// cloud#1421), so the blob never states a source the finding does not.
    fn edge_source_of(
        &self,
        outcome: &PairCheckOutcome,
        consumer_row: Option<ConsumerRow<'_>>,
    ) -> Option<crate::findings::EdgeSource> {
        match consumer_row {
            Some(row) => {
                let consumer = carrick_match::ScopedRow {
                    service: &outcome.consumer_service,
                    name_scope: row.name_scope,
                };
                let mut sources = self.producer_resolution_sources_for(
                    &outcome.pseudo_method,
                    &outcome.identity,
                    &outcome.producer_service,
                    consumer,
                );
                sources.push(row.source);
                // A side read at a place a model found is a stated type, as a
                // model row is a stated row (R7).
                if self.reads_model_place(outcome) || model_decided(outcome) {
                    sources.push(Some(
                        crate::agents::file_analyzer_agent::ResolutionSource::Model,
                    ));
                }
                crate::findings::EdgeSource::fold(sources)
            }
            // The verdict was reached at a consumer call this graph holds no
            // row for (a peer whose calls did not merge). A pairing with a
            // side the scan cannot see is not a fact, so it is a candidate,
            // as a model row would make it (carrick#1735). Not the fold's
            // silence: that is a row the scan holds which states no source,
            // and stays unstated.
            None => Some(crate::findings::EdgeSource::Candidate),
        }
    }

    /// Consumer call rows by call-site identity (`file`, `line`) — the same key
    /// `apply_pair_outcomes` joins a verdict to its consumer with, so a
    /// finding's edge source is folded over the very rows that made the pair —
    /// under their protocol and, for socket, GraphQL and pub/sub rows, their
    /// service and operation ([`ConsumerRowKey`], carrick#1626). HTTP rows
    /// come from the mount graph's data calls; the others are the index's own
    /// call rows, with the scope their names state.
    fn consumer_rows(&self) -> HashMap<ConsumerRowKey, ConsumerRow<'_>> {
        let mut rows = HashMap::new();
        if let Some(mount_graph) = self.mount_graph.as_ref() {
            for call in mount_graph.get_data_calls() {
                let (file, line) = consumer_identity(&call.file_location);
                rows.insert(
                    (
                        crate::operation::Protocol::Http,
                        String::new(),
                        String::new(),
                        file,
                        line,
                    ),
                    ConsumerRow {
                        source: call.resolution_source,
                        name_scope: None,
                    },
                );
            }
        }
        for call in &self.calls {
            let protocol = call.key.protocol();
            if protocol == crate::operation::Protocol::Http {
                continue;
            }
            let Some(service) = call.service_id() else {
                continue;
            };
            let Some((_, identity)) = parse_producer_key(&call.key.canonical()) else {
                continue;
            };
            let (file, line) = consumer_identity(&call.file_path.display().to_string());
            rows.insert(
                (
                    protocol,
                    service.to_string(),
                    carrick_match::route_identity(&identity),
                    file,
                    line,
                ),
                ConsumerRow {
                    source: call.resolution_source,
                    name_scope: call.name_scope.as_ref(),
                },
            );
        }
        rows
    }

    fn clean_type_string(&self, type_str: &str, display_names: &HashMap<String, String>) -> String {
        // Remove absolute paths from import statements, keeping only the relative part
        let mut cleaned = IMPORT_PATH_RE
            .replace_all(type_str, |caps: &regex::Captures| {
                let type_name = &caps[2];
                // Replace hash-based type aliases with display names
                if let Some(display) = display_names.get(type_name) {
                    return display.clone();
                }
                let path = &caps[1];
                // Extract just the filename without path for readability
                if let Some(filename) = path.split('/').next_back() {
                    format!("{}.{}", filename, type_name)
                } else {
                    format!("{}.{}", path, type_name)
                }
            })
            .to_string();

        // Also replace standalone hash-based type aliases (not inside import())
        for (alias, display) in display_names {
            if cleaned.contains(alias.as_str()) {
                cleaned = cleaned.replace(alias.as_str(), display);
            }
        }

        // Simplify Array<T> to T[]
        cleaned = ARRAY_GENERIC_RE.replace_all(&cleaned, "$1[]").to_string();

        cleaned
    }

    fn clean_error_message(&self, error: &str, display_names: &HashMap<String, String>) -> String {
        let mut cleaned = error
            .replace("Type '", "")
            .replace(
                "' is missing the following properties from type '",
                " missing properties from ",
            )
            .replace("': ", ": ")
            .replace("' is not assignable to type '", " not assignable to ")
            .replace("'.", "");

        // A diagnostic ending mid-sentence ("... type 'Y'") has no trailing
        // period, so the "'." replacement above never fires on the closing
        // quote; drop the unbalanced closer here.
        if let Some(stripped) = cleaned.strip_suffix('\'') {
            cleaned = stripped.to_string();
        }

        // Replace hash-based type aliases in error messages
        for (alias, display) in display_names {
            if cleaned.contains(alias.as_str()) {
                cleaned = cleaned.replace(alias.as_str(), display);
            }
        }

        cleaned
    }

    /// Extract repository prefix from endpoint owner information
    /// Note: Currently unused but kept for future multi-repo scenarios where
    /// owner names might contain repo prefixes (format: "repo_prefix:name")
    #[allow(dead_code)]
    pub fn extract_repo_prefix_from_owner(&self, owner: &Option<OwnerType>) -> String {
        if let Some(owner) = owner {
            match owner {
                OwnerType::App(name) | OwnerType::Router(name) => {
                    // Extract repo prefix from owner name (format: "repo_prefix:name")
                    name.split(':').next().unwrap_or("default").to_string()
                }
            }
        } else {
            "default".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(symbol: Option<&str>, text: &str) -> SideLabel {
        SideLabel {
            symbol: symbol.map(str::to_string),
            text: Some(text.to_string()),
            display: "Endpoint_x_Response".to_string(),
        }
    }

    /// carrick#4774: the display map the mismatch detail is scrubbed with
    /// names a message pair's two sides apart. A socket and a pub/sub pair
    /// each get "sent payload" / "expected payload"; an HTTP pair keeps its
    /// Response names.
    #[test]
    fn a_message_pair_detail_names_the_sent_and_the_expected_payload() {
        use crate::cloud_storage::{
            ManifestRole, ManifestTypeKind, ManifestTypeState, TypeEvidence, TypeManifestEntry,
        };
        use crate::operation::SocketDirection;
        let entry = |key: OperationKey, role: ManifestRole, alias: &str| TypeManifestEntry {
            key,
            role,
            type_kind: ManifestTypeKind::Response,
            type_alias: alias.to_string(),
            file_path: "src/a.ts".to_string(),
            line_number: 1,
            is_explicit: false,
            type_state: ManifestTypeState::Unknown,
            evidence: TypeEvidence {
                file_path: "src/a.ts".to_string(),
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                line_number: 1,
                infer_kind: crate::services::type_sidecar::InferKind::CallResult,
                is_explicit: false,
                type_state: ManifestTypeState::Unknown,
                value_spans: Vec::new(),
            },
            resolved_definition: None,
            expanded_definition: None,
            primary_type_symbol: None,
            defined_in: None,
            any_provenance: Vec::new(),
            unwidened_definition: None,
            unwidened_out_of_budget: false,
            response_modes: None,
            stated_values: Default::default(),
            graphql_root: None,
            v1_before_demotion: None,
            anchor_origin: None,
        };
        let socket = || OperationKey::Socket {
            event: "orders:subscribe".to_string(),
            direction: SocketDirection::ClientToServer,
        };
        let mut analyzer = Analyzer::new(Config::default());
        analyzer.set_type_manifests(vec![
            entry(socket(), ManifestRole::Consumer, "Endpoint_s1_Response"),
            entry(socket(), ManifestRole::Producer, "Endpoint_s2_Response"),
            entry(
                OperationKey::pubsub("orders.shipped"),
                ManifestRole::Consumer,
                "Endpoint_p1_Response",
            ),
            entry(
                OperationKey::pubsub("orders.shipped"),
                ManifestRole::Producer,
                "Endpoint_p2_Response",
            ),
            entry(
                OperationKey::http("GET", "/api/orders"),
                ManifestRole::Consumer,
                "Endpoint_h1_Response",
            ),
            entry(
                OperationKey::http("GET", "/api/orders"),
                ManifestRole::Producer,
                "Endpoint_h2_Response",
            ),
        ]);
        let names = analyzer.build_display_name_map();
        let detail = |a: &str, b: &str| {
            analyzer.clean_error_message(
                &format!("Type '{a}' is not assignable to type '{b}'."),
                &names,
            )
        };
        assert_eq!(
            detail("Endpoint_s1_Response", "Endpoint_s2_Response"),
            "orders:subscribe (client→server) → sent payload not assignable to \
             orders:subscribe (client→server) → expected payload"
        );
        assert_eq!(
            detail("Endpoint_p1_Response", "Endpoint_p2_Response"),
            "orders.shipped (pub/sub) → sent payload not assignable to \
             orders.shipped (pub/sub) → expected payload"
        );
        assert_eq!(
            detail("Endpoint_h1_Response", "Endpoint_h2_Response"),
            "GET /api/orders → Response not assignable to GET /api/orders → Response"
        );
    }

    #[test]
    fn a_dependency_conflict_lists_its_repos_in_one_order() {
        let repo = |name: &str, version: &str| RepoPackageInfo {
            repo_name: name.to_string(),
            version: version.to_string(),
            spec: format!("^{version}"),
            source_path: PathBuf::from("package.json"),
        };
        let conflict = |repos| DependencyConflict {
            package_name: "zod".to_string(),
            repos,
            severity: ConflictSeverity::Critical,
        };
        let one = conflict(vec![repo("orders", "4.0.0"), repo("storefront", "3.22.0")]);
        let other = conflict(vec![repo("storefront", "3.22.0"), repo("orders", "4.0.0")]);
        assert_eq!(
            serde_json::to_value(dependency_conflict_finding(&one)).unwrap(),
            serde_json::to_value(dependency_conflict_finding(&other)).unwrap()
        );
    }

    /// Two sides anchored at one name print their type text, so the finding
    /// still shows where they differ (carrick#2148).
    #[test]
    fn a_mismatch_between_two_types_of_one_name_prints_their_text() {
        let (producer, consumer) = mismatch_type_labels(
            side(Some("Widget"), "{ activeCount: string; }"),
            side(Some("Widget"), "{ activeCount: number; }"),
        );
        assert_eq!(producer, "{ activeCount: string; }");
        assert_eq!(consumer, "{ activeCount: number; }");
    }

    /// Two sides with different names print their names, as before.
    #[test]
    fn a_mismatch_between_two_named_types_prints_their_names() {
        let (producer, consumer) = mismatch_type_labels(
            side(Some("OrderV2"), "{ id: string; }"),
            side(Some("Order"), "{ id: number; }"),
        );
        assert_eq!(producer, "OrderV2");
        assert_eq!(consumer, "Order");
        let (producer, consumer) = mismatch_type_labels(
            side(Some("Order"), "{ id: string; }"),
            side(None, "{ id: number; }"),
        );
        assert_eq!(producer, "Order");
        assert_eq!(consumer, "{ id: number; }");
    }

    /// A handler name nothing else claims resolves by key, exactly as before.
    /// One that two files both define is stored per file (#582), so the key
    /// lookup misses and the endpoint's own file decides — which is where an
    /// inline handler always is. Nothing is guessed when neither holds.
    #[test]
    fn handler_lookup_falls_back_to_the_endpoints_own_file() {
        let row = |name: &str, file: &str| FunctionDefinition {
            name: name.to_string(),
            file_path: std::path::PathBuf::from(file),
            node_type: Default::default(),
            arguments: vec![],
            body_source: None,
            is_exported: false,
            line_number: 1,
            end_line: 0,
            intent: None,
            calls: vec![],
            tokens: vec![],
            return_type: None,
            return_is_explicit: false,
            signature: None,
            intent_input_hash: None,
            dispatch_table: None,
        };

        let mut defs = HashMap::new();
        defs.insert("listUsers".to_string(), row("listUsers", "src/users.ts"));
        defs.insert(
            "get_health_handler@src/a.ts".to_string(),
            row("get_health_handler", "src/a.ts"),
        );
        defs.insert(
            "get_health_handler@src/b.ts".to_string(),
            row("get_health_handler", "src/b.ts"),
        );

        let plain = definition_for_handler(&defs, "listUsers", Path::new("src/routes.ts"))
            .expect("a handler defined once resolves by key, from any file");
        assert_eq!(plain.file_path, PathBuf::from("src/users.ts"));

        let inline = definition_for_handler(&defs, "get_health_handler", Path::new("src/b.ts"))
            .expect("the row defined in the endpoint's own file");
        assert_eq!(inline.file_path, PathBuf::from("src/b.ts"));

        assert!(
            definition_for_handler(&defs, "get_health_handler", Path::new("src/c.ts")).is_none(),
            "no row in that file, and two candidates elsewhere: no guess"
        );
    }

    /// Regression for #334: a duplicated producer manifest entry made ts_check
    /// emit the same mismatch once per duplicate, which reached the PR comment
    /// as byte-identical rows. Identical rows collapse at the aggregation
    /// point; findings differing in any field (call site, detail, types) are
    /// legitimately distinct and must survive.
    #[test]
    fn dedup_findings_collapses_identical_rows_only() {
        let mismatch = || {
            Finding::type_mismatch(
                "GET",
                "/api/orders/:id",
                None,
                vec!["src/user-routes.ts:12".to_string()],
                "Order[]",
                "OrderWithUser",
                "Property 'user' is missing",
            )
        };
        let other = Finding::missing_endpoint(
            "GET",
            "/api/orders/:id",
            None,
            vec!["src/user-routes.ts:30".to_string()],
        );
        let mut findings = vec![mismatch(), other.clone(), mismatch()];

        dedup_findings(&mut findings);

        assert_eq!(findings, vec![mismatch(), other]);
    }

    /// Cross-service dependency conflicts are reported only when semver-
    /// INCOMPATIBLE (a major-version spread). `zod` 3.22.0 vs 4.0.0 is a real
    /// conflict (Critical); `typescript` 5.3.0 vs 5.4.0 is a compatible same-major
    /// drift and must be suppressed — it was the false positive that pinned the
    /// xrepo-corpus-1 dependency F1 to 0.667 (precision 0.5). Non-semver pins that
    /// differ as raw strings are reported conservatively.
    #[test]
    fn dependency_conflict_reported_only_when_major_incompatible() {
        fn infos(versions: &[&str]) -> Vec<RepoPackageInfo> {
            versions
                .iter()
                .enumerate()
                .map(|(i, v)| RepoPackageInfo {
                    repo_name: format!("repo-{i}"),
                    version: (*v).to_string(),
                    spec: String::new(),
                    source_path: PathBuf::from("package.json"),
                })
                .collect()
        }

        // zod 3.x vs 4.x — major spread → reported, Critical.
        let zod = infos(&["3.22.0", "4.0.0"]);
        assert!(Analyzer::is_reportable_conflict(&zod));
        assert!(matches!(
            Analyzer::determine_conflict_severity(&zod),
            ConflictSeverity::Critical
        ));

        // typescript 5.3 vs 5.4 — same-major minor drift → suppressed.
        assert!(!Analyzer::is_reportable_conflict(&infos(&[
            "5.3.0", "5.4.0"
        ])));
        // patch-only drift → also suppressed.
        assert!(!Analyzer::is_reportable_conflict(&infos(&[
            "1.1.1", "1.1.2"
        ])));
        // three same-major versions → suppressed.
        assert!(!Analyzer::is_reportable_conflict(&infos(&[
            "18.2.0", "18.3.0", "18.3.1"
        ])));

        // A non-semver pin that differs as a raw string → reported conservatively
        // (has_conflicts upstream already established the strings differ).
        assert!(Analyzer::is_reportable_conflict(&infos(&[
            "workspace:*",
            "1.0.0"
        ])));
    }

    #[test]
    fn route_shape_drops_non_route_values() {
        // Exact values the file-analyzer LLM mis-emitted as call targets on the
        // carrick-cloud run (SDK ops, bare identifiers, member/call expressions,
        // literals, leaked `||`).
        let dropped = [
            "DynamoDB:PutItem",
            "DynamoDB:Query",
            "DynamoDB.TransactWriteItems",
            "DynamoDBClient",
            "DynamoDB",
            "GetCommand",
            "QueryCommand",
            "new",
            "null",
            ".",
            "unknown",
            "query",
            "request",
            "request.formData()",
            "res.json()",
            ".json()",
            "result.response.text()",
            "ordersResp",
            "listRes",
            "serviceName",
            "params.service",
            "getAllRepoData",
            "search_by_intent",
            "scaffold",
            "CarrickApiKeys",
            "user#${auth.user_id}",
            "${API_KEYS_TABLE}||CarrickApiKeys",
            "",
        ];
        for route in dropped {
            assert!(
                !is_valid_route_shape(route),
                "expected route to be dropped: {route:?}"
            );
        }
    }

    #[test]
    fn route_shape_keeps_real_routes() {
        let kept = [
            "/mcp",
            "/getAllRepoData",
            "/findService",
            "/users/${userId}",
            "/api/orders/:id",
            "${GITHUB_API}/repos/:owner/:repo",
            "${RESEND_ENDPOINT}/",
            "${lambdaUrl}",
            "${process.env.API_BASE}/users",
            "https://api.github.com/repos/owner/repo",
            "http://localhost:3000/health",
        ];
        for route in kept {
            assert!(
                is_valid_route_shape(route),
                "expected route to be kept: {route:?}"
            );
        }
    }

    /// carrick#588 finding 6: a caller that builds its query string from an
    /// expression (`?${params.toString()}`, `?since=${encodeURIComponent(at)}`)
    /// still states its route outright — the query is truncated before anything
    /// is matched on it. The parens the expression leaves behind used to fail
    /// the cleanliness test and the whole call was dropped, so ten sibling
    /// endpoints reached through one helper produced seven rows.
    #[test]
    fn route_shape_judges_the_path_not_the_query_string() {
        let kept = [
            "/api/v1/widgets?${params.toString()}",
            "${base}/api/v1/widgets?${params.toString()}",
            "${base}/api/v1/widgets/${id}/history?since=${encodeURIComponent(at)}",
            // carrick#829: a call around a path VALUE is a parameter segment,
            // exactly as `${id}` is, and the normalizer reduces both to the
            // same `:param`. Judging it as leftover source cost the whole call
            // — no edge, no unmatched call, no egress row — for the sake of the
            // parameter's name.
            "${base}/api/v1/widgets/${lookup(id)}/history",
            "https://api.example.com/v1/widgets?limit=10&cursor=${cursor}",
            "ENV_VAR:WIDGETS_API:/v1/widgets?${params.toString()}",
        ];
        for route in kept {
            assert!(
                is_valid_route_shape(route),
                "expected route to be kept: {route:?}"
            );
        }

        let dropped = [
            // A call OUTSIDE a placeholder is still leftover source: nothing
            // says the value it returns is one segment, or a path at all.
            "${base}/api/v1/widgets/lookup(id)/history",
            // `?` inside an interpolation separates nothing, so these are
            // judged whole and stay rejected on their whitespace.
            "${cfg?.url ?? 'x'}/p",
            "${A ??}/p",
            // Nothing but a query string is not a route.
            "?${params.toString()}",
        ];
        for route in dropped {
            assert!(
                !is_valid_route_shape(route),
                "expected route to be dropped: {route:?}"
            );
        }
    }

    /// carrick#399: the file-analyzer sometimes renders a call target verbatim
    /// with its inline fallback; the collapse must yield the exact clean form
    /// so both renderings of the same call site produce one canonical key.
    #[test]
    fn normalize_env_fallback_collapses_inline_fallbacks() {
        let cases = [
            // The exact verbatim rendering from the #399 evidence
            // (eval run 29677844107).
            (
                r#"${AUDIT_WEBHOOK_URL ?? "http://localhost:3099"}/audit/events"#,
                "${AUDIT_WEBHOOK_URL}/audit/events",
            ),
            ("${A || 'x'}/p", "${A}/p"),
            (
                r#"${process.env.AUDIT_WEBHOOK_URL ?? "http://localhost:3099"}/audit/events"#,
                "${process.env.AUDIT_WEBHOOK_URL}/audit/events",
            ),
            // Dotted config-alias form (#218 shape) with a fallback.
            (
                r#"${config.catalogUrl ?? "http://localhost:4001"}/api/products"#,
                "${config.catalogUrl}/api/products",
            ),
            // Fallback expression carrying a nested interpolation inside a
            // backtick template: the inner `${PORT}` must not end the scan.
            ("${BASE ?? `http://localhost:${PORT}`}/p", "${BASE}/p"),
            // Quoted `}` and `||` inside the fallback string are inert.
            (r#"${BASE ?? "a||b}c"}/p"#, "${BASE}/p"),
            // Escaped quote inside the fallback string does not end the
            // string early, so the `}` and `||` behind it stay inert.
            (r#"${BASE ?? "it\"s}fine"}/p"#, "${BASE}/p"),
            (r#"${BASE ?? "\" || junk"}/p"#, "${BASE}/p"),
            // Backtick-wrapped template with a mid-path param: only the
            // fallback interpolation collapses, the `${id}` param survives.
            (
                "`${ORDERS_BASE || 'http://localhost:3001'}/orders/${id}`",
                "`${ORDERS_BASE}/orders/${id}`",
            ),
            // Mid-path param fallback collapses to the plain param form.
            ("/orders/${id ?? 0}", "/orders/${id}"),
            // Chained fallback keeps the first reference.
            ("${A ?? B ?? C}/p", "${A}/p"),
        ];
        for (raw, want) in cases {
            assert_eq!(
                normalize_env_fallback_target(raw).as_deref(),
                Some(want),
                "for {raw:?}"
            );
        }
        // The collapsed forms are valid route shapes; the verbatim forms are
        // not (that rejection was the #359 recall flake).
        assert!(!is_valid_route_shape(
            r#"${AUDIT_WEBHOOK_URL ?? "http://localhost:3099"}/audit/events"#
        ));
        assert!(is_valid_route_shape("${AUDIT_WEBHOOK_URL}/audit/events"));
        assert!(is_valid_route_shape("${A}/p"));
        assert!(is_valid_route_shape(
            "${process.env.AUDIT_WEBHOOK_URL}/audit/events"
        ));
    }

    /// The whitespace guard in `is_valid_route_shape` exists for a reason:
    /// only clean-reference fallbacks become valid. Everything else stays
    /// verbatim and stays rejected.
    #[test]
    fn normalize_env_fallback_leaves_non_fallback_expressions_rejected() {
        let untouched_and_rejected = [
            // Plain whitespace junk: no fallback operator at all.
            "${a b}/p",
            // Call-expression left-hand side is not an env reference.
            r#"${getUrl() ?? "x"}/p"#,
            // Concatenation is not a fallback.
            "${base + path}/p",
            // Optional chaining on the left-hand side is not a clean reference.
            "${cfg?.url ?? 'x'}/p",
            // Fallback with an empty right-hand side is not collapsible.
            "${A ??}/p",
            // Operator OUTSIDE the interpolation (historical dropped case).
            "${API_KEYS_TABLE}||CarrickApiKeys",
        ];
        for target in untouched_and_rejected {
            assert_eq!(
                normalize_env_fallback_target(target),
                None,
                "expected no normalization for {target:?}"
            );
            assert!(
                !is_valid_route_shape(target),
                "expected route to stay dropped: {target:?}"
            );
        }
        // Already-clean targets are untouched (no-op, not Some(identical)).
        for target in ["${AUDIT_WEBHOOK_URL}/audit/events", "/plain/path"] {
            assert_eq!(normalize_env_fallback_target(target), None);
        }
    }

    /// oss1109 T1 (ruling R6): the route-shape question is asked of what
    /// follows a row's stated base, so a base built by a call does not fail
    /// it. The path after the base is still judged, a base holding a
    /// fallback operator is still judged whole, and with no stated base
    /// the target is judged whole, as before.
    #[test]
    fn a_stated_base_built_by_a_call_does_not_fail_the_route_shape() {
        let base = |written: &str| crate::call_base::CallBaseResolution {
            written: written.to_string(),
            kind: crate::call_base::CallBaseKind::Injected,
            env_var: None,
            fallback: None,
            fallback_is_loopback: false,
            declared_optional: None,
        };
        let replaced = r#"${config.apiUrl.replace(/\/$/, "")}"#;
        let target = format!("{replaced}/sessions/${{id}}");
        assert!(!is_valid_route_shape(&target), "control: judged whole");
        assert!(!is_valid_call_target(&target, None));
        assert!(is_valid_call_target(&target, Some(&base(replaced))));
        assert!(is_valid_call_target(
            &format!("`{target}`"),
            Some(&base(replaced))
        ));

        // The path after the base is judged as before.
        let bad_path = format!(r#"{replaced}/sessions/${{a || "b"}}"#);
        assert!(!is_valid_call_target(&bad_path, Some(&base(replaced))));
        // A target that is its base alone states no route.
        assert!(!is_valid_call_target(replaced, Some(&base(replaced))));
        // A fallback in the base still has to reach the collapse pass.
        let fallback = r#"${URL ?? "http://localhost:1"}"#;
        assert!(!is_valid_call_target(
            &format!("{fallback}/events"),
            Some(&base(fallback))
        ));
        // A base the target does not open with changes nothing.
        assert!(!is_valid_call_target(&target, Some(&base("${other}"))));
    }

    /// Acceptance from carrick#399: feeding the run-29677844107 verbatim target
    /// through the consumer-call path yields canonical `/audit/events` —
    /// byte-identical to the clean
    /// `${AUDIT_WEBHOOK_URL}/audit/events` rendering's key.
    #[test]
    fn normalized_fallback_target_produces_the_clean_canonical_key() {
        let config = crate::config::Config {
            internal_env_vars: ["AUDIT_WEBHOOK_URL"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..crate::config::Config::default()
        };
        let normalizer = crate::url_normalizer::UrlNormalizer::new(&config);

        let verbatim = r#"${AUDIT_WEBHOOK_URL ?? "http://localhost:3099"}/audit/events"#;
        let clean = "${AUDIT_WEBHOOK_URL}/audit/events";

        let normalized = normalize_env_fallback_target(verbatim).expect("collapses");
        assert!(is_valid_route_shape(&normalized));
        assert_eq!(
            normalizer.consumer_call_path_read(&normalized),
            normalizer.consumer_call_path_read(clean)
        );
        assert_eq!(
            normalizer.consumer_call_path_read(&normalized),
            "/audit/events"
        );
    }

    /// carrick#1150: a query string appended only when there is one is the
    /// same route as the bare path, and reads as a route once rewritten.
    #[test]
    fn a_conditional_query_tail_becomes_a_plain_query_string() {
        for (raw, expected) in [
            (
                r#"/admin/jobs${query ? `?${query}` : ""}"#,
                "/admin/jobs?${query}",
            ),
            ("/v1/tasks${query ? `?${query}` : ''}", "/v1/tasks?${query}"),
            (
                r#"/v1/items${"" === q ? "" : "?page=1"}"#,
                "/v1/items?page=1",
            ),
            (
                "${process.env.ORDERS_URL}/v1/orders${params.size > 0 ? `?${params}` : ``}",
                "${process.env.ORDERS_URL}/v1/orders?${params}",
            ),
            (
                r#"`/admin/jobs${query ? `?${query}` : ""}`"#,
                "`/admin/jobs?${query}`",
            ),
        ] {
            assert!(
                !is_valid_route_shape(raw),
                "precondition: {raw} is rejected"
            );
            let rewritten = strip_conditional_query_tail(raw);
            assert_eq!(rewritten.as_deref(), Some(expected), "{raw}");
            let unwrapped = expected.trim_matches('`');
            assert!(is_valid_route_shape(unwrapped), "{unwrapped} is a route");
        }
    }

    #[test]
    fn a_conditional_that_is_not_a_query_tail_is_left_verbatim() {
        for raw in [
            // A branch that changes the path, not the query.
            r#"/v1/steps${id ? `/${id}` : ""}"#,
            // A ternary mid-path.
            r#"/v1/${kind ? "a" : "b"}/items"#,
            // Neither branch empty.
            r#"/v1/items${q ? `?${q}` : "?all=1"}"#,
            // A concatenation, not one literal.
            r#"/v1/items${q ? "?" + q : ""}"#,
            // Optional chaining and a fallback, no ternary.
            "/v1/items${opts?.query ?? ''}",
            "/v1/items?${query}",
            "/v1/items",
        ] {
            assert_eq!(strip_conditional_query_tail(raw), None, "{raw}");
        }
    }

    #[test]
    fn test_filter_graphql_libraries() {
        let data_fetchers = vec![
            "axios".to_string(),
            "graphql-request".to_string(),
            "@apollo/client".to_string(),
            "urql".to_string(),
            "got".to_string(),
            "node-fetch".to_string(),
            "@urql/core".to_string(),
            "relay-runtime".to_string(),
        ];
        let mut found = filter_graphql_libraries(&data_fetchers);
        found.sort();
        assert_eq!(
            found,
            vec![
                "@apollo/client".to_string(),
                "@urql/core".to_string(),
                "graphql-request".to_string(),
                "relay-runtime".to_string(),
                "urql".to_string(),
            ]
        );
    }

    #[test]
    fn test_filter_graphql_libraries_empty_when_rest_only() {
        let data_fetchers = vec!["axios".to_string(), "fetch".to_string(), "got".to_string()];
        let found = filter_graphql_libraries(&data_fetchers);
        assert!(found.is_empty());
    }

    #[test]
    fn test_sanitize_route_colon_params() {
        // Standard :param style path parameters
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/users/:id"),
            "UsersById"
        );
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/users/:userId/comments"),
            "UsersByUseridComments"
        );
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/api/:id/comments/:commentId"),
            "ApiByIdCommentsByCommentid"
        );
    }

    #[test]
    fn test_sanitize_route_template_literal_params() {
        // Template literal ${param} style path parameters
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/users/${userId}"),
            "UsersByUserid"
        );
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/users/${userId}/comments"),
            "UsersByUseridComments"
        );
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/api/${postId}/comments/${commentId}"),
            "ApiByPostidCommentsByCommentid"
        );
    }

    #[test]
    fn test_sanitize_route_template_literal_with_dot_notation() {
        // Template literals with process.env or object property access
        // Should use the last part (the actual variable name)
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/orders/${process.env.ORDER_ID}"),
            "OrdersByOrderId"
        );
    }

    #[test]
    fn test_sanitize_route_mixed_params() {
        // Mix of :param and ${param} styles (unlikely but should work)
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/users/:id/posts/${postId}"),
            "UsersByIdPostsByPostid"
        );
    }

    #[test]
    fn test_sanitize_route_no_params() {
        // Paths without any parameters
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/api/users"),
            "ApiUsers"
        );
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/health"),
            "Health"
        );
    }

    #[test]
    fn test_sanitize_route_root_path() {
        assert_eq!(Analyzer::sanitize_route_for_dynamic_paths("/"), "");
    }

    #[test]
    fn test_sanitize_route_empty_segments() {
        // Should handle double slashes gracefully
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/api//users"),
            "ApiUsers"
        );
    }

    #[test]
    fn test_sanitize_route_strips_query_params() {
        // Query parameters should be stripped before processing
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/orders?userId=123"),
            "Orders"
        );
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/users/:id?include=posts"),
            "UsersById"
        );
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/api/data?page=1&limit=10"),
            "ApiData"
        );
        assert_eq!(
            Analyzer::sanitize_route_for_dynamic_paths("/orders?userId=:userId"),
            "Orders"
        );
    }

    #[test]
    fn test_to_pascal_case() {
        assert_eq!(Analyzer::to_pascal_case("userId"), "Userid");
        assert_eq!(Analyzer::to_pascal_case("user_id"), "UserId");
        assert_eq!(Analyzer::to_pascal_case("user-id"), "UserId");
        assert_eq!(Analyzer::to_pascal_case("USER"), "User");
        assert_eq!(Analyzer::to_pascal_case(""), "");
    }

    fn graphql_details(key: OperationKey, file: &str) -> ApiEndpointDetails {
        ApiEndpointDetails {
            key,
            file_path: PathBuf::from(file),
            ..Default::default()
        }
    }

    /// Like [`graphql_details`] but stamps repo identity (as the cross-repo
    /// merge does), so the exact-key matcher can attribute an edge to repos.
    fn op_details_in_repo(key: OperationKey, file: &str, repo: &str) -> ApiEndpointDetails {
        ApiEndpointDetails {
            repo_name: Some(repo.to_string()),
            ..graphql_details(key, file)
        }
    }

    #[test]
    fn test_graphql_matching_verified_missing_and_orphaned() {
        use crate::operation::GraphqlOperationKind;
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.endpoints.push(graphql_details(
            OperationKey::graphql(GraphqlOperationKind::Query, "user"),
            "schema.graphql:3",
        ));
        analyzer.endpoints.push(graphql_details(
            OperationKey::graphql(GraphqlOperationKind::Mutation, "createUser"),
            "schema.graphql:8",
        ));
        analyzer.calls.push(graphql_details(
            OperationKey::graphql(GraphqlOperationKind::Query, "user"),
            "client.ts:12",
        ));
        analyzer.calls.push(graphql_details(
            OperationKey::graphql(GraphqlOperationKind::Query, "orders"),
            "client.ts:20",
        ));

        let (findings, verified, _edges) =
            analyzer.analyze_exact_key_matches(crate::operation::Protocol::Graphql);

        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "QUERY".to_string(),
                "user".to_string(),
                crate::operation::EndpointProvenance::Route
            )]
        );
        assert_eq!(
            findings,
            vec![
                // Protocol-agnostic labels: the GraphQL op kind is the
                // "method", the field the "path"; the call site travels typed.
                Finding::missing_endpoint("QUERY", "orders", None, vec!["client.ts:20".into()]),
                // GraphQL orphans are not repo-tagged at this layer.
                Finding::orphaned_endpoint("MUTATION", "createUser", None),
            ]
        );
    }

    #[test]
    fn test_graphql_consumers_silent_without_indexed_producers() {
        use crate::operation::GraphqlOperationKind;
        let mut analyzer = Analyzer::new(Config::default());

        // A consumer document but no GraphQL schema indexed anywhere: the
        // producing service may simply not be scanned — stay silent.
        analyzer.calls.push(graphql_details(
            OperationKey::graphql(GraphqlOperationKind::Query, "user"),
            "client.ts:12",
        ));

        let (findings, verified, edges) =
            analyzer.analyze_exact_key_matches(crate::operation::Protocol::Graphql);
        assert!(findings.is_empty());
        assert!(verified.is_empty());
        assert!(edges.is_empty());
    }

    #[test]
    fn test_socket_matching_is_direction_aware() {
        use crate::operation::SocketDirection;
        let mut analyzer = Analyzer::new(Config::default());

        // Server side: listens for chat:message, emits chat:broadcast.
        analyzer.endpoints.push(graphql_details(
            OperationKey::socket("chat:message", SocketDirection::ClientToServer),
            "server.ts:10",
        ));
        analyzer.calls.push(graphql_details(
            OperationKey::socket("chat:broadcast", SocketDirection::ServerToClient),
            "server.ts:11",
        ));
        // Client side: emits chat:message, listens for chat:broadcast,
        // and emits one event nobody handles.
        analyzer.calls.push(graphql_details(
            OperationKey::socket("chat:message", SocketDirection::ClientToServer),
            "client.ts:5",
        ));
        analyzer.endpoints.push(graphql_details(
            OperationKey::socket("chat:broadcast", SocketDirection::ServerToClient),
            "client.ts:6",
        ));
        analyzer.calls.push(graphql_details(
            OperationKey::socket("typing", SocketDirection::ClientToServer),
            "client.ts:9",
        ));

        let (findings, verified, _edges) =
            analyzer.analyze_exact_key_matches(crate::operation::Protocol::Websocket);

        assert_eq!(
            verified,
            vec![
                VerifiedEndpointEntry::new(
                    "CLIENT->SERVER".to_string(),
                    "chat:message".to_string(),
                    crate::operation::EndpointProvenance::Route
                ),
                VerifiedEndpointEntry::new(
                    "SERVER->CLIENT".to_string(),
                    "chat:broadcast".to_string(),
                    crate::operation::EndpointProvenance::Route
                ),
            ]
        );
        assert_eq!(
            findings,
            vec![Finding::missing_endpoint(
                "CLIENT->SERVER",
                "typing",
                None,
                vec!["client.ts:9".into()],
            )]
        );
    }

    #[test]
    fn test_exact_key_matches_emit_cross_repo_edges() {
        use crate::operation::{GraphqlOperationKind, SocketDirection};
        let mut analyzer = Analyzer::new(Config::default());

        // GraphQL: producer schema field in `gateway`, consumer document field
        // in `web-frontend`. Same operation key on both sides.
        analyzer.endpoints.push(op_details_in_repo(
            OperationKey::graphql(GraphqlOperationKind::Query, "order"),
            "schema.graphql:3",
            "gateway",
        ));
        analyzer.calls.push(op_details_in_repo(
            OperationKey::graphql(GraphqlOperationKind::Query, "order"),
            "web/lib/graphql.ts:5",
            "web-frontend",
        ));
        // Socket: the producer is the LISTENER (an endpoint) in `web-frontend`;
        // the consumer is the EMITTER (a call) in `payments-svc`. The event flows
        // payments-svc → web-frontend, but the contract producer is the listener.
        analyzer.endpoints.push(op_details_in_repo(
            OperationKey::socket("payment:settled", SocketDirection::ServerToClient),
            "web/lib/realtime.ts:8",
            "web-frontend",
        ));
        analyzer.calls.push(op_details_in_repo(
            OperationKey::socket("payment:settled", SocketDirection::ServerToClient),
            "payments/realtime/server.ts:9",
            "payments-svc",
        ));

        let (_, _, gql_edges) =
            analyzer.analyze_exact_key_matches(crate::operation::Protocol::Graphql);
        assert_eq!(gql_edges.len(), 1, "one graphql edge expected");
        let e = &gql_edges[0];
        assert_eq!(e.producer_repo, "gateway");
        assert_eq!(e.consumer_repo, "web-frontend");
        assert_eq!(e.producer_key, "graphql|query|order");
        assert_eq!(e.consumer_key, "graphql|query|order");
        assert_eq!(e.match_score, 1.0);
        // Compat is filled in later by overlay_compat_verdicts, not here.
        assert_eq!(e.type_compatible, None);

        let (_, _, socket_edges) =
            analyzer.analyze_exact_key_matches(crate::operation::Protocol::Websocket);
        assert_eq!(socket_edges.len(), 1, "one socket edge expected");
        let s = &socket_edges[0];
        // Direction-aware: listener repo is the producer, emitter repo the consumer.
        assert_eq!(s.producer_repo, "web-frontend");
        assert_eq!(s.consumer_repo, "payments-svc");
        assert_eq!(s.producer_key, "socket|SERVER->CLIENT|payment:settled");
        assert_eq!(s.consumer_key, "socket|SERVER->CLIENT|payment:settled");
    }

    #[test]
    fn pubsub_redis_exact_topic_emits_cross_repo_edge() {
        // Corpus-2 edge #4: web-dashboard SUBSCRIBES Redis `metrics.page_view`
        // (the contract producer / endpoint) while analytics-worker PUBLISHES it
        // (the consumer / call). Identity is the topic alone, so the subscriber
        // and publisher keys are equal and match exactly across the two repos.
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.endpoints.push(op_details_in_repo(
            OperationKey::pubsub("metrics.page_view"),
            "web/lib/realtime.ts:5",
            "web-dashboard",
        ));
        analyzer.calls.push(op_details_in_repo(
            OperationKey::pubsub("metrics.page_view"),
            "analytics/redis/publisher.ts:7",
            "analytics-worker",
        ));

        let (_, _, edges) = analyzer.analyze_exact_key_matches(crate::operation::Protocol::Pubsub);
        assert_eq!(edges.len(), 1, "one pub/sub edge expected");
        let e = &edges[0];
        assert_eq!(e.producer_repo, "web-dashboard");
        assert_eq!(e.consumer_repo, "analytics-worker");
        assert_eq!(e.producer_key, "pubsub|metrics.page_view");
        assert_eq!(e.consumer_key, "pubsub|metrics.page_view");
        assert_eq!(e.match_score, 1.0);
        // Compat is filled in later by overlay_compat_verdicts, not here; pub/sub
        // compat machinery is deferred, so it stays None.
        assert_eq!(e.type_compatible, None);
    }

    #[test]
    fn pubsub_intra_repo_self_loop_emits_no_edge() {
        // Corpus-2 `_must_not_emit`: orders-engine BOTH subscribes (producer /
        // endpoint) and publishes (consumer / call) the internal `__dlq.retry`
        // dead-letter topic. Same repo on both sides with no other participant is
        // an intra-repo self-loop, not a cross-repo contract — no edge.
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.endpoints.push(op_details_in_repo(
            OperationKey::pubsub("__dlq.retry"),
            "orders-engine/src/kafka/dlq.ts:26",
            "orders-engine",
        ));
        analyzer.calls.push(op_details_in_repo(
            OperationKey::pubsub("__dlq.retry"),
            "orders-engine/src/kafka/dlq.ts:19",
            "orders-engine",
        ));

        let (_, _, edges) = analyzer.analyze_exact_key_matches(crate::operation::Protocol::Pubsub);
        assert!(
            edges.is_empty(),
            "intra-repo self-loop must not emit a cross-repo edge, got {edges:?}"
        );
    }

    #[test]
    fn pubsub_self_edge_dropped_but_cross_edges_survive() {
        // Fan-in must not regress: two repos subscribe `order.placed`
        // (producers), and orders-engine ALSO publishes it (consumer). Only the
        // orders-engine→orders-engine self-edge is dropped; the genuine
        // orders-engine(publisher) → notifications-svc(subscriber) cross edge
        // survives.
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.endpoints.push(op_details_in_repo(
            OperationKey::pubsub("order.placed"),
            "notifications-svc/src/consume.ts:4",
            "notifications-svc",
        ));
        analyzer.endpoints.push(op_details_in_repo(
            OperationKey::pubsub("order.placed"),
            "orders-engine/src/consume.ts:4",
            "orders-engine",
        ));
        analyzer.calls.push(op_details_in_repo(
            OperationKey::pubsub("order.placed"),
            "orders-engine/src/producer.ts:7",
            "orders-engine",
        ));

        let (_, _, edges) = analyzer.analyze_exact_key_matches(crate::operation::Protocol::Pubsub);
        assert_eq!(
            edges.len(),
            1,
            "self-edge dropped, cross edge kept; got {edges:?}"
        );
        assert_eq!(edges[0].producer_repo, "notifications-svc");
        assert_eq!(edges[0].consumer_repo, "orders-engine");
    }

    /// The name-scope vectors carrick-match and the cloud run (carrick#1663),
    /// unchanged, through the scanner's own exact-key join.
    const NAME_SCOPE_VECTORS: &str =
        include_str!("../../crates/carrick-match/tests/fixtures/name-scope-pairing.vectors.json");

    /// One exact-key row as a peer blob carries it: the key in its wire shape
    /// and the `name_scope` object only when the row states one, read
    /// through the row's own deserializer. The service is stamped as the
    /// cross-repo merge stamps it.
    fn peer_row(
        key: serde_json::Value,
        file_path: &str,
        service: &str,
        name_scope: Option<&serde_json::Value>,
    ) -> ApiEndpointDetails {
        let mut row = serde_json::json!({
            "owner": null,
            "key": key,
            "params": [],
            "request_body": null,
            "response_body": null,
            "handler_name": null,
            "request_type": null,
            "response_type": null,
            "file_path": file_path,
        });
        if let Some(name_scope) = name_scope {
            row["name_scope"] = name_scope.clone();
        }
        let mut row: ApiEndpointDetails = serde_json::from_value(row).expect("a peer row reads");
        row.service_name = Some(service.to_string());
        row
    }

    /// Every case of the vectors, through `analyze_exact_key_matches`. Each
    /// row sits in its own file under its own service. A pair across services
    /// is an edge from the call's site to the producer's service; a pair
    /// inside one service draws no edge but still uses its call and its
    /// producer. A call in no pair is missing, and a producer row in no pair
    /// leaves its operation orphaned.
    #[test]
    fn the_name_scope_vectors_pair_through_the_exact_key_join() {
        use crate::operation::Protocol;
        let vectors: serde_json::Value =
            serde_json::from_str(NAME_SCOPE_VECTORS).expect("the vector file is JSON");
        let cases = vectors["cases"].as_array().expect("`cases` is an array");
        assert!(!cases.is_empty());
        for case in cases {
            let id = case["id"].as_str().expect("a case id");
            let text = |row: &serde_json::Value, field: &str| -> String {
                row[field]
                    .as_str()
                    .unwrap_or_else(|| panic!("{id}: `{field}` is not a string"))
                    .to_string()
            };
            let file_of = |row_id: &str| format!("src/{row_id}.ts:1");
            let mut analyzer = Analyzer::new(Config::default());
            // Row id -> (is a producer, service, display labels).
            let mut rows: HashMap<String, (bool, String, (String, String))> = HashMap::new();
            for row in case["rows"].as_array().expect("`rows` is an array") {
                let row_id = text(row, "id");
                let service = text(row, "service");
                let name = text(row, "name");
                let key = match text(row, "protocol").as_str() {
                    "pubsub" => serde_json::json!({ "protocol": "pubsub", "topic": name }),
                    "socket" => serde_json::json!({
                        "protocol": "socket",
                        "event": name,
                        "direction": row.get("direction").cloned().unwrap_or("unknown".into()),
                    }),
                    other => panic!("{id}: protocol {other}"),
                };
                let details = peer_row(key, &file_of(&row_id), &service, row.get("name_scope"));
                let producer = match text(row, "side").as_str() {
                    "producer" => true,
                    "consumer" => false,
                    other => panic!("{id}: side {other}"),
                };
                rows.insert(row_id, (producer, service, details.key.display_labels()));
                if producer {
                    analyzer.endpoints.push(details);
                } else {
                    analyzer.calls.push(details);
                }
            }
            let pairs: BTreeSet<(String, String)> = case["pairs"]
                .as_array()
                .expect("`pairs` is an array")
                .iter()
                .map(|pair| {
                    (
                        pair[0].as_str().expect("a consumer id").to_string(),
                        pair[1].as_str().expect("a producer id").to_string(),
                    )
                })
                .collect();

            let mut edges = BTreeSet::new();
            let mut missing = BTreeSet::new();
            let mut orphaned = BTreeSet::new();
            let mut verified = BTreeSet::new();
            for protocol in [Protocol::Pubsub, Protocol::Websocket] {
                let (findings, verified_entries, matches) =
                    analyzer.analyze_exact_key_matches(protocol);
                for edge in matches {
                    edges.insert((
                        edge.consumer_location
                            .expect("an exact-key edge names its call"),
                        edge.producer_repo,
                    ));
                }
                for finding in findings {
                    match finding {
                        Finding::MissingEndpoint { call_sites, .. } => missing.extend(call_sites),
                        Finding::OrphanedEndpoint { method, path, .. } => {
                            orphaned.insert((method, path));
                        }
                        other => panic!("{id}: unexpected finding {other:?}"),
                    }
                }
                verified.extend(verified_entries.into_iter().map(|v| (v.method, v.path)));
            }

            let row = |row_id: &str| &rows[row_id];
            let expected_edges: BTreeSet<(String, String)> = pairs
                .iter()
                .filter(|(call, producer)| row(call).1 != row(producer).1)
                .map(|(call, producer)| (file_of(call), row(producer).1.clone()))
                .collect();
            assert_eq!(edges, expected_edges, "{id}: edges");
            let paired_calls: BTreeSet<&str> =
                pairs.iter().map(|(call, _)| call.as_str()).collect();
            let paired_producers: BTreeSet<&str> = pairs
                .iter()
                .map(|(_, producer)| producer.as_str())
                .collect();
            let expected_missing: BTreeSet<String> = rows
                .iter()
                .filter(|(row_id, (producer, ..))| {
                    !producer && !paired_calls.contains(row_id.as_str())
                })
                .map(|(row_id, _)| file_of(row_id))
                .collect();
            assert_eq!(missing, expected_missing, "{id}: missing calls");
            let labels_of = |paired: bool| -> BTreeSet<(String, String)> {
                rows.iter()
                    .filter(|(row_id, (producer, ..))| {
                        *producer && paired_producers.contains(row_id.as_str()) == paired
                    })
                    .map(|(_, (_, _, labels))| labels.clone())
                    .collect()
            };
            assert_eq!(verified, labels_of(true), "{id}: verified operations");
            assert_eq!(orphaned, labels_of(false), "{id}: orphaned operations");
        }
    }

    /// A call is one site per service and per scope (carrick#1663). Two
    /// services can hold a call at the same repo-relative path, and one line
    /// can trigger a task and send to a stream of one name: each is decided by
    /// its own service and scope, never folded into the other.
    #[test]
    fn a_call_site_is_one_per_service_and_scope() {
        use crate::operation::Protocol;
        let topic = || serde_json::json!({ "protocol": "pubsub", "topic": "child" });
        let task = serde_json::json!({ "scope": "service", "namespace": "task" });
        let stream = serde_json::json!({ "scope": "service", "namespace": "input_stream" });
        let mut analyzer = Analyzer::new(Config::default());
        // Each service defines its own task `child`, triggers it from the same
        // repo-relative file, and svc-a also sends to a stream `child` that no
        // one reads, from the same line.
        for service in ["svc-a", "svc-b"] {
            analyzer
                .endpoints
                .push(peer_row(topic(), "src/tasks.ts:1", service, Some(&task)));
            analyzer
                .calls
                .push(peer_row(topic(), "src/trigger.ts:3", service, Some(&task)));
        }
        analyzer.calls.push(peer_row(
            topic(),
            "src/trigger.ts:3",
            "svc-a",
            Some(&stream),
        ));

        let (findings, verified, edges) = analyzer.analyze_exact_key_matches(Protocol::Pubsub);
        assert!(
            edges.is_empty(),
            "a service-scoped task never crosses: {edges:?}"
        );
        assert_eq!(
            findings,
            vec![Finding::missing_endpoint(
                "PUBSUB",
                "child",
                None,
                vec!["src/trigger.ts:3".to_string()]
            )],
            "both tasks are used, and the stream send pairs with nothing"
        );
        assert_eq!(
            verified
                .iter()
                .map(|v| (v.method.as_str(), v.path.as_str()))
                .collect::<Vec<_>>(),
            vec![("PUBSUB", "child")]
        );
    }

    /// With no `name_scope` anywhere, two services that publish one topic
    /// from the same repo-relative path are two calls, each with its own
    /// edge (carrick#1663). Before the call site carried its service, the
    /// second service's call was folded into the first's and drew no edge.
    #[test]
    fn two_services_publishing_from_one_path_each_draw_an_edge() {
        use crate::operation::Protocol;
        let topic = || serde_json::json!({ "protocol": "pubsub", "topic": "orders.created" });
        let mut analyzer = Analyzer::new(Config::default());
        analyzer
            .endpoints
            .push(peer_row(topic(), "src/subscribe.ts:1", "billing", None));
        for service in ["web", "admin"] {
            analyzer
                .calls
                .push(peer_row(topic(), "src/index.ts:3", service, None));
        }

        let (findings, _verified, edges) = analyzer.analyze_exact_key_matches(Protocol::Pubsub);
        assert!(findings.is_empty(), "{findings:?}");
        let pairs: BTreeSet<(&str, &str)> = edges
            .iter()
            .map(|edge| (edge.consumer_repo.as_str(), edge.producer_repo.as_str()))
            .collect();
        assert_eq!(
            pairs,
            BTreeSet::from([("admin", "billing"), ("web", "billing")])
        );
    }

    /// A row with a scope this build has no word for, read off a peer blob,
    /// keeps its value and pairs only inside its own service (carrick#1663:
    /// a false edge costs more than a lost one).
    #[test]
    fn a_peer_row_with_an_unknown_scope_restricts_like_service() {
        use crate::operation::Protocol;
        let topic = || serde_json::json!({ "protocol": "pubsub", "topic": "sync" });
        let region = serde_json::json!({ "scope": "region", "namespace": null });
        let mut analyzer = Analyzer::new(Config::default());
        analyzer
            .endpoints
            .push(peer_row(topic(), "src/sync.ts:1", "svc-a", Some(&region)));
        analyzer
            .calls
            .push(peer_row(topic(), "src/push.ts:2", "svc-b", Some(&region)));
        assert_eq!(
            analyzer.calls[0]
                .name_scope
                .as_ref()
                .map(|scope| scope.scope.as_str()),
            Some("region")
        );

        let (findings, verified, edges) = analyzer.analyze_exact_key_matches(Protocol::Pubsub);
        assert!(edges.is_empty(), "{edges:?}");
        assert!(verified.is_empty(), "{verified:?}");
        assert_eq!(
            findings,
            vec![
                Finding::missing_endpoint(
                    "PUBSUB",
                    "sync",
                    None,
                    vec!["src/push.ts:2".to_string()]
                ),
                Finding::orphaned_endpoint("PUBSUB", "sync", None),
            ]
        );
    }

    #[test]
    fn test_exact_key_matches_emit_edge_per_producer_repo() {
        use crate::operation::GraphqlOperationKind;
        let mut analyzer = Analyzer::new(Config::default());

        // Two services expose the same GraphQL field; exact-key matching cannot
        // disambiguate by URL, so a consumer of `order` gets an edge to each.
        analyzer.endpoints.push(op_details_in_repo(
            OperationKey::graphql(GraphqlOperationKind::Query, "order"),
            "gateway/schema.graphql:3",
            "gateway",
        ));
        analyzer.endpoints.push(op_details_in_repo(
            OperationKey::graphql(GraphqlOperationKind::Query, "order"),
            "legacy/schema.graphql:3",
            "legacy-gateway",
        ));
        analyzer.calls.push(op_details_in_repo(
            OperationKey::graphql(GraphqlOperationKind::Query, "order"),
            "web/lib/graphql.ts:5",
            "web-frontend",
        ));

        let (_, _, edges) = analyzer.analyze_exact_key_matches(crate::operation::Protocol::Graphql);
        assert_eq!(edges.len(), 2, "one edge per producer repo expected");
        let producer_repos: std::collections::BTreeSet<&str> =
            edges.iter().map(|e| e.producer_repo.as_str()).collect();
        assert_eq!(
            producer_repos,
            ["gateway", "legacy-gateway"].into_iter().collect()
        );
        assert!(edges.iter().all(|e| e.consumer_repo == "web-frontend"));
    }

    #[test]
    fn test_graphql_calls_do_not_hit_http_matcher() {
        use crate::operation::GraphqlOperationKind;
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(graphql_details(
            OperationKey::graphql(GraphqlOperationKind::Query, "user"),
            "client.ts:12",
        ));

        let mount_graph = MountGraph::new();
        let (findings, verified, _cross_repo_matches) =
            analyzer.analyze_matches_with_mount_graph(&mount_graph);
        assert!(findings.is_empty());
        assert!(verified.is_empty());
    }

    /// A consumer call whose key still carries an env-var base, with the base
    /// the AST stated for it on the mount graph's row: `(call, graph row)`.
    fn env_base_call(
        key: &str,
        written: &str,
        env_var: &str,
        file: &str,
    ) -> (ApiEndpointDetails, crate::mount_graph::DataFetchingCall) {
        let mut call = op_details_in_repo(OperationKey::http("GET", key), file, "repo");
        call.repo_name = None;
        let row = crate::mount_graph::DataFetchingCall {
            procedure: None,
            method: "GET".to_string(),
            target_url: key.to_string(),
            canonical_path: key.to_string(),
            client: "fetch".to_string(),
            file_location: file.to_string(),
            call_kind: None,
            repo_name: None,
            service_name: None,
            host: None,
            line: None,
            base: Some(crate::call_base::CallBaseResolution {
                written: written.to_string(),
                kind: crate::call_base::CallBaseKind::Env,
                env_var: Some(env_var.to_string()),
                fallback: None,
                fallback_is_loopback: false,
                declared_optional: None,
            }),
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        };
        (call, row)
    }

    /// N14a: the variable an env-var finding names is the one the call's base
    /// READS, not text cut from the key. `${config.apiUrl}` is a property that
    /// holds `process.env.ORDERS_URL`; the old reading named it `apiUrl`.
    #[test]
    fn the_env_var_finding_names_the_variable_the_base_reads() {
        let mut analyzer = Analyzer::new(Config::default());
        let mut graph = MountGraph::new();
        let (call, row) = env_base_call(
            "${config.apiUrl}/orders",
            "${config.apiUrl}",
            "ORDERS_URL",
            "src/client.ts:7",
        );
        analyzer.calls.push(call);
        graph.data_calls.push(row);

        let (findings, _verified, _edges) = analyzer.analyze_matches_with_mount_graph(&graph);

        assert!(
            findings.iter().any(|f| matches!(
                f,
                Finding::EnvVarCall { env_var, path, .. }
                    if env_var == "ORDERS_URL" && path == "/orders"
            )),
            "the finding names the variable the base reads: {findings:?}"
        );
    }

    /// N14a: a base the canonical key no longer carries (declared internal, so
    /// the key is the bare path) is not an env-var call, whatever the base reads.
    #[test]
    fn a_stripped_base_is_not_an_env_var_call() {
        let mut analyzer = Analyzer::new(Config::default());
        let mut graph = MountGraph::new();
        let (call, row) = env_base_call(
            "/orders",
            "${process.env.ORDERS_URL}",
            "ORDERS_URL",
            "src/client.ts:7",
        );
        analyzer.calls.push(call);
        graph.data_calls.push(row);

        let (findings, _verified, _edges) = analyzer.analyze_matches_with_mount_graph(&graph);

        assert!(
            !findings
                .iter()
                .any(|f| matches!(f, Finding::EnvVarCall { .. })),
            "a stripped base reports no env-var call: {findings:?}"
        );
    }

    /// N14a: a call whose key opens on an origin variable the call's row states
    /// no base for is neither an env-var finding nor a missing endpoint.
    #[test]
    fn a_call_with_no_stated_base_reports_neither_env_var_nor_missing() {
        let mut analyzer = Analyzer::new(Config::default());
        let mut graph = MountGraph::new();
        analyzer.calls.push(http_call(
            "POST",
            "${BILLING_API_URL}/usage/ingest",
            "src/route.ts:12",
        ));
        graph.data_calls.push(data_call_in(
            "POST",
            "${BILLING_API_URL}/usage/ingest",
            "src/route.ts:12",
            "web",
        ));

        let (findings, _verified, _edges) = analyzer.analyze_matches_with_mount_graph(&graph);

        assert!(
            !findings.iter().any(|f| matches!(
                f,
                Finding::EnvVarCall { .. } | Finding::MissingEndpoint { .. }
            )),
            "no stated base, so nothing to report: {findings:?}"
        );
    }

    /// N14a: a variable read in the PATH of a literal-host call is not the
    /// call's base. The call names no variable; it is judged by its host like
    /// any other literal-host call (an undeclared host is a gap, a declared
    /// one is silent).
    #[test]
    fn a_variable_in_the_path_of_a_literal_host_call_names_no_env_var() {
        let mut analyzer = Analyzer::new(Config::default());
        let mut graph = MountGraph::new();
        let route = "https://vendor.test/v1/projects/${PROJECT_ID}/models";
        analyzer
            .calls
            .push(http_call("POST", route, "src/client.ts:9"));
        let mut row = data_call_in("POST", route, "src/client.ts:9", "web");
        row.host = Some("vendor.test".to_string());
        graph.data_calls.push(row);

        let (findings, _verified, _edges) = analyzer.analyze_matches_with_mount_graph(&graph);

        assert!(
            !findings
                .iter()
                .any(|f| matches!(f, Finding::EnvVarCall { .. })),
            "a path variable is not a base: {findings:?}"
        );
    }

    #[test]
    fn test_analyze_matches_with_mount_graph_env_vars() {
        // Setup config with internal env vars
        let config = Config {
            internal_env_vars: ["API_URL".to_string()].into_iter().collect(),
            ..Config::default()
        };

        let mut analyzer = Analyzer::new(config);
        let mut mount_graph = MountGraph::new();

        // 1. Valid internal call (should match if endpoint exists, or report
        // missing): its base was declared, so the key is the bare path.
        // 2. Unclassified env var (not in internal/external list).
        // 3. Process.env pattern (detected as an env var by its stated base).
        for (key, written, env_var) in [
            ("/users", "${process.env.API_URL}", "API_URL"),
            ("${UNKNOWN_VAR}/posts", "${UNKNOWN_VAR}", "UNKNOWN_VAR"),
            (
                "${process.env.OTHER_VAR}/comments",
                "${process.env.OTHER_VAR}",
                "OTHER_VAR",
            ),
        ] {
            let (call, row) = env_base_call(key, written, env_var, "test.ts");
            analyzer.calls.push(call);
            mount_graph.data_calls.push(row);
        }

        // 4. Raw code pattern with UPPERCASE var (common in legacy code)
        // e.g. LEGACY_API_URL + "/users": no base was stated for it.
        let (call, _) = env_base_call("LEGACY_API_URL + \"/users\"", "", "", "test.ts");
        analyzer.calls.push(call);

        // Run analysis
        let (findings, _verified, _cross_repo_matches) =
            analyzer.analyze_matches_with_mount_graph(&mount_graph);

        // Check results
        // 1. Valid internal call surfaces as a missing endpoint (graph is
        // empty), carrying the normalized path and the typed call site.
        assert!(findings.iter().any(|f| matches!(
            f,
            Finding::MissingEndpoint { method, path, call_sites, .. }
                if method == "GET" && path == "/users" && call_sites == &vec!["test.ts".to_string()]
        )));

        // 2. Unclassified var becomes an env-var finding.
        assert!(findings.iter().any(|f| matches!(
            f,
            Finding::EnvVarCall { env_var, path, .. } if env_var == "UNKNOWN_VAR" && path == "/posts"
        )));

        // 3. Process.env var becomes an env-var finding too.
        assert!(findings.iter().any(|f| matches!(
            f,
            Finding::EnvVarCall { env_var, .. } if env_var == "OTHER_VAR"
        )));

        // 4. Raw, unresolved `LEGACY_API_URL + "/users"` expressions are now
        // dropped by is_valid_route_shape: the file-analyzer contract requires
        // composed URLs to be normalized to `${VAR}/path`, so a raw JS
        // expression here is unreliable. This is the same tightening that stops
        // bare uppercase identifiers (`CarrickApiKeys`, `DynamoDB`) from being
        // mis-reported as env-var calls.
        assert!(!findings.iter().any(|f| matches!(
            f,
            Finding::EnvVarCall { env_var, .. } if env_var == "LEGACY_API_URL"
        )));
    }

    /// Pin on the classification the egress channel reads (carrick#510).
    ///
    /// A call through a base declared in `externalEnvVars` is excluded from
    /// matching and reported as nothing at all: no missing endpoint, no
    /// env-var finding. An undeclared base still becomes an `EnvVarCall`.
    /// The channel records the excluded call elsewhere; if that recording ever
    /// starts changing this behaviour, this test is what fails.
    #[test]
    fn external_env_var_calls_stay_excluded_and_silent() {
        let config = Config {
            external_env_vars: ["BILLING_API".to_string()].into_iter().collect(),
            ..Config::default()
        };
        let mut analyzer = Analyzer::new(config);
        let mut graph = MountGraph::new();
        for (route, written, env_var) in [
            ("${BILLING_API}/invoices", "${BILLING_API}", "BILLING_API"),
            ("${UNKNOWN_API}/posts", "${UNKNOWN_API}", "UNKNOWN_API"),
        ] {
            let (call, row) = env_base_call(route, written, env_var, "src/client.ts:3");
            analyzer.calls.push(call);
            graph.data_calls.push(row);
        }

        let (findings, verified, cross_repo_matches) =
            analyzer.analyze_matches_with_mount_graph(&graph);

        assert!(
            !findings.iter().any(|f| matches!(
                f,
                Finding::EnvVarCall { env_var, .. } if env_var == "BILLING_API"
            )),
            "a declared-external base is not an env-var finding: {:?}",
            findings
        );
        assert!(
            !findings.iter().any(|f| matches!(
                f,
                Finding::MissingEndpoint { path, .. } if path == "/invoices"
            )),
            "a declared-external base is not a missing endpoint: {:?}",
            findings
        );
        assert!(
            findings.iter().any(|f| matches!(
                f,
                Finding::EnvVarCall { env_var, .. } if env_var == "UNKNOWN_API"
            )),
            "an undeclared base still reports: {:?}",
            findings
        );
        assert!(verified.is_empty());
        assert!(cross_repo_matches.is_empty());
    }

    /// The `externalDomains` half of the same rule, and the undeclared half
    /// (carrick-cloud#656, carrick#3468): a literal absolute URL to a host
    /// that is not declared internal is a third party, declared external or
    /// not. It reaches matching with its origin intact (see
    /// `UrlNormalizer::consumer_call_path`) and is excluded — no missing
    /// endpoint, no cross-repo edge. Had the origin been stripped to
    /// `/v1/charges`, the call would report as a gap in the service graph.
    #[test]
    fn literal_hosts_not_declared_internal_stay_excluded_and_silent() {
        let config = Config {
            external_domains: ["https://api.vendor.test".to_string()]
                .into_iter()
                .collect(),
            ..Config::default()
        };
        let mut analyzer = Analyzer::new(config);
        for route in [
            "https://api.vendor.test/v1/charges",
            "https://undeclared.test/v1/orders",
        ] {
            analyzer.calls.push(ApiEndpointDetails {
                key: OperationKey::http("GET", route),
                file_path: PathBuf::from("src/client.ts"),
                ..Default::default()
            });
        }

        let (findings, verified, cross_repo_matches) =
            analyzer.analyze_matches_with_mount_graph(&MountGraph::new());

        let missing: Vec<&str> = findings
            .iter()
            .filter_map(|f| match f {
                Finding::MissingEndpoint { path, .. } => Some(path.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            missing.is_empty(),
            "neither the declared nor the undeclared host reports a gap: {:?}",
            findings
        );
        assert!(verified.is_empty());
        assert!(cross_repo_matches.is_empty());
    }

    /// A call-site fixture for the host tests below.
    fn host_test_call(method: &str, url: &str) -> ApiEndpointDetails {
        ApiEndpointDetails {
            key: OperationKey::http(method, url),
            file_path: PathBuf::from("src/client.ts"),
            ..Default::default()
        }
    }

    fn host_test_route(method: &str, path: &str) -> crate::mount_graph::ResolvedEndpoint {
        crate::mount_graph::ResolvedEndpoint {
            declared_at: None,
            procedure: None,
            view_module: false,
            method: method.to_string(),
            path: path.to_string(),
            full_path: path.to_string(),
            handler: None,
            owner: "app".to_string(),
            file_location: "server.ts:10".to_string(),
            middleware_chain: vec![],
            repo_name: Some("api".to_string()),
            service_name: None,
            provenance: Default::default(),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            resolution_source: None,
            dispatch: None,
            handler_span: None,
            handler_file: None,
            address: None,
        }
    }

    /// A host nobody declares internal is neither a pair nor a wrong verb
    /// (carrick#3468): a vendor's root URL does not meet our `GET /`, and its
    /// `/v1/send` does not meet our `POST /v1/send`.
    #[test]
    fn an_undeclared_host_is_neither_a_pair_nor_a_wrong_verb() {
        let mut analyzer = Analyzer::new(Config::default());
        analyzer
            .calls
            .push(host_test_call("POST", "https://api.vendor.test"));
        analyzer
            .calls
            .push(host_test_call("POST", "https://api.vendor.test/v1/send"));
        let mut graph = MountGraph::new();
        graph.endpoints.push(host_test_route("GET", "/"));
        graph.endpoints.push(host_test_route("POST", "/v1/send"));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&graph);

        assert!(
            !findings.iter().any(|f| matches!(
                f,
                Finding::MethodMismatch { .. } | Finding::MissingEndpoint { .. }
            )),
            "an outside host reported: {findings:?}"
        );
        assert!(verified.is_empty(), "paired: {verified:?}");
        assert!(edges.is_empty());
    }

    /// The must-not-change guard at unit level: a host the merged config
    /// declares internal (and its subdomains) still pairs by its path.
    #[test]
    fn a_host_the_merged_config_declares_internal_pairs_by_path() {
        let config = Config {
            internal_domains: ["https://api.ledger.test".to_string()]
                .into_iter()
                .collect(),
            ..Config::default()
        };
        let mut graph = MountGraph::new();
        graph.endpoints.push(host_test_route("POST", "/jobs/run"));

        // One call per analysis: `verified` dedups by method and path.
        for url in [
            "https://api.ledger.test/jobs/run",
            "https://eu.api.ledger.test/jobs/run",
        ] {
            let mut analyzer = Analyzer::new(config.clone());
            analyzer.calls.push(host_test_call("POST", url));

            let (findings, verified, _edges) = analyzer.analyze_matches_with_mount_graph(&graph);

            assert!(
                !findings
                    .iter()
                    .any(|f| matches!(f, Finding::MissingEndpoint { .. })),
                "{url} went unpaired: {findings:?}"
            );
            assert_eq!(verified.len(), 1, "{url} pairs: {verified:?}");
        }
    }

    /// A consumer call whose path exists in the index under a different verb
    /// must surface exactly once, as a method-mismatch risk — not as a
    /// missing-endpoint + orphaned-endpoint pair.
    #[test]
    fn test_wrong_verb_call_surfaces_as_method_mismatch() {
        use crate::mount_graph::ResolvedEndpoint;

        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(ApiEndpointDetails {
            key: OperationKey::http("GET", "/api/orders"),
            file_path: PathBuf::from("client.ts:12"),
            ..Default::default()
        });

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/api/orders".to_string(),
            full_path: "/api/orders".to_string(),
            owner: "app".to_string(),
            file_location: "server.ts:10".to_string(),
            repo_name: Some("api".to_string()),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });

        let (findings, verified, _edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            findings,
            vec![
                Finding::method_mismatch(
                    "GET",
                    "/api/orders",
                    None,
                    vec!["client.ts:12".into()],
                    "POST",
                )
                .with_pair(Some("POST /api/orders~GET".to_string()))
                // No data-call row at the call: a candidate (carrick#1754).
                .with_edge_source(Some(crate::findings::EdgeSource::Candidate))
                .with_verdict_state(Some(crate::findings::VerdictState::NotChecked))
            ],
            "a wrong-verb call must surface once, as a risk"
        );
        // The producer is neither verified nor orphaned.
        assert!(verified.is_empty());
    }

    /// The finding's `edge_source` is folded over the rows the pairing rests
    /// on (cloud#599): one model row anywhere makes it a candidate, and it is
    /// a fact only when every row is one the source states.
    #[test]
    fn method_mismatch_edge_source_folds_producer_and_consumer_rows() {
        use crate::agents::file_analyzer_agent::ResolutionSource;
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        // (consumer call source, producer route source) -> expected edge_source
        let cases = [
            (
                Some(ResolutionSource::ImportedMember),
                Some(ResolutionSource::FileBasedRoute),
                Some(crate::findings::EdgeSource::Fact),
            ),
            (
                Some(ResolutionSource::Model),
                Some(ResolutionSource::FileBasedRoute),
                Some(crate::findings::EdgeSource::Candidate),
            ),
            (
                Some(ResolutionSource::ImportedMember),
                Some(ResolutionSource::Model),
                Some(crate::findings::EdgeSource::Candidate),
            ),
            (None, Some(ResolutionSource::FileBasedRoute), None),
        ];

        for (consumer_source, producer_source, expected) in cases {
            let mut analyzer = Analyzer::new(Config::default());
            analyzer.calls.push(ApiEndpointDetails {
                key: OperationKey::http("GET", "/api/orders"),
                file_path: PathBuf::from("client.ts:12"),
                resolution_source: consumer_source,
                ..Default::default()
            });

            let mut mount_graph = MountGraph::new();
            mount_graph.endpoints.push(ResolvedEndpoint {
                method: "POST".to_string(),
                path: "/api/orders".to_string(),
                full_path: "/api/orders".to_string(),
                owner: "app".to_string(),
                file_location: "server.ts:10".to_string(),
                repo_name: Some("api".to_string()),
                evidence: carrick_match::MatchEvidence::RouteDefinition,
                resolution_source: producer_source,
                ..Default::default()
            });
            mount_graph.data_calls.push(DataFetchingCall {
                procedure: None,
                method: "GET".to_string(),
                target_url: "/api/orders".to_string(),
                canonical_path: "/api/orders".to_string(),
                client: "fetch".to_string(),
                file_location: "client.ts:12".to_string(),
                call_kind: None,
                repo_name: Some("consumer-repo".to_string()),
                service_name: None,
                host: None,
                line: None,
                base: None,
                consumers_not_resolved: None,
                resolution_source: consumer_source,
                dispatch: None,
                role: None,
                reaches_request: None,
                library_semantics: Vec::new(),
                own_route: false,
                static_asset: None,
                claim: None,
            });

            let (findings, _verified, _edges) =
                analyzer.analyze_matches_with_mount_graph(&mount_graph);
            let sources: Vec<Option<crate::findings::EdgeSource>> = findings
                .iter()
                .filter_map(|f| match f {
                    Finding::MethodMismatch { edge_source, .. } => Some(*edge_source),
                    _ => None,
                })
                .collect();
            assert_eq!(
                sources,
                vec![expected],
                "consumer {consumer_source:?} + producer {producer_source:?}"
            );
        }
    }

    /// carrick#1754: a wrong-verb call this scan holds no data-call row for
    /// makes the method mismatch a candidate, whatever the other rows say, as
    /// a type mismatch's unheld consumer does (carrick#1735). The pairing has
    /// a side the scan cannot see, so it is not a fact, and the wire must say
    /// `candidate`: a missing field is enforced by the cloud's PR check. A row
    /// the scan holds that states no source still folds to unstated (the last
    /// case of the test above).
    #[test]
    fn a_method_mismatch_with_an_unheld_call_site_is_a_candidate() {
        use crate::agents::file_analyzer_agent::ResolutionSource::{
            FileBasedRoute, ImportedMember,
        };
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        // (call sites, the ones with a data-call row) -> one finding each.
        let cases: [(&[&str], &[&str]); 2] = [
            // A held fact site beside an unheld one on the same route.
            (
                &["web/src/client.ts:12", "web/src/other.ts:40"],
                &["web/src/client.ts:12"],
            ),
            // The only site is unheld (the held row is on another line).
            (&["web/src/client.ts:12"], &["web/src/client.ts:30"]),
        ];

        for (sites, held) in cases {
            let mut analyzer = Analyzer::new(Config::default());
            for site in sites {
                analyzer.calls.push(http_call("GET", "/api/orders", site));
            }
            let mut mount_graph = MountGraph::new();
            mount_graph.endpoints.push(ResolvedEndpoint {
                resolution_source: Some(FileBasedRoute),
                ..resolved("POST", "/api/orders")
            });
            for location in held {
                mount_graph.data_calls.push(DataFetchingCall {
                    procedure: None,
                    method: "GET".to_string(),
                    target_url: "/api/orders".to_string(),
                    canonical_path: "/api/orders".to_string(),
                    client: "fetch".to_string(),
                    file_location: location.to_string(),
                    call_kind: None,
                    repo_name: Some("web".to_string()),
                    service_name: None,
                    host: None,
                    line: None,
                    base: None,
                    consumers_not_resolved: None,
                    resolution_source: Some(ImportedMember),
                    dispatch: None,
                    role: None,
                    reaches_request: None,
                    library_semantics: Vec::new(),
                    own_route: false,
                    static_asset: None,
                    claim: None,
                });
            }

            let (findings, _verified, _edges) =
                analyzer.analyze_matches_with_mount_graph(&mount_graph);
            let mismatches: Vec<&Finding> = findings
                .iter()
                .filter(|f| matches!(f, Finding::MethodMismatch { .. }))
                .collect();
            assert_eq!(mismatches.len(), 1, "sites {sites:?}: {findings:?}");
            let wire = serde_json::to_value(mismatches[0]).expect("a finding serializes");
            assert_eq!(
                wire["edge_source"], "candidate",
                "sites {sites:?}, held {held:?}: a call the scan holds no row for is not a fact; got {wire}"
            );
        }
    }

    /// One non-HTTP row as the cross-repo merge leaves it.
    fn protocol_row(
        key: OperationKey,
        file_path: &str,
        service: &str,
        resolution_source: Option<crate::agents::file_analyzer_agent::ResolutionSource>,
    ) -> ApiEndpointDetails {
        ApiEndpointDetails {
            key,
            file_path: PathBuf::from(file_path),
            service_name: Some(service.to_string()),
            resolution_source,
            ..Default::default()
        }
    }

    fn type_mismatch_sources(analyzer: &Analyzer) -> Vec<Option<crate::findings::EdgeSource>> {
        analyzer
            .get_type_mismatch_findings()
            .iter()
            .map(|finding| match finding {
                Finding::TypeMismatch { edge_source, .. } => *edge_source,
                other => panic!("expected a TypeMismatch finding, got {other:?}"),
            })
            .collect()
    }

    /// carrick#1626: a pub/sub, socket or GraphQL type mismatch folds the
    /// sources of the rows it rests on, as an HTTP one does. A model row on
    /// either side makes it a candidate (ruling A, 2026-10-01: a model-only
    /// non-HTTP row's mismatch no longer fails a PR check); rows that stated
    /// nothing leave it unstated, as before.
    #[test]
    fn a_non_http_type_mismatch_folds_the_rows_behind_it() {
        use crate::agents::file_analyzer_agent::ResolutionSource::Model;
        use crate::operation::{GraphqlOperationKind, SocketDirection};

        let operations = [
            (
                OperationKey::pubsub("orders.created"),
                "PUBSUB",
                "orders.created",
            ),
            (
                OperationKey::socket("order:placed", SocketDirection::ClientToServer),
                "SOCKET",
                "CLIENT->SERVER|order:placed",
            ),
            (
                OperationKey::graphql(GraphqlOperationKind::Query, "orders"),
                "GRAPHQL",
                "query|orders",
            ),
        ];
        // (producer source, consumer source) -> expected edge_source
        let cases = [
            (
                Some(Model),
                Some(Model),
                Some(crate::findings::EdgeSource::Candidate),
            ),
            (
                None,
                Some(Model),
                Some(crate::findings::EdgeSource::Candidate),
            ),
            (
                Some(Model),
                None,
                Some(crate::findings::EdgeSource::Candidate),
            ),
            (None, None, None),
        ];
        for (key, pseudo_method, identity) in &operations {
            for (producer_source, consumer_source, expected) in cases {
                let mut analyzer = analyzer_with_outcomes(vec![outcome(
                    pseudo_method,
                    identity,
                    "web/src/client.ts:9",
                    VerdictBucket::Incompatible,
                    Some("Type 'A' is not assignable to type 'B'"),
                )]);
                analyzer.endpoints.push(protocol_row(
                    key.clone(),
                    "orders-svc/src/server.ts:5",
                    "producer-svc",
                    producer_source,
                ));
                analyzer.calls.push(protocol_row(
                    key.clone(),
                    "web/src/client.ts:9",
                    "consumer-svc",
                    consumer_source,
                ));
                assert_eq!(
                    type_mismatch_sources(&analyzer),
                    vec![expected],
                    "{pseudo_method} {identity}: producer {producer_source:?} + consumer \
                     {consumer_source:?}"
                );
            }
        }
    }

    /// Plan B1 (cloud#1421): the edge source each stored verdict site carries
    /// is the fold the site's `type_mismatch` finding carries, computed by
    /// the one function, and it is filed for a site whose check agreed too
    /// (no finding there, but the site is still stored).
    #[test]
    fn the_stored_site_source_is_the_findings_fold() {
        use crate::agents::file_analyzer_agent::ResolutionSource::{LibraryClaim, Model};
        use crate::findings::EdgeSource;

        let topic = || OperationKey::pubsub("orders.created");
        // (producer source, consumer source, consumer row held) -> expected
        let cases = [
            (
                Some(LibraryClaim),
                Some(LibraryClaim),
                true,
                Some(EdgeSource::Fact),
            ),
            (
                Some(Model),
                Some(LibraryClaim),
                true,
                Some(EdgeSource::Candidate),
            ),
            (None, None, true, None),
            (
                Some(LibraryClaim),
                Some(LibraryClaim),
                false,
                Some(EdgeSource::Candidate),
            ),
        ];
        for bucket in [VerdictBucket::Incompatible, VerdictBucket::Compatible] {
            for (producer_source, consumer_source, held, expected) in cases {
                let filed = outcome(
                    "PUBSUB",
                    "orders.created",
                    "web/src/client.ts:9",
                    bucket,
                    Some("Type 'A' is not assignable to type 'B'"),
                );
                let mut analyzer = analyzer_with_outcomes(vec![filed.clone()]);
                analyzer.endpoints.push(protocol_row(
                    topic(),
                    "orders-svc/src/server.ts:5",
                    "producer-svc",
                    producer_source,
                ));
                if held {
                    analyzer.calls.push(protocol_row(
                        topic(),
                        "web/src/client.ts:9",
                        "consumer-svc",
                        consumer_source,
                    ));
                }
                let stored = analyzer
                    .pair_directions_with_sources()
                    .edge_sources
                    .get(&verdict_key_of_outcome(&filed))
                    .copied()
                    .flatten();
                let case =
                    format!("{bucket:?}: {producer_source:?} + {consumer_source:?}, held {held}");
                assert_eq!(stored, expected, "{case}");
                if bucket == VerdictBucket::Incompatible {
                    assert_eq!(type_mismatch_sources(&analyzer), vec![stored], "{case}");
                }
            }
        }
    }

    /// The consumer row behind a verdict is looked up by its protocol as well
    /// as its `file:line`: an HTTP call and a pub/sub publish written on one
    /// line are two rows, and neither may lend the other its source.
    #[test]
    fn a_consumer_row_is_found_by_protocol_as_well_as_line() {
        use crate::agents::file_analyzer_agent::ResolutionSource::{
            FileBasedRoute, ImportedMember,
        };
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let mut analyzer = analyzer_with_outcomes(vec![
            outcome(
                "PUBSUB",
                "orders.created",
                "web/src/client.ts:9",
                VerdictBucket::Incompatible,
                None,
            ),
            outcome(
                "POST",
                "/api/orders",
                "web/src/client.ts:9",
                VerdictBucket::Incompatible,
                None,
            ),
        ]);
        // The pub/sub publish on line 9 is a row the scanner backfilled: it
        // states no source. So does its subscriber.
        analyzer.endpoints.push(protocol_row(
            OperationKey::pubsub("orders.created"),
            "orders-svc/src/server.ts:5",
            "producer-svc",
            None,
        ));
        analyzer.calls.push(protocol_row(
            OperationKey::pubsub("orders.created"),
            "web/src/client.ts:9",
            "consumer-svc",
            None,
        ));
        // The HTTP request on the same line is a fact, and so is its route.
        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/api/orders".to_string(),
            full_path: "/api/orders".to_string(),
            owner: "app".to_string(),
            file_location: "orders-svc/src/routes.ts:10".to_string(),
            repo_name: Some("orders-svc".to_string()),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            resolution_source: Some(FileBasedRoute),
            ..Default::default()
        });
        mount_graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "/api/orders".to_string(),
            canonical_path: "/api/orders".to_string(),
            client: "fetch".to_string(),
            file_location: "web/src/client.ts:9".to_string(),
            call_kind: None,
            repo_name: Some("web".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: Some(ImportedMember),
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });
        analyzer.mount_graph = Some(mount_graph);

        assert_eq!(
            type_mismatch_sources(&analyzer),
            vec![None, Some(crate::findings::EdgeSource::Fact)],
            "the pub/sub mismatch states nothing; the HTTP one is a fact"
        );
    }

    /// carrick#1735: a verdict reached at a consumer call this scan holds no
    /// row for is a candidate, whatever its producer rows say. The pairing
    /// has a side the scan cannot see, so it is not a fact, and the PR check
    /// must not fail on it while it lists the same mismatch on a model row as
    /// a candidate. The wire says `candidate`, the value the cloud already
    /// reads as not enforced; a missing field would be enforced.
    #[test]
    fn a_verdict_whose_consumer_row_is_not_held_is_a_candidate() {
        use crate::agents::file_analyzer_agent::ResolutionSource::{
            FileBasedRoute, ImportedMember, LibraryClaim,
        };
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let mut analyzer = analyzer_with_outcomes(vec![
            outcome(
                "POST",
                "/api/orders",
                "web/src/client.ts:9",
                VerdictBucket::Incompatible,
                None,
            ),
            outcome(
                "PUBSUB",
                "orders.created",
                "web/src/client.ts:9",
                VerdictBucket::Incompatible,
                None,
            ),
        ]);
        // Both producers are facts.
        analyzer.endpoints.push(protocol_row(
            OperationKey::pubsub("orders.created"),
            "orders-svc/src/server.ts:5",
            "producer-svc",
            Some(LibraryClaim),
        ));
        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/api/orders".to_string(),
            full_path: "/api/orders".to_string(),
            owner: "app".to_string(),
            file_location: "orders-svc/src/routes.ts:10".to_string(),
            repo_name: Some("orders-svc".to_string()),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            resolution_source: Some(FileBasedRoute),
            ..Default::default()
        });
        // The one call row the scan holds in that file is on another line,
        // and there is no pub/sub call row at all.
        mount_graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "/api/orders".to_string(),
            canonical_path: "/api/orders".to_string(),
            client: "fetch".to_string(),
            file_location: "web/src/client.ts:30".to_string(),
            call_kind: None,
            repo_name: Some("web".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: Some(ImportedMember),
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });
        analyzer.mount_graph = Some(mount_graph);

        assert_eq!(
            type_mismatch_sources(&analyzer),
            vec![
                Some(crate::findings::EdgeSource::Candidate),
                Some(crate::findings::EdgeSource::Candidate),
            ],
            "a consumer the scan holds no row for is not a fact, on any protocol"
        );
        for finding in analyzer.get_type_mismatch_findings() {
            let wire = serde_json::to_value(&finding).expect("a finding serializes");
            assert_eq!(wire["edge_source"], "candidate", "got: {wire}");
        }
    }

    /// An index blob written before non-HTTP rows carried a source reads
    /// exactly as it did: no `resolution_source` on either side, so the
    /// mismatch states no edge source, and the cloud keeps enforcing it.
    #[test]
    fn a_non_http_row_from_an_older_blob_states_no_source() {
        let row = |file: &str, service: &str| -> ApiEndpointDetails {
            serde_json::from_value(serde_json::json!({
                "owner": null,
                "key": { "protocol": "pubsub", "topic": "orders.created" },
                "params": [],
                "request_body": null,
                "response_body": null,
                "handler_name": null,
                "request_type": null,
                "response_type": null,
                "file_path": file,
                "service_name": service,
                "provenance": "route"
            }))
            .expect("an older row reads")
        };
        let mut analyzer = analyzer_with_outcomes(vec![outcome(
            "PUBSUB",
            "orders.created",
            "web/src/client.ts:9",
            VerdictBucket::Incompatible,
            None,
        )]);
        analyzer
            .endpoints
            .push(row("orders-svc/src/server.ts:5", "producer-svc"));
        analyzer
            .calls
            .push(row("web/src/client.ts:9", "consumer-svc"));
        assert!(analyzer.calls[0].resolution_source.is_none());
        assert_eq!(type_mismatch_sources(&analyzer), vec![None]);
    }

    /// A row stated through verified library claims (carrick#1662) carries
    /// `resolution_source: library_claim`, `name_scope` and
    /// `library_semantics` beside its key, whose name stays the literal (the
    /// wire pinned on carrick#1564, section 4). A row without them, from any
    /// other source or an older blob, carries neither key and reads as
    /// before.
    #[test]
    fn a_library_claim_row_carries_its_scope_and_claims_and_an_older_row_neither() {
        use crate::agents::file_analyzer_agent::ResolutionSource;
        use carrick_match::NameScope;
        let older: ApiEndpointDetails = serde_json::from_value(serde_json::json!({
            "owner": null,
            "key": { "protocol": "pubsub", "topic": "send-email" },
            "params": [],
            "request_body": null,
            "response_body": null,
            "handler_name": null,
            "request_type": null,
            "response_type": null,
            "file_path": "src/tasks.ts:2",
            "provenance": "route"
        }))
        .expect("an older row reads");
        assert!(older.name_scope.is_none());
        assert!(older.library_semantics.is_empty());
        let wire = serde_json::to_value(&older).expect("serialize");
        assert!(wire.get("name_scope").is_none(), "{wire}");
        assert!(wire.get("library_semantics").is_none(), "{wire}");

        let stated = ApiEndpointDetails {
            resolution_source: Some(ResolutionSource::LibraryClaim),
            name_scope: Some(NameScope {
                scope: "service".to_string(),
                namespace: Some("task".to_string()),
            }),
            library_semantics: vec!["@fixture/jobs@3:task:make:call:()".to_string()],
            ..older.clone()
        };
        let wire = serde_json::to_value(&stated).expect("serialize");
        assert_eq!(wire["resolution_source"], "library_claim");
        assert_eq!(
            wire["name_scope"],
            serde_json::json!({ "scope": "service", "namespace": "task" })
        );
        assert_eq!(
            wire["library_semantics"],
            serde_json::json!(["@fixture/jobs@3:task:make:call:()"])
        );
        assert_eq!(
            wire["key"]["topic"], "send-email",
            "the name stays the literal"
        );
        let global = ApiEndpointDetails {
            name_scope: Some(NameScope {
                scope: "global".to_string(),
                namespace: None,
            }),
            ..stated.clone()
        };
        assert_eq!(
            serde_json::to_value(&global).expect("serialize")["name_scope"],
            serde_json::json!({ "scope": "global", "namespace": null }),
            "a missing namespace is written null, as the cloud reads it"
        );
        let back: ApiEndpointDetails = serde_json::from_value(wire).expect("reads back");
        assert_eq!(back.name_scope, stated.name_scope);
        assert_eq!(back.library_semantics, stated.library_semantics);
        assert!(!ResolutionSource::LibraryClaim.is_candidate());
    }

    /// `name_scope` is read as the cloud's `readNameScope` reads it
    /// (carrick#1662, carrick#1663): a scope this build has no word for is
    /// kept, and anything malformed states no scope, so a peer blob holding
    /// one malformed row still reads whole.
    #[test]
    fn a_peer_row_s_malformed_name_scope_reads_as_none_and_never_fails_the_blob() {
        let row = |name_scope: serde_json::Value| {
            serde_json::json!({
                "owner": null,
                "key": { "protocol": "pubsub", "topic": "orders.created" },
                "params": [],
                "request_body": null,
                "response_body": null,
                "handler_name": null,
                "request_type": null,
                "response_type": null,
                "file_path": "src/orders.ts:3",
                "provenance": "route",
                "resolution_source": "library_claim",
                "name_scope": name_scope
            })
        };
        let rows: Vec<ApiEndpointDetails> = serde_json::from_value(serde_json::json!([
            row(serde_json::json!({ "scope": "global", "namespace": null })),
            row(serde_json::json!({ "scope": "tenant", "namespace": "task" })),
            row(serde_json::json!({ "scope": 3 })),
            row(serde_json::json!({ "scope": "" })),
            row(serde_json::json!("global")),
            row(serde_json::json!(null)),
            row(serde_json::json!({ "scope": "service", "namespace": 7 })),
        ]))
        .expect("one malformed row never fails the blob");
        let read: Vec<Option<carrick_match::NameScope>> =
            rows.into_iter().map(|row| row.name_scope).collect();
        let scope = |scope: &str, namespace: Option<&str>| {
            Some(carrick_match::NameScope {
                scope: scope.to_string(),
                namespace: namespace.map(str::to_string),
            })
        };
        assert_eq!(
            read,
            vec![
                scope("global", None),
                scope("tenant", Some("task")),
                None,
                None,
                None,
                None,
                scope("service", None),
            ]
        );
        assert!(!read[1].as_ref().expect("kept").crosses_services());
    }

    /// A non-HTTP verdict names one producer service and one consumer
    /// service, and only their rows are folded: another service subscribing
    /// to the same topic, or calling from the same `file:line` in its own
    /// repo, lends the verdict nothing. The cloud's dashboard and
    /// `check_compatibility` fold the same way, so the PR check and they
    /// agree.
    /// A verdict rests only on the producer rows its call pairs with under
    /// the name-scope rule (carrick#1663), as the cloud folds a pair. The
    /// producer service holds two global `jobs.done` rows of two kinds; the
    /// call states a null namespace, so the task row is another operation:
    /// neither its source nor its provenance reaches the finding.
    #[test]
    fn a_non_http_type_mismatch_folds_only_the_rows_its_call_pairs_with() {
        use crate::agents::file_analyzer_agent::ResolutionSource::{LibraryClaim, Model};
        use crate::findings::EdgeSource;
        use crate::operation::EndpointProvenance;

        let topic = || serde_json::json!({ "protocol": "pubsub", "topic": "jobs.done" });
        let null = serde_json::json!({ "scope": "global", "namespace": null });
        let task = serde_json::json!({ "scope": "global", "namespace": "task" });
        let mut analyzer = analyzer_with_outcomes(vec![outcome(
            "PUBSUB",
            "jobs.done",
            "src/client.ts:9",
            VerdictBucket::Incompatible,
            None,
        )]);
        let mut task_row = peer_row(topic(), "src/tasks.ts:4", "producer-svc", Some(&task));
        task_row.resolution_source = Some(Model);
        task_row.provenance = EndpointProvenance::Route;
        let mut topic_row = peer_row(topic(), "src/subscribe.ts:7", "producer-svc", Some(&null));
        topic_row.resolution_source = Some(LibraryClaim);
        topic_row.provenance = EndpointProvenance::Mock;
        analyzer.endpoints.extend([task_row, topic_row]);
        let mut call = peer_row(topic(), "src/client.ts:9", "consumer-svc", Some(&null));
        call.resolution_source = Some(LibraryClaim);
        analyzer.calls.push(call);

        let findings = analyzer.get_type_mismatch_findings();
        let [
            Finding::TypeMismatch {
                edge_source,
                producer_provenance,
                ..
            },
        ] = findings.as_slice()
        else {
            panic!("expected one TypeMismatch finding, got {findings:?}");
        };
        assert_eq!(*edge_source, Some(EdgeSource::Fact));
        assert_eq!(*producer_provenance, EndpointProvenance::Mock);
    }

    /// PJ-S2 test 6: a mismatch a model's answer decided is a `type_mismatch`
    /// finding graded candidate and unresolved, here and on the stored
    /// direction; one the model only agreed with stays the compiler's fact.
    #[test]
    fn a_model_decided_mismatch_is_a_candidate_and_an_agreed_one_a_fact() {
        use crate::agents::file_analyzer_agent::ResolutionSource::LibraryClaim;
        use crate::engine::type_compat_v2::pair_judge::{
            CompilerVerdict, Effect, PairAnswer, PairJudgement,
        };
        use crate::findings::{EdgeSource, VerdictState};

        let topic = || serde_json::json!({ "protocol": "pubsub", "topic": "jobs.done" });
        let null = serde_json::json!({ "scope": "global", "namespace": null });
        let with_rows = |outcome: PairCheckOutcome| {
            let mut analyzer = analyzer_with_outcomes(vec![outcome]);
            let mut topic_row =
                peer_row(topic(), "src/subscribe.ts:7", "producer-svc", Some(&null));
            topic_row.resolution_source = Some(LibraryClaim);
            analyzer.endpoints.push(topic_row);
            let mut call = peer_row(topic(), "src/client.ts:9", "consumer-svc", Some(&null));
            call.resolution_source = Some(LibraryClaim);
            analyzer.calls.push(call);
            analyzer
        };
        let judged = |effect: Effect, resolved: bool| {
            let mut row = outcome(
                "PUBSUB",
                "jobs.done",
                "src/client.ts:9",
                VerdictBucket::Incompatible,
                Some("the model's sentence"),
            );
            row.resolved = resolved;
            row.unresolved_reason = (!resolved).then(|| "unsure".to_string());
            row.judgement = Some(PairJudgement {
                answer: PairAnswer::Incompatible,
                reason: "raw text".to_string(),
                effect,
                fresh: true,
                compiler: CompilerVerdict {
                    bucket: VerdictBucket::Unverifiable,
                    gate: None,
                    diagnostic: None,
                    resolved: false,
                    unresolved_reason: None,
                    notes: Vec::new(),
                    consumer_reads: Vec::new(),
                },
            });
            row
        };
        let finding = |analyzer: &Analyzer| match analyzer.get_type_mismatch_findings().as_slice() {
            [
                Finding::TypeMismatch {
                    edge_source,
                    verdict_state,
                    ..
                },
            ] => (*edge_source, *verdict_state),
            other => panic!("expected one TypeMismatch finding, got {other:?}"),
        };
        let stored = |analyzer: &Analyzer| {
            analyzer
                .pair_directions_with_sources()
                .edge_sources
                .values()
                .copied()
                .collect::<Vec<_>>()
        };

        let decided = with_rows(judged(Effect::Decided, false));
        assert_eq!(
            finding(&decided),
            (Some(EdgeSource::Candidate), Some(VerdictState::Unresolved))
        );
        assert_eq!(stored(&decided), vec![Some(EdgeSource::Candidate)]);

        let agreed = with_rows(judged(Effect::Agreed, true));
        assert_eq!(
            finding(&agreed),
            (Some(EdgeSource::Fact), Some(VerdictState::Resolved))
        );
        assert_eq!(stored(&agreed), vec![Some(EdgeSource::Fact)]);
    }

    /// PJ-S3: an edge's verdict is what the compiler proved. A pair a model
    /// decided is compatible only on the model's word (`resolved` false), so
    /// the edge, and the Verified table that reads it, says "reached, not
    /// verified" and never "compiler-compared".
    #[test]
    fn an_edge_a_model_decided_compatible_is_not_compiler_compared() {
        use crate::engine::type_compat_v2::pair_judge::{
            CompilerVerdict, Effect, PairAnswer, PairJudgement,
        };
        let mut judged = outcome(
            "GET",
            "/widgets",
            PAYMENTS_CONSUMER_LOC,
            VerdictBucket::Compatible,
            None,
        );
        judged.judgement = Some(PairJudgement {
            answer: PairAnswer::Compatible,
            reason: "raw".to_string(),
            effect: Effect::Decided,
            fresh: true,
            compiler: CompilerVerdict {
                bucket: VerdictBucket::Unverifiable,
                gate: None,
                diagnostic: None,
                resolved: false,
                unresolved_reason: None,
                notes: Vec::new(),
                consumer_reads: Vec::new(),
            },
        });
        let mut matches = vec![edge("http|GET|/widgets")];
        apply_pair_outcomes(std::slice::from_ref(&judged), &mut matches);
        assert_eq!(matches[0].type_verdict, Some(TypeVerdict::Unverifiable));
        assert_eq!(matches[0].type_compatible, None);

        // The model only agreeing with a compiler's compatible changes nothing.
        let mut agreed = judged;
        agreed.judgement.as_mut().unwrap().effect = Effect::Agreed;
        let mut matches = vec![edge("http|GET|/widgets")];
        apply_pair_outcomes(std::slice::from_ref(&agreed), &mut matches);
        assert_eq!(matches[0].type_verdict, Some(TypeVerdict::Compatible));
    }

    /// PJ-S3: main's recomputed answer says which sites a model decided, so
    /// the PR comparison can tell main's guess from main's proof.
    #[test]
    fn type_sites_name_the_sites_a_model_decided() {
        use crate::engine::type_compat_v2::pair_judge::{
            CompilerVerdict, Effect, PairAnswer, PairJudgement,
        };
        let judged = |effect: Effect| {
            let mut row = outcome(
                "GET",
                "/widgets",
                "src/client.ts:9",
                VerdictBucket::Incompatible,
                Some("sentence"),
            );
            row.judgement = Some(PairJudgement {
                answer: PairAnswer::Incompatible,
                reason: "raw".to_string(),
                effect,
                fresh: true,
                compiler: CompilerVerdict {
                    bucket: VerdictBucket::Unverifiable,
                    gate: None,
                    diagnostic: None,
                    resolved: false,
                    unresolved_reason: None,
                    notes: Vec::new(),
                    consumer_reads: Vec::new(),
                },
            });
            row
        };
        let decided = |effect: Effect| {
            let sites = analyzer_with_outcomes(vec![judged(effect)]).type_sites();
            assert_eq!(sites.len(), 1);
            sites[0].model_decided
        };
        assert!(decided(Effect::Decided));
        assert!(!decided(Effect::Agreed));
        let plain = analyzer_with_outcomes(vec![outcome(
            "GET",
            "/widgets",
            "src/client.ts:9",
            VerdictBucket::Incompatible,
            None,
        )]);
        assert!(!plain.type_sites()[0].model_decided);
    }

    /// Model-built index T3 (R7): a mismatch on a pair whose side was read at
    /// a place a model found is a stated finding, `candidate`, whatever the
    /// rows' sources, here and in every surface that reads the pair's
    /// direction; a peer's side is marked by its own blob's manifest.
    #[test]
    fn a_type_mismatch_on_a_side_read_at_a_model_place_is_a_candidate() {
        use crate::agents::file_analyzer_agent::ResolutionSource::LibraryClaim;
        use crate::cloud_storage::ManifestAnchorOrigin;
        use crate::findings::EdgeSource;

        let topic = || serde_json::json!({ "protocol": "pubsub", "topic": "jobs.done" });
        let null = serde_json::json!({ "scope": "global", "namespace": null });
        let fact_rows = |analyzer: &mut Analyzer| {
            let mut topic_row =
                peer_row(topic(), "src/subscribe.ts:7", "producer-svc", Some(&null));
            topic_row.resolution_source = Some(LibraryClaim);
            analyzer.endpoints.push(topic_row);
            let mut call = peer_row(topic(), "src/client.ts:9", "consumer-svc", Some(&null));
            call.resolution_source = Some(LibraryClaim);
            analyzer.calls.push(call);
        };
        let mismatch = || {
            let mut judged = outcome(
                "PUBSUB",
                "jobs.done",
                "src/client.ts:9",
                VerdictBucket::Incompatible,
                None,
            );
            judged.resolved = true;
            judged
        };
        let entry = |alias: &str, placed: bool| -> crate::cloud_storage::TypeManifestEntry {
            let mut entry: crate::cloud_storage::TypeManifestEntry =
                serde_json::from_value(serde_json::json!({
                    "protocol": "pubsub", "topic": "jobs.done",
                    "role": "producer", "type_kind": "request", "type_alias": alias,
                    "file_path": "src/subscribe.ts", "line_number": 7, "is_explicit": false,
                    "type_state": "implicit",
                    "evidence": {
                        "file_path": "src/subscribe.ts", "span_start": null, "span_end": null,
                        "line_number": 7, "infer_kind": "expression", "is_explicit": false,
                        "type_state": "implicit"
                    }
                }))
                .expect("an entry reads");
            entry.anchor_origin = placed.then_some(ManifestAnchorOrigin::ModelPlace);
            entry
        };
        let edge = |analyzer: &Analyzer| {
            let findings = analyzer.get_type_mismatch_findings();
            match findings.as_slice() {
                [Finding::TypeMismatch { edge_source, .. }] => *edge_source,
                other => panic!("expected one TypeMismatch finding, got {other:?}"),
            }
        };

        // The services whose own blob holds each entry.
        let blob = |service: &str, entries: Vec<crate::cloud_storage::TypeManifestEntry>| {
            let mut blob: crate::cloud_storage::CloudRepoData =
                serde_json::from_value(serde_json::json!({
                    "repo_name": "shop", "service_name": service, "endpoints": [],
                    "calls": [], "mounts": [], "apps": {}, "imported_handlers": [],
                    "function_definitions": {}, "config_json": null, "package_json": null,
                    "packages": null, "last_updated": "2026-12-14T00:00:00Z",
                    "commit_hash": "abc"
                }))
                .expect("a minimal blob reads");
            blob.type_manifest = Some(entries);
            blob
        };
        let judged = |analyzer: &Analyzer| -> (bool, bool) {
            let sites = analyzer.type_sites();
            (sites[0].incompatible, sites[0].resolved)
        };

        // Control: the same pair with no model place is a fact, and main's
        // copy counts it as judged.
        let mut analyzer = analyzer_with_outcomes(vec![mismatch()]);
        fact_rows(&mut analyzer);
        analyzer
            .set_model_placed_sides(&[blob("producer-svc", vec![entry("Producer_Alias", false)])]);
        assert_eq!(edge(&analyzer), Some(EdgeSource::Fact));
        assert_eq!(judged(&analyzer), (true, true));

        // The same alias marked in another service's blob names another side.
        let mut analyzer = analyzer_with_outcomes(vec![mismatch()]);
        fact_rows(&mut analyzer);
        analyzer
            .set_model_placed_sides(&[blob("elsewhere-svc", vec![entry("Producer_Alias", true)])]);
        assert_eq!(edge(&analyzer), Some(EdgeSource::Fact));

        for (service, placed) in [
            ("producer-svc", "Producer_Alias"),
            ("consumer-svc", "Consumer_Alias"),
        ] {
            let mut analyzer = analyzer_with_outcomes(vec![mismatch()]);
            fact_rows(&mut analyzer);
            analyzer.set_model_placed_sides(&[blob(service, vec![entry(placed, true)])]);
            assert_eq!(edge(&analyzer), Some(EdgeSource::Candidate), "{placed}");
            let directions = analyzer.pair_directions_with_sources();
            assert!(
                directions
                    .edge_sources
                    .values()
                    .all(|source| *source == Some(EdgeSource::Candidate)),
                "{placed}: {:?}",
                directions.edge_sources
            );
            // As main's copy, a stated verdict is no judgement: it never makes
            // a pull request's finding read as already on main, nor as new.
            assert_eq!(judged(&analyzer), (false, false), "{placed}");
        }
    }

    #[test]
    fn a_non_http_type_mismatch_folds_only_the_named_services_rows() {
        use crate::agents::file_analyzer_agent::ResolutionSource::Model;

        let topic = || OperationKey::pubsub("orders.created");
        let mut analyzer = analyzer_with_outcomes(vec![outcome(
            "PUBSUB",
            "orders.created",
            "src/client.ts:9",
            VerdictBucket::Incompatible,
            None,
        )]);
        // The named producer's subscriber states no source; another service's
        // subscriber of the same topic is the model's.
        analyzer.endpoints.push(protocol_row(
            topic(),
            "src/server.ts:5",
            "producer-svc",
            None,
        ));
        analyzer.endpoints.push(protocol_row(
            topic(),
            "src/audit.ts:3",
            "audit-svc",
            Some(Model),
        ));
        // The named consumer's publish states no source; another repo has a
        // model publish at the same repo-relative `file:line`, inserted last.
        analyzer.calls.push(protocol_row(
            topic(),
            "src/client.ts:9",
            "consumer-svc",
            None,
        ));
        analyzer.calls.push(protocol_row(
            topic(),
            "src/client.ts:9",
            "admin-svc",
            Some(Model),
        ));
        assert_eq!(type_mismatch_sources(&analyzer), vec![None]);
    }

    /// A non-HTTP producer the index tags as a mock carries that tag onto its
    /// type mismatch, as an HTTP one does (#380).
    #[test]
    fn a_non_http_type_mismatch_names_a_mock_producer() {
        let mut analyzer = analyzer_with_outcomes(vec![outcome(
            "PUBSUB",
            "orders.created",
            "web/src/client.ts:9",
            VerdictBucket::Incompatible,
            None,
        )]);
        let mut producer = protocol_row(
            OperationKey::pubsub("orders.created"),
            "orders-svc/src/mocks/server.ts:5",
            "producer-svc",
            None,
        );
        producer.provenance = crate::operation::EndpointProvenance::Mock;
        analyzer.endpoints.push(producer);
        let findings = analyzer.get_type_mismatch_findings();
        let Finding::TypeMismatch {
            producer_provenance,
            ..
        } = &findings[0]
        else {
            panic!("expected a TypeMismatch finding, got {:?}", findings[0]);
        };
        assert_eq!(
            *producer_provenance,
            crate::operation::EndpointProvenance::Mock
        );
    }

    /// A call-site-evidence entry is not a producer (#379), so its (usually
    /// model-stated) row must not demote the deterministic route it shares a
    /// key with.
    #[test]
    fn edge_source_ignores_call_site_evidence_entries() {
        use crate::agents::file_analyzer_agent::ResolutionSource;
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let mut analyzer = Analyzer::new(Config::default());
        analyzer.calls.push(ApiEndpointDetails {
            key: OperationKey::http("GET", "/api/orders"),
            file_path: PathBuf::from("client.ts:12"),
            resolution_source: Some(ResolutionSource::ImportedMember),
            ..Default::default()
        });

        let mut mount_graph = MountGraph::new();
        for (evidence, source) in [
            (
                carrick_match::MatchEvidence::RouteDefinition,
                Some(ResolutionSource::FileBasedRoute),
            ),
            (
                carrick_match::MatchEvidence::CallSite,
                Some(ResolutionSource::Model),
            ),
        ] {
            mount_graph.endpoints.push(ResolvedEndpoint {
                method: "POST".to_string(),
                path: "/api/orders".to_string(),
                full_path: "/api/orders".to_string(),
                owner: "app".to_string(),
                file_location: "server.ts:10".to_string(),
                repo_name: Some("api".to_string()),
                evidence,
                resolution_source: source,
                ..Default::default()
            });
        }
        mount_graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "GET".to_string(),
            target_url: "/api/orders".to_string(),
            canonical_path: "/api/orders".to_string(),
            client: "fetch".to_string(),
            file_location: "client.ts:12".to_string(),
            call_kind: None,
            repo_name: Some("consumer-repo".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: Some(ResolutionSource::ImportedMember),
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });

        let (findings, _verified, _edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);
        let sources: Vec<Option<crate::findings::EdgeSource>> = findings
            .iter()
            .filter_map(|f| match f {
                Finding::MethodMismatch { edge_source, .. } => Some(*edge_source),
                _ => None,
            })
            .collect();
        assert_eq!(sources, vec![Some(crate::findings::EdgeSource::Fact)]);
    }

    /// A view module's route carries the marker onto its orphan row, so the
    /// renderers can leave a page's own data endpoint out of the unconsumed
    /// section (R1b, cloud#599).
    #[test]
    fn orphaned_endpoint_carries_the_view_module_marker() {
        use crate::mount_graph::ResolvedEndpoint;

        let analyzer = Analyzer::new(Config::default());
        let mut mount_graph = MountGraph::new();
        for (path, is_view_module) in [("/dashboard", true), ("/api/orders", false)] {
            mount_graph.endpoints.push(ResolvedEndpoint {
                view_module: is_view_module,
                method: "GET".to_string(),
                path: path.to_string(),
                full_path: path.to_string(),
                owner: "app".to_string(),
                file_location: format!("app{path}/route.tsx:1"),
                repo_name: Some("web".to_string()),
                evidence: carrick_match::MatchEvidence::RouteDefinition,
                ..Default::default()
            });
        }

        let (findings, _verified, _edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);
        let marked: Vec<(&str, bool)> = findings
            .iter()
            .filter_map(|f| match f {
                Finding::OrphanedEndpoint {
                    path, view_module, ..
                } => Some((path.as_str(), *view_module)),
                _ => None,
            })
            .collect();
        assert_eq!(marked, vec![("/dashboard", true), ("/api/orders", false)]);
    }

    /// carrick#831: nine operations behind one route are nine operations.
    ///
    /// Three consumers, each naming a different case, produce three verified
    /// operations and leave the other six orphaned — the shape our own
    /// `POST /types/check-or-upload` has. Before the discriminator existed the
    /// same graph was ONE endpoint, so one consumer verified all nine.
    #[test]
    fn nine_dispatch_cases_behind_one_route_verify_one_at_a_time() {
        use crate::dispatch::{Dispatch, DispatchLocation};
        use crate::mount_graph::ResolvedEndpoint;

        const ROUTE: &str = "/types/check-or-upload";
        const CASES: [&str; 9] = [
            "check-or-upload",
            "store-metadata",
            "complete-upload",
            "get-cross-repo-data",
            "download-file",
            "upload-logs",
            "search-by-intent",
            "list-external-calls",
            "post-pr-result",
        ];
        let case = |value: &str| Dispatch {
            location: DispatchLocation::Body,
            field: "action".to_string(),
            value: value.to_string(),
        };

        let mut analyzer = Analyzer::new(Config::default());
        let mut call = |value: Option<&str>, line: u32| {
            analyzer.calls.push(ApiEndpointDetails {
                key: OperationKey::http("POST", ROUTE),
                file_path: PathBuf::from(format!("api-client.ts:{line}")),
                repo_name: Some("mcp".to_string()),
                dispatch: value.map(case),
                ..Default::default()
            });
        };
        call(Some("search-by-intent"), 115);
        call(Some("list-external-calls"), 162);
        call(Some("get-cross-repo-data"), 194);

        let mut mount_graph = MountGraph::new();
        for value in CASES {
            mount_graph.endpoints.push(ResolvedEndpoint {
                method: "POST".to_string(),
                path: ROUTE.to_string(),
                full_path: ROUTE.to_string(),
                handler: Some(format!("handle-{value}")),
                owner: "app".to_string(),
                file_location: "index.ts:400".to_string(),
                repo_name: Some("cloud".to_string()),
                evidence: carrick_match::MatchEvidence::RouteDefinition,
                dispatch: Some(case(value)),
                ..Default::default()
            });
        }

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        // Cross-repo EDGES need the repo tagging the merge does, which this
        // unit harness does not run; the verified/orphaned split is the same
        // decision read off the same matcher call.
        let _ = edges;
        assert_eq!(verified.len(), 3, "one verified operation per case named");
        let orphaned: Vec<&Finding> = findings
            .iter()
            .filter(|f| matches!(f, Finding::OrphanedEndpoint { .. }))
            .collect();
        assert_eq!(
            orphaned.len(),
            6,
            "the six cases nothing in this project calls stay orphaned: {findings:?}"
        );
        assert!(
            !findings
                .iter()
                .any(|f| matches!(f, Finding::MissingEndpoint { .. })),
            "every call named a case that exists: {findings:?}"
        );
    }

    /// One call to a route with two dispatch cases, `search-by-intent` and
    /// `list-external-calls`, from another service; `sends` is the value the
    /// call states for the field, if any. The data-call row is the repo tag the
    /// cross-service merge gives a call, which an edge needs.
    fn scan_one_call_to_a_dispatching_route(sends: Option<&str>) -> MatcherOutput {
        use crate::dispatch::{Dispatch, DispatchLocation};
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        const ROUTE: &str = "/types/check-or-upload";
        let case = |value: &str| Dispatch {
            location: DispatchLocation::Body,
            field: "action".to_string(),
            value: value.to_string(),
        };

        let mut analyzer = Analyzer::new(Config::default());
        analyzer.calls.push(ApiEndpointDetails {
            key: OperationKey::http("POST", ROUTE),
            file_path: PathBuf::from("api-client.ts:115"),
            repo_name: Some("mcp".to_string()),
            dispatch: sends.map(case),
            ..Default::default()
        });

        let mut mount_graph = MountGraph::new();
        for (value, line) in [("search-by-intent", 400), ("list-external-calls", 412)] {
            mount_graph.endpoints.push(ResolvedEndpoint {
                method: "POST".to_string(),
                path: ROUTE.to_string(),
                full_path: ROUTE.to_string(),
                handler: Some(format!("handle-{value}")),
                owner: "app".to_string(),
                file_location: format!("index.ts:{line}"),
                repo_name: Some("cloud".to_string()),
                evidence: carrick_match::MatchEvidence::RouteDefinition,
                dispatch: Some(case(value)),
                ..Default::default()
            });
        }
        mount_graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: ROUTE.to_string(),
            canonical_path: ROUTE.to_string(),
            client: "fetch".to_string(),
            file_location: "api-client.ts:115".to_string(),
            call_kind: None,
            repo_name: Some("mcp".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: sends.map(case),
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });

        analyzer.analyze_matches_with_mount_graph(&mount_graph)
    }

    /// carrick#2048: a call that states no value for the field a route
    /// switches on reaches the route all the same, and only its case is
    /// unknown. It keeps ONE edge to the route, not one per case, and is never
    /// a missing endpoint. Any case may be the one it sends, so none is
    /// reported as having no consumer.
    #[test]
    fn a_call_with_no_dispatch_value_keeps_one_edge_to_its_route() {
        let (findings, verified, edges) = scan_one_call_to_a_dispatching_route(None);

        assert_eq!(
            edges
                .iter()
                .map(|edge| (edge.producer_key.as_str(), edge.consumer_repo.as_str()))
                .collect::<Vec<_>>(),
            vec![("http|POST|/types/check-or-upload", "mcp")],
            "one edge to the route: {edges:?}"
        );
        assert!(
            !findings.iter().any(|f| matches!(
                f,
                Finding::MissingEndpoint { .. } | Finding::OrphanedEndpoint { .. }
            )),
            "the route exists and either case may be consumed: {findings:?}"
        );
        assert_eq!(verified.len(), 2, "{verified:?}");
    }

    /// carrick#831: a call that names a value no case of the route answers is
    /// a clean negative: no edge, reported unmatched rather than dropped. A
    /// call naming one case links to that case alone.
    #[test]
    fn a_call_naming_a_value_no_case_answers_stays_unmatched() {
        let (findings, verified, edges) = scan_one_call_to_a_dispatching_route(Some("upload-logs"));
        assert!(edges.is_empty(), "no edge may be drawn: {edges:?}");
        assert!(verified.is_empty(), "and nothing is verified");
        assert!(
            findings
                .iter()
                .any(|f| matches!(f, Finding::MissingEndpoint { .. })),
            "the call is reported unmatched rather than dropped: {findings:?}"
        );

        let (findings, verified, edges) =
            scan_one_call_to_a_dispatching_route(Some("search-by-intent"));
        assert_eq!(edges.len(), 1, "{edges:?}");
        assert_eq!(verified.len(), 1, "{verified:?}");
        assert!(
            findings
                .iter()
                .any(|f| matches!(f, Finding::OrphanedEndpoint { .. })),
            "the case nothing names stays unconsumed: {findings:?}"
        );
    }

    /// A call whose path matches nothing at all (under any verb) is still a
    /// plain missing endpoint, and the unrelated producer stays orphaned.
    #[test]
    fn test_unmatched_path_still_reports_missing_and_orphaned() {
        use crate::mount_graph::ResolvedEndpoint;

        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(ApiEndpointDetails {
            key: OperationKey::http("GET", "/api/missing"),
            file_path: PathBuf::from("client.ts:3"),
            ..Default::default()
        });

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/api/orders".to_string(),
            full_path: "/api/orders".to_string(),
            owner: "app".to_string(),
            file_location: "server.ts:10".to_string(),
            repo_name: Some("api".to_string()),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });

        let (findings, _, _) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            findings,
            vec![
                Finding::missing_endpoint("GET", "/api/missing", None, vec!["client.ts:3".into()]),
                Finding::orphaned_endpoint("POST", "/api/orders", Some("api".to_string())),
            ]
        );
    }

    /// A blob uploaded before paths were relativized at the source carries the
    /// runner checkout on its call sites. The missing-endpoint row must still
    /// cite the repo-relative file — this is the finding site that the
    /// type-mismatch row's guard did not cover, and the one the real CI
    /// comment rendered as `/home/runner/work/...`.
    #[test]
    fn test_missing_endpoint_strips_legacy_ci_workspace_prefix() {
        use crate::mount_graph::ResolvedEndpoint;

        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(ApiEndpointDetails {
            key: OperationKey::http("GET", "/api/missing"),
            file_path: PathBuf::from(
                "/home/runner/work/acme-app/acme-app/src/providers/search.ts:313",
            ),
            ..Default::default()
        });

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/api/orders".to_string(),
            full_path: "/api/orders".to_string(),
            owner: "app".to_string(),
            file_location: "server.ts:10".to_string(),
            repo_name: Some("api".to_string()),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });

        let (findings, _, _) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert!(
            findings.contains(&Finding::missing_endpoint(
                "GET",
                "/api/missing",
                None,
                vec!["src/providers/search.ts:313".into()],
            )),
            "the runner checkout prefix must be stripped from the call site: {:?}",
            findings
        );
    }

    /// A matched wire whose producer is a mock/test handler must expose that
    /// provenance on the edge, the verified entry, and — when unmatched — the
    /// orphan finding (#380).
    #[test]
    fn test_matched_wire_exposes_mock_producer_provenance() {
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};
        use crate::operation::EndpointProvenance;

        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(ApiEndpointDetails {
            key: OperationKey::http("GET", "/api/widgets"),
            file_path: PathBuf::from("client.ts:12"),
            repo_name: Some("consumer-repo".to_string()),
            ..Default::default()
        });

        let mut mount_graph = MountGraph::new();
        // The matched producer: an MSW-style handler under a mock tree.
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "GET".to_string(),
            path: "/api/widgets".to_string(),
            full_path: "/api/widgets".to_string(),
            owner: "http".to_string(),
            file_location: "src/mocks/handlers.ts:5".to_string(),
            repo_name: Some("producer-repo".to_string()),
            provenance: EndpointProvenance::Mock,
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });
        // An unmatched mock producer: must orphan WITH the mock tag.
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/api/widgets".to_string(),
            full_path: "/api/widgets".to_string(),
            owner: "http".to_string(),
            file_location: "src/mocks/handlers.ts:9".to_string(),
            repo_name: Some("producer-repo".to_string()),
            provenance: EndpointProvenance::Mock,
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });
        mount_graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "GET".to_string(),
            target_url: "/api/widgets".to_string(),
            canonical_path: "/api/widgets".to_string(),
            client: "fetch".to_string(),
            file_location: "client.ts:12".to_string(),
            call_kind: None,
            repo_name: Some("consumer-repo".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(edges.len(), 1, "one matched wire expected, got {edges:?}");
        assert_eq!(edges[0].producer_repo, "producer-repo");
        assert_eq!(
            edges[0].producer_provenance,
            EndpointProvenance::Mock,
            "the matched wire must expose the producer's mock provenance"
        );
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "GET".to_string(),
                "/api/widgets".to_string(),
                EndpointProvenance::Mock
            )],
            "the verified entry must carry the mock tag"
        );
        assert_eq!(
            findings,
            vec![
                Finding::orphaned_endpoint("POST", "/api/widgets", Some("producer-repo".into()))
                    .with_producer_provenance(EndpointProvenance::Mock)
            ],
            "the orphaned mock must carry the mock tag"
        );
    }

    fn claim_mark(base: crate::house_claims::BaseRead) -> crate::house_claims::ClaimMark {
        crate::house_claims::ClaimMark {
            definition: crate::claim_queue::Definition {
                file: "src/net/client.ts".to_string(),
                name: "Client.send".to_string(),
                occurrence: 1,
                line: 1,
                sha256: String::new(),
            },
            base,
        }
    }

    fn http_claim_fixture(base: Option<crate::house_claims::BaseRead>) -> MatcherOutput {
        http_claim_fixture_at(base, "/health", "/health")
    }

    fn http_claim_fixture_at(
        base: Option<crate::house_claims::BaseRead>,
        call_path: &str,
        route_path: &str,
    ) -> MatcherOutput {
        use crate::mount_graph::ResolvedEndpoint;
        let mut analyzer = Analyzer::new(Config::default());
        analyzer.calls.push(ApiEndpointDetails {
            key: OperationKey::http("GET", call_path),
            file_path: PathBuf::from("web/client.ts:12"),
            repo_name: Some("web".to_string()),
            resolution_source: Some(crate::agents::file_analyzer_agent::ResolutionSource::Model),
            claim: base.map(claim_mark),
            ..Default::default()
        });
        let mut graph = MountGraph::new();
        graph.endpoints.push(ResolvedEndpoint {
            method: "GET".to_string(),
            path: route_path.to_string(),
            full_path: route_path.to_string(),
            owner: "app".to_string(),
            file_location: "server.ts:3".to_string(),
            repo_name: Some("api".to_string()),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });
        graph.data_calls.push(crate::mount_graph::DataFetchingCall {
            procedure: None,
            method: "GET".to_string(),
            target_url: call_path.to_string(),
            canonical_path: route_path.to_string(),
            client: "fetch".to_string(),
            file_location: "web/client.ts:12".to_string(),
            call_kind: None,
            repo_name: Some("web".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: base.map(claim_mark),
        });
        analyzer.analyze_matches_with_mount_graph(&graph)
    }

    /// A claim row whose base the resolver could not read pairs with no
    /// route, as an external call does (model-built index A9, W3). It adds
    /// no finding: not a missing endpoint (it was never allowed to pair).
    /// An env, literal or relative base, and a row with no claim, pair as
    /// before. HTTP, `Analyzer::analyze_matches_with_mount_graph`.
    #[test]
    fn an_unresolved_claim_row_pairs_with_no_http_route_and_raises_no_finding() {
        use crate::house_claims::BaseRead;
        let (findings, _, edges) = http_claim_fixture(Some(BaseRead::Unresolved));
        assert!(edges.is_empty(), "an unresolved row paired: {edges:?}");
        assert!(
            !findings
                .iter()
                .any(|f| matches!(f, Finding::MissingEndpoint { .. })),
            "an unresolved row raised a missing endpoint: {findings:?}"
        );
        for base in [
            None,
            Some(BaseRead::Env),
            Some(BaseRead::Literal),
            Some(BaseRead::Relative),
            Some(BaseRead::Injected),
        ] {
            let (_, _, edges) = http_claim_fixture(base);
            assert_eq!(edges.len(), 1, "{base:?} must pair: {edges:?}");
        }
    }

    /// A claim row keyed on one whole value and no path (`${presignedUrl}`)
    /// is no path anyone can pair: injected or not, it pairs with no route,
    /// even a parameter-only one, as a walk row keyed so does (an unknown
    /// call path, carrick#537). It raises no missing-endpoint finding.
    #[test]
    fn a_claim_row_keyed_on_one_whole_value_pairs_with_nothing() {
        use crate::house_claims::BaseRead;
        for base in [None, Some(BaseRead::Injected), Some(BaseRead::Env)] {
            let (findings, _, edges) = http_claim_fixture_at(base, "${presignedUrl}", "/:id");
            assert!(edges.is_empty(), "{base:?} paired: {edges:?}");
            assert!(
                !findings
                    .iter()
                    .any(|f| matches!(f, Finding::MissingEndpoint { .. })),
                "{base:?}: {findings:?}"
            );
        }
    }

    /// The same rule at the exact-key loop: a socket emit and a topic
    /// publish whose claim base is unresolved pair with their listener and
    /// subscriber only when the base is stated. RPC and GraphQL rows are
    /// never claim rows (no claim row is applied for them), so this guard
    /// does not reach them.
    #[test]
    fn an_unresolved_claim_row_pairs_with_no_exact_key_producer() {
        use crate::house_claims::BaseRead;
        use crate::operation::{Protocol, SocketDirection};
        let socket = || OperationKey::socket("status:ping", SocketDirection::ServerToClient);
        let topic = || OperationKey::pubsub("status.ping");
        for (protocol, key) in [
            (Protocol::Websocket, socket as fn() -> OperationKey),
            (Protocol::Pubsub, topic),
        ] {
            for (base, pairs) in [
                (None, true),
                (Some(BaseRead::Env), true),
                (Some(BaseRead::Literal), true),
                (Some(BaseRead::Injected), true),
                (Some(BaseRead::Unresolved), false),
            ] {
                let mut analyzer = Analyzer::new(Config::default());
                analyzer
                    .endpoints
                    .push(op_details_in_repo(key(), "api/live.ts:8", "api"));
                let mut call = op_details_in_repo(key(), "web/live.ts:9", "web");
                call.resolution_source =
                    Some(crate::agents::file_analyzer_agent::ResolutionSource::Model);
                call.claim = base.map(claim_mark);
                analyzer.calls.push(call);
                let (findings, _, edges) = analyzer.analyze_exact_key_matches(protocol);
                assert_eq!(
                    edges.len(),
                    usize::from(pairs),
                    "{protocol:?} {base:?}: {edges:?}"
                );
                assert!(
                    !findings
                        .iter()
                        .any(|f| matches!(f, Finding::MissingEndpoint { .. })),
                    "{protocol:?} {base:?}: {findings:?}"
                );
                // Stored and shown: the row keeps its claim.
                assert_eq!(analyzer.calls[0].claim.is_some(), base.is_some());
            }
        }
    }

    /// Exact-key protocols thread producer provenance onto the edge the same
    /// way the HTTP matcher does (#380).
    #[test]
    fn test_exact_key_edge_carries_producer_provenance() {
        use crate::operation::EndpointProvenance;

        let mut analyzer = Analyzer::new(Config::default());

        let mut producer = op_details_in_repo(
            OperationKey::pubsub("orders.created"),
            "svc/src/mocks/bus.ts:4",
            "producer-repo",
        );
        producer.provenance = EndpointProvenance::Mock;
        analyzer.endpoints.push(producer);
        analyzer.calls.push(op_details_in_repo(
            OperationKey::pubsub("orders.created"),
            "worker/src/publish.ts:9",
            "consumer-repo",
        ));

        let (_, verified, edges) =
            analyzer.analyze_exact_key_matches(crate::operation::Protocol::Pubsub);
        assert_eq!(edges.len(), 1, "one pub/sub edge expected, got {edges:?}");
        assert_eq!(edges[0].producer_provenance, EndpointProvenance::Mock);
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "PUBSUB".to_string(),
                "orders.created".to_string(),
                EndpointProvenance::Mock
            )]
        );
    }

    /// #379: when the producer-side entry is call-site evidence (a client
    /// call double-extracted as an endpoint), a match against another repo's
    /// identical call is a shared-external-contract pair: the edge carries
    /// the relationship, the report gets one role-free group finding naming
    /// both repos, and no producer role is fabricated (the entry is neither
    /// verified nor orphaned, and there is no missing-endpoint gap).
    #[test]
    fn test_call_site_evidence_pair_reports_shared_external_contract() {
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let mut analyzer = Analyzer::new(Config::default());

        // repo-alpha: a client call expression the extraction double-emitted;
        // reclassified to call-site evidence at scan time.
        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/v2/widgets".to_string(),
            full_path: "/v2/widgets".to_string(),
            owner: "app".to_string(),
            file_location: "operations/create-widget.ts:14".to_string(),
            repo_name: Some("repo-alpha".to_string()),
            evidence: carrick_match::MatchEvidence::CallSite,
            ..Default::default()
        });
        // repo-beta: the identical call to the same external endpoint.
        mount_graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "https://api.vendor.example/v2/widgets".to_string(),
            canonical_path: "/v2/widgets".to_string(),
            client: "fetch".to_string(),
            file_location: "src/widgets-client.ts:33".to_string(),
            call_kind: None,
            repo_name: Some("repo-beta".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });
        analyzer
            .calls
            .push(http_call("POST", "/v2/widgets", "src/widgets-client.ts:33"));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        // One edge, classified — with NO producer role asserted beyond the
        // side names (see CrossRepoMatch::relationship).
        assert_eq!(edges.len(), 1, "edges: {edges:?}");
        assert_eq!(
            edges[0].relationship,
            carrick_match::MatchRelationship::SharedExternalContract
        );
        assert_eq!(edges[0].producer_repo, "repo-alpha");
        assert_eq!(edges[0].consumer_repo, "repo-beta");

        // One role-free group finding; no gaps, no fabricated producer. The
        // call sites name BOTH encodings — repo-beta's call AND repo-alpha's
        // double-extracted site — so the report shows where every encoding
        // of the contract lives.
        assert_eq!(
            findings,
            vec![Finding::shared_external_contract(
                "POST",
                "/v2/widgets",
                vec!["repo-alpha".to_string(), "repo-beta".to_string()],
                vec![
                    "operations/create-widget.ts:14".to_string(),
                    "src/widgets-client.ts:33".to_string(),
                ],
            )],
            "the pair must surface once, as a shared-external-contract group"
        );
        assert!(
            verified.is_empty(),
            "a call-site-evidence entry is never a verified producer"
        );
    }

    /// #379 control: a real route definition matched by another repo's call
    /// stays a plain producer/consumer edge — verified endpoint (with its
    /// provenance, #380), no shared group, no behaviour change.
    #[test]
    fn test_route_definition_pair_stays_producer_consumer() {
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let mut analyzer = Analyzer::new(Config::default());

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/v2/widgets".to_string(),
            full_path: "/v2/widgets".to_string(),
            handler: Some("createWidget".to_string()),
            owner: "app".to_string(),
            file_location: "src/server.ts:14".to_string(),
            repo_name: Some("repo-alpha".to_string()),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            ..Default::default()
        });
        mount_graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "/v2/widgets".to_string(),
            canonical_path: "/v2/widgets".to_string(),
            client: "fetch".to_string(),
            file_location: "src/widgets-client.ts:33".to_string(),
            call_kind: None,
            repo_name: Some("repo-beta".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });
        analyzer
            .calls
            .push(http_call("POST", "/v2/widgets", "src/widgets-client.ts:33"));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(edges.len(), 1);
        assert_eq!(
            edges[0].relationship,
            carrick_match::MatchRelationship::ProducerConsumer
        );
        assert!(findings.is_empty(), "findings: {findings:?}");
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "POST".to_string(),
                "/v2/widgets".to_string(),
                crate::operation::EndpointProvenance::Route
            )]
        );
    }

    /// #379: a repo re-matching its OWN call-site-evidence entry (the twin
    /// call kept by scan-time suppression) is not signal — no self edge, and
    /// a group confined to one repo is not reported.
    #[test]
    fn test_same_repo_call_site_pair_emits_no_edge_or_group() {
        use crate::mount_graph::{DataFetchingCall, ResolvedEndpoint};

        let mut analyzer = Analyzer::new(Config::default());

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(ResolvedEndpoint {
            method: "POST".to_string(),
            path: "/v2/widgets".to_string(),
            full_path: "/v2/widgets".to_string(),
            owner: "app".to_string(),
            file_location: "operations/create-widget.ts:14".to_string(),
            repo_name: Some("repo-alpha".to_string()),
            evidence: carrick_match::MatchEvidence::CallSite,
            ..Default::default()
        });
        mount_graph.data_calls.push(DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "/v2/widgets".to_string(),
            canonical_path: "/v2/widgets".to_string(),
            client: "request".to_string(),
            file_location: "operations/create-widget.ts:14".to_string(),
            call_kind: None,
            repo_name: Some("repo-alpha".to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        });
        analyzer.calls.push(http_call(
            "POST",
            "/v2/widgets",
            "operations/create-widget.ts:14",
        ));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert!(edges.is_empty(), "no self edge: {edges:?}");
        assert!(
            findings.is_empty(),
            "single-repo group is noise: {findings:?}"
        );
        assert!(verified.is_empty());
    }

    /// Bare HTTP consumer call for the mount-graph matcher tests.
    fn http_call(method: &str, path: &str, file: &str) -> ApiEndpointDetails {
        graphql_details(OperationKey::http(method, path.to_string()), file)
    }

    /// Producer endpoint in the mount graph, repo-tagged `"api"`.
    fn resolved(method: &str, full_path: &str) -> crate::mount_graph::ResolvedEndpoint {
        crate::mount_graph::ResolvedEndpoint {
            declared_at: None,
            procedure: None,
            view_module: false,
            method: method.to_string(),
            path: full_path.to_string(),
            full_path: full_path.to_string(),
            handler: None,
            owner: "app".to_string(),
            file_location: "server.ts:10".to_string(),
            middleware_chain: vec![],
            repo_name: Some("api".to_string()),
            service_name: None,
            provenance: Default::default(),
            evidence: carrick_match::MatchEvidence::RouteDefinition,
            resolution_source: None,
            dispatch: None,
            handler_span: None,
            handler_file: None,
            address: None,
        }
    }

    /// The wrong-verb retry must require an EXACT declared path, never a
    /// param wildcard: `POST /users/:id` wildcard-matches `/users/list`, but
    /// a missing `GET /users/list` is a connectivity gap, not a "call uses
    /// GET but the producer expects POST" risk (which always headlines and
    /// would fail the cloud check run even for a no-baseline repo).
    #[test]
    fn test_wildcard_only_collision_stays_missing_endpoint() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer
            .calls
            .push(http_call("GET", "/users/list", "client.ts:4"));

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(resolved("POST", "/users/:id"));

        let (findings, verified, _) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            findings,
            vec![
                Finding::missing_endpoint("GET", "/users/list", None, vec!["client.ts:4".into()]),
                Finding::orphaned_endpoint("POST", "/users/:id", Some("api".to_string())),
            ],
            "a wildcard-only path collision must not become a method mismatch"
        );
        assert!(verified.is_empty());
    }

    /// Param NAMES are not identity: a consumer path normalized to a
    /// different param name (`/orders/:oid` vs the declared `/orders/:id`)
    /// still counts as the same declared route, and the finding reports the
    /// producer's declared spelling.
    #[test]
    fn test_method_mismatch_matches_params_by_position_not_name() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer
            .calls
            .push(http_call("GET", "/orders/:oid", "client.ts:7"));

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(resolved("POST", "/orders/:id"));

        let (findings, _, _) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            findings,
            vec![
                Finding::method_mismatch(
                    "GET",
                    "/orders/:id",
                    None,
                    vec!["client.ts:7".into()],
                    "POST",
                )
                .with_pair(Some("POST /orders/:id~GET".to_string()))
                .with_edge_source(Some(crate::findings::EdgeSource::Candidate))
                .with_verdict_state(Some(crate::findings::VerdictState::NotChecked))
            ]
        );
    }

    /// When several verbs exist at the mismatched path, name the UNVERIFIED
    /// producer (the wrong verb most plausibly aims at it) and suppress only
    /// that one from the orphan list — every sibling keeps its own
    /// verified/orphaned classification.
    #[test]
    fn test_method_mismatch_prefers_unverified_producer_and_keeps_siblings() {
        let mut analyzer = Analyzer::new(Config::default());

        // GET /a is genuinely consumed; PUT /a is the wrong verb; GET /b is
        // an unrelated real orphan that must survive.
        analyzer.calls.push(http_call("GET", "/a", "client.ts:1"));
        analyzer.calls.push(http_call("PUT", "/a", "client.ts:2"));

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(resolved("GET", "/a"));
        mount_graph.endpoints.push(resolved("POST", "/a"));
        mount_graph.endpoints.push(resolved("GET", "/b"));

        let (findings, verified, _) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            findings,
            vec![
                // Expected method is the unverified POST, not the verified GET.
                Finding::method_mismatch("PUT", "/a", None, vec!["client.ts:2".into()], "POST")
                    .with_pair(Some("POST /a~PUT".to_string()))
                    .with_edge_source(Some(crate::findings::EdgeSource::Candidate))
                    .with_verdict_state(Some(crate::findings::VerdictState::NotChecked)),
                // GET /b keeps its orphan classification; POST /a is
                // suppressed (it is the producer the risk names).
                Finding::orphaned_endpoint("GET", "/b", Some("api".to_string())),
            ]
        );
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "GET".to_string(),
                "/a".to_string(),
                crate::operation::EndpointProvenance::Route
            )]
        );
    }

    /// When every exact-path producer is verified, fall back to the first in
    /// sorted order; a verified producer never sat in the orphan list, so
    /// nothing is hidden.
    #[test]
    fn test_method_mismatch_falls_back_to_sorted_verified_producer() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(http_call("GET", "/a", "client.ts:1"));
        analyzer.calls.push(http_call("PUT", "/a", "client.ts:2"));

        let mut mount_graph = MountGraph::new();
        mount_graph.endpoints.push(resolved("GET", "/a"));

        let (findings, verified, _) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            findings,
            vec![
                Finding::method_mismatch("PUT", "/a", None, vec!["client.ts:2".into()], "GET",)
                    .with_pair(Some("GET /a~PUT".to_string()))
                    .with_edge_source(Some(crate::findings::EdgeSource::Candidate))
                    .with_verdict_state(Some(crate::findings::VerdictState::NotChecked))
            ]
        );
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "GET".to_string(),
                "/a".to_string(),
                crate::operation::EndpointProvenance::Route
            )]
        );
    }

    // -----------------------------------------------------------------------
    // overlay_compat_verdicts — the verdict-attachment step, re-pointed at
    // the structured v2 pair outcomes (WP3). These tests are deterministic:
    // they craft `PairCheckOutcome`s and assert how they land on the edges.
    // No sidecar, no tsc, no LLM — just the Rust join logic. The join
    // semantics they pin (#226/#260, param normalization, per-consumer
    // keying, unverifiable-stays-None) are unchanged from the ts_check era;
    // what changed is the input shape (structured outcomes, no label
    // parsing) and that `Some(true)` now requires an EXPLICIT compatible
    // verdict instead of falling out of an optimistic default.
    // -----------------------------------------------------------------------

    use crate::services::type_sidecar::VerdictBucket;

    /// Minimal analyzer carrying the given structured pair outcomes.
    fn analyzer_with_outcomes(outcomes: Vec<PairCheckOutcome>) -> Analyzer {
        let mut analyzer = Analyzer::new(Config::default());
        analyzer.set_pair_outcomes(outcomes);
        analyzer
    }

    /// Build one structured pair outcome. `consumer_location` is
    /// `"<file>:<line>[:<col>]"`, reduced through `parse_file_location`
    /// exactly like the manifest side does.
    fn outcome(
        pseudo_method: &str,
        identity: &str,
        consumer_location: &str,
        bucket: VerdictBucket,
        diagnostic: Option<&str>,
    ) -> PairCheckOutcome {
        let (consumer_file, consumer_line) = parse_file_location(consumer_location);
        PairCheckOutcome {
            pair_key: format!("p/{identity}~c/{consumer_location}#{pseudo_method}"),
            pseudo_method: pseudo_method.to_string(),
            identity: identity.to_string(),
            consumer_file,
            consumer_line,
            type_kind: crate::cloud_storage::ManifestTypeKind::Response,
            bucket,
            gate: None,
            diagnostic: diagnostic.map(str::to_string),
            producer_alias: "Producer_Alias".to_string(),
            consumer_alias: "Consumer_Alias".to_string(),
            producer_service: "producer-svc".to_string(),
            consumer_service: "consumer-svc".to_string(),
            resolved: false,
            unresolved_reason: None,
            notes: Vec::new(),
            consumer_reads: Vec::new(),
            spec_hash: String::new(),
            judged: true,
            producer_surface_hash: None,
            consumer_surface_hash: None,
            left_to_consumer: false,
            decided_by_pr_diff: false,
            judgement: None,
        }
    }

    /// carrick-cloud#1369: the pairing a type mismatch is compared with
    /// main's on. A PR that edits the consumer file above the call moves the
    /// line and, through the site hash, both aliases and the check's own
    /// `pair_key`; none of them may change the pairing. The file, the
    /// operation, either service and the direction do.
    #[test]
    fn a_type_pairing_ignores_the_line_and_the_aliases() {
        let base = outcome(
            "GET",
            "/orders/:id",
            "/home/runner/work/web/web/src/client.ts:12",
            VerdictBucket::Incompatible,
            None,
        );
        let key = type_pair_key(&base);
        assert_eq!(
            key,
            "producer-svc|GET|/orders/:param~consumer-svc|src/client.ts|response"
        );
        // Main's stored verdict names the producer as the edge's key does,
        // with the route's own parameter name, and pairs the same
        // (carrick-cloud#1408).
        assert_eq!(
            stored_type_pair_key(
                "producer-svc",
                "http|GET|/orders/:orderId",
                "consumer-svc",
                "src/client.ts",
                crate::cloud_storage::ManifestTypeKind::Response,
            )
            .as_deref(),
            Some(key.as_str())
        );

        let mut moved = outcome(
            "GET",
            "/orders/:id",
            "/home/runner/work/web/web/src/client.ts:31",
            VerdictBucket::Incompatible,
            None,
        );
        moved.consumer_alias = "Endpoint_x_Response_Call0123".to_string();
        moved.producer_alias = "Endpoint_y_Response_At4567".to_string();
        assert_ne!(moved.pair_key, base.pair_key);
        assert_eq!(type_pair_key(&moved), key);

        let other_file = outcome(
            "GET",
            "/orders/:id",
            "/home/runner/work/web/web/src/cart.ts:12",
            VerdictBucket::Incompatible,
            None,
        );
        assert_ne!(type_pair_key(&other_file), key);

        let mut request = base.clone();
        request.type_kind = crate::cloud_storage::ManifestTypeKind::Request;
        assert_ne!(type_pair_key(&request), key);

        let mut other_producer = base.clone();
        other_producer.producer_service = "billing-svc".to_string();
        assert_ne!(type_pair_key(&other_producer), key);

        let mut other_consumer = base.clone();
        other_consumer.consumer_service = "admin-svc".to_string();
        assert_ne!(type_pair_key(&other_consumer), key);

        // And the finding the analyzer emits carries it.
        let findings = analyzer_with_outcomes(vec![base]).get_type_mismatch_findings();
        assert_eq!(findings[0].pair(), Some(key.as_str()));
    }

    /// A `payments-svc` consumer edge against `producer_key`, with a default
    /// consumer call site. The overlay keys per-consumer, so outcome
    /// fixtures must carry a consumer location matching this one.
    const PAYMENTS_CONSUMER_LOC: &str = "payments-svc/src/client.ts:12:1";

    fn edge(producer_key: &str) -> CrossRepoMatch {
        edge_at(producer_key, "payments-svc", PAYMENTS_CONSUMER_LOC)
    }

    /// Build an edge with an explicit consumer repo + source location, so a test
    /// can model two consumers of one producer with distinct call sites.
    fn edge_at(producer_key: &str, consumer_repo: &str, consumer_location: &str) -> CrossRepoMatch {
        CrossRepoMatch {
            producer_repo: "orders-monorepo".to_string(),
            producer_key: producer_key.to_string(),
            consumer_repo: consumer_repo.to_string(),
            consumer_key: producer_key.to_string(),
            consumer_location: Some(consumer_location.to_string()),
            match_score: 1.0,
            type_compatible: None,
            type_verdict: None,
            mismatch_reason: None,
            producer_provenance: Default::default(),
            relationship: carrick_match::MatchRelationship::ProducerConsumer,
        }
    }

    /// With outcomes stored, every covered edge gets a verdict: the pair in
    /// the incompatible bucket → `Some(false)` + reason; an explicitly
    /// compatible pair → `Some(true)`.
    #[test]
    fn overlay_compat_verdicts_attaches_from_outcomes() {
        let analyzer = analyzer_with_outcomes(vec![
            outcome(
                "GET",
                "/orders/:id",
                "payments-svc/src/client.ts:12",
                VerdictBucket::Incompatible,
                Some("id: number is not assignable to string"),
            ),
            outcome(
                "POST",
                "/payments",
                "payments-svc/src/client.ts:12",
                VerdictBucket::Compatible,
                None,
            ),
        ]);

        let mut matches = vec![edge("http|GET|/orders/:id"), edge("http|POST|/payments")];
        analyzer.overlay_compat_verdicts(&mut matches);

        assert_eq!(
            matches[0].type_compatible,
            Some(false),
            "the incompatible pair's edge is incompatible"
        );
        assert_eq!(
            matches[0].mismatch_reason.as_deref(),
            Some("id: number is not assignable to string"),
        );
        assert_eq!(
            matches[1].type_compatible,
            Some(true),
            "an explicitly compatible pair's edge is compatible"
        );
        assert!(matches[1].mismatch_reason.is_none());
    }

    /// #455/#456: `apply_pair_outcomes` sets the three-way `type_verdict`
    /// WITHOUT the `Option<bool>` collapse. The load-bearing case is
    /// `Unverifiable`: the edge keeps `type_compatible == None` (it is NOT
    /// compatible) yet carries `Some(Unverifiable)`, so a matched-but-
    /// unverifiable pair is separable from a never-evaluated one (`None`).
    #[test]
    fn apply_pair_outcomes_sets_three_way_type_verdict() {
        use crate::operation::TypeVerdict;
        let outcomes = vec![
            outcome(
                "GET",
                "/orders/:id",
                PAYMENTS_CONSUMER_LOC,
                VerdictBucket::Compatible,
                None,
            ),
            outcome(
                "POST",
                "/refunds",
                PAYMENTS_CONSUMER_LOC,
                VerdictBucket::Unverifiable,
                None,
            ),
            outcome(
                "PUT",
                "/widgets",
                PAYMENTS_CONSUMER_LOC,
                VerdictBucket::Incompatible,
                Some("boom"),
            ),
        ];
        let mut matches = vec![
            edge("http|GET|/orders/:id"),
            edge("http|POST|/refunds"),
            edge("http|PUT|/widgets"),
            edge("http|DELETE|/never-checked"),
        ];
        apply_pair_outcomes(&outcomes, &mut matches);

        assert_eq!(matches[0].type_verdict, Some(TypeVerdict::Compatible));
        assert_eq!(matches[1].type_verdict, Some(TypeVerdict::Unverifiable));
        assert_eq!(
            matches[1].type_compatible, None,
            "an unverifiable pair is NOT compatible, but its verdict is present"
        );
        assert_eq!(matches[2].type_verdict, Some(TypeVerdict::Incompatible));
        assert_eq!(
            matches[3].type_verdict, None,
            "an edge no outcome reached stays verdict-absent"
        );
    }

    /// The reconstruction used by the verified-endpoint verdict join must equal
    /// [`OperationKey::display_labels`] byte-for-byte for every protocol —
    /// otherwise the join silently misses and every row falls to "not
    /// compared" (the exact bug #456 targets). Guards trap #1 (join drift),
    /// including the param-name-carrying HTTP route.
    #[test]
    fn producer_display_from_canonical_matches_display_labels() {
        use crate::operation::{GraphqlOperationKind, OperationKey, SocketDirection};
        let keys = vec![
            OperationKey::http("get", "/orders/:id"),
            OperationKey::http("POST", "/payments"),
            OperationKey::graphql(GraphqlOperationKind::Query, "getUser"),
            OperationKey::graphql(GraphqlOperationKind::Mutation, "createOrder"),
            OperationKey::socket("chat:message", SocketDirection::ClientToServer),
            OperationKey::socket("chat:message", SocketDirection::ServerToClient),
            OperationKey::pubsub("orders.created"),
        ];
        for key in keys {
            let canonical = key.canonical();
            assert_eq!(
                producer_display_from_canonical(&canonical),
                Some(key.display_labels()),
                "canonical {canonical} must reconstruct display_labels exactly"
            );
        }
    }

    /// The verdict join + per-endpoint aggregation (#455/#456): edges carry
    /// per-consumer verdicts; a verified row aggregates all its consumers'
    /// verdicts honesty-first. Covers a param HTTP route with two consumers
    /// (compatible + unverifiable → the row degrades to unverifiable), a
    /// non-HTTP (GraphQL) producer joined by reconstructed display, and a
    /// verified row with no evaluated edge (stays `None`).
    #[test]
    fn attach_verified_type_verdicts_joins_and_aggregates() {
        use crate::operation::{EndpointProvenance, TypeVerdict};

        let mut compat = edge_at("http|GET|/orders/:id", "a", "a/x.ts:1");
        compat.type_verdict = Some(TypeVerdict::Compatible);
        let mut unver = edge_at("http|GET|/orders/:id", "b", "b/y.ts:2");
        unver.type_verdict = Some(TypeVerdict::Unverifiable);
        let mut gql = edge_at("graphql|query|getUser", "c", "c/z.ts:3");
        gql.type_verdict = Some(TypeVerdict::Compatible);
        // An edge whose producer was never type-checked contributes nothing.
        let unevaluated = edge_at("http|POST|/unmatched", "d", "d/w.ts:4");
        let edges = vec![compat, unver, gql, unevaluated];

        let mut verified = vec![
            VerifiedEndpointEntry::new(
                "GET".into(),
                "/orders/:id".into(),
                EndpointProvenance::Route,
            ),
            VerifiedEndpointEntry::new("QUERY".into(), "getUser".into(), EndpointProvenance::Route),
            VerifiedEndpointEntry::new(
                "POST".into(),
                "/unmatched".into(),
                EndpointProvenance::Route,
            ),
        ];
        attach_verified_type_verdicts(&mut verified, &edges, &PairDirections::default());

        assert_eq!(
            verified[0].type_verdict,
            Some(TypeVerdict::Unverifiable),
            "compatible + unverifiable consumers aggregate to unverifiable"
        );
        assert_eq!(
            verified[1].type_verdict,
            Some(TypeVerdict::Compatible),
            "a GraphQL producer joins by reconstructed display and is compatible"
        );
        assert_eq!(
            verified[2].type_verdict, None,
            "a verified row with no evaluated edge stays verdict-absent"
        );
    }

    /// #379: a shared-external-contract edge is verdict-exempt. Both sides
    /// are call sites, so any comparison on the same key would be
    /// request-vs-request — the guard keeps the verdict `None` even when a
    /// compatible outcome exists for the same join key.
    #[test]
    fn apply_pair_outcomes_leaves_shared_external_contract_edges_unevaluated() {
        let outcomes = vec![outcome(
            "POST",
            "/v2/widgets",
            PAYMENTS_CONSUMER_LOC,
            VerdictBucket::Compatible,
            None,
        )];

        let mut shared = edge("http|POST|/v2/widgets");
        shared.relationship = carrick_match::MatchRelationship::SharedExternalContract;
        // A stale reason (e.g. from an earlier overlay pass) must be cleared
        // along with the verdict: `mismatch_reason` is only ever present
        // alongside `type_compatible == Some(false)`.
        shared.mismatch_reason = Some("stale request-vs-request reason".to_string());
        let mut matches = vec![shared, edge("http|POST|/v2/widgets")];
        apply_pair_outcomes(&outcomes, &mut matches);

        assert_eq!(
            matches[0].type_compatible, None,
            "shared-external-contract edges are verdict-exempt"
        );
        assert_eq!(
            matches[0].type_verdict, None,
            "a verdict-exempt edge carries no three-way verdict either"
        );
        assert_eq!(
            matches[0].mismatch_reason, None,
            "a verdict-exempt edge carries no mismatch reason"
        );
        assert_eq!(
            matches[1].type_compatible,
            Some(true),
            "the producer/consumer edge on the same key still gets its verdict"
        );
        assert_eq!(
            matches[1].type_verdict,
            Some(crate::operation::TypeVerdict::Compatible),
            "the producer/consumer edge on the same key gets its three-way verdict"
        );
    }

    /// PR-comment polish (#337): the risk row's call site must not leak the CI
    /// runner workspace prefix, and the assignability detail must not end with
    /// an unbalanced quote (`clean_error_message` on the raw compiler text).
    #[test]
    fn type_mismatch_finding_strips_runner_prefix_and_trailing_quote() {
        let analyzer = analyzer_with_outcomes(vec![outcome(
            "GET",
            "/api/notifications/status",
            "/home/runner/work/user-service/user-service/server.ts:66",
            VerdictBucket::Incompatible,
            Some("Type 'NotificationStatus' is not assignable to type 'StatusView'"),
        )]);

        let findings = analyzer.get_type_mismatch_findings();
        assert_eq!(findings.len(), 1);
        let Finding::TypeMismatch {
            call_sites, detail, ..
        } = &findings[0]
        else {
            panic!("expected a TypeMismatch finding, got {:?}", findings[0]);
        };
        assert_eq!(call_sites, &vec!["server.ts:66".to_string()]);
        assert_eq!(detail, "NotificationStatus not assignable to StatusView");
    }

    /// carrick#3090: a type mismatch on a GraphQL, socket or pub/sub pair names
    /// its operation by the display labels every other finding carries, not
    /// the join form the outcome keeps; an HTTP one is unchanged.
    #[test]
    fn a_type_mismatch_is_labelled_with_the_operations_display_labels() {
        let cases = [
            ("GRAPHQL", "query|order", "QUERY", "order"),
            ("GRAPHQL", "mutation|cancelOrder", "MUTATION", "cancelOrder"),
            (
                "SOCKET",
                "CLIENT->SERVER|order:update",
                "CLIENT->SERVER",
                "order:update",
            ),
            ("PUBSUB", "orders.shipped", "PUBSUB", "orders.shipped"),
            ("GET", "/orders/:id", "GET", "/orders/:id"),
        ];
        for (pseudo, identity, want_method, want_path) in cases {
            let analyzer = analyzer_with_outcomes(vec![outcome(
                pseudo,
                identity,
                "client/src/call.ts:9",
                VerdictBucket::Incompatible,
                Some("not assignable"),
            )]);
            let findings = analyzer.get_type_mismatch_findings();
            let Finding::TypeMismatch { method, path, .. } = &findings[0] else {
                panic!("expected a TypeMismatch finding, got {:?}", findings[0]);
            };
            assert_eq!((method.as_str(), path.as_str()), (want_method, want_path));
        }
    }

    /// carrick#1517: a pair the retype check decided has a consumer that states
    /// no type. Its finding carries the lines the consumer reads on, once each
    /// and without the runner prefix, and no consumer type, so nothing shows
    /// the generated alias as the consumer's. The detail is left as the check
    /// wrote it: the cloud reads each place back out of it.
    #[test]
    fn a_retyped_mismatch_names_the_consumer_reads_not_its_alias() {
        let detail = "the consumer uses what the producer's response does not provide: \
             src/client.ts:14: Property 'total' does not exist on type '{ id: string; }'.";
        let mut retyped = outcome(
            "GET",
            "/api/orders/:id",
            "/home/runner/work/web/web/src/client.ts:12",
            VerdictBucket::Incompatible,
            Some(detail),
        );
        retyped.gate = Some("retype:consumer".to_string());
        retyped.resolved = true;
        retyped.consumer_reads = vec![20, 14, 20];
        // A mismatch check_v2 found between two types keeps its consumer type.
        let compared = outcome(
            "GET",
            "/api/orders",
            "/home/runner/work/web/web/src/client.ts:30",
            VerdictBucket::Incompatible,
            Some("Type 'A' is not assignable to type 'B'"),
        );

        let mut unread = retyped.clone();
        unread.consumer_reads.clear();
        let detail_without_reads =
            match &analyzer_with_outcomes(vec![unread]).get_type_mismatch_findings()[0] {
                Finding::TypeMismatch { detail, .. } => detail.clone(),
                other => panic!("expected a TypeMismatch finding, got {other:?}"),
            };

        let findings = analyzer_with_outcomes(vec![retyped, compared]).get_type_mismatch_findings();
        let Finding::TypeMismatch {
            consumer_type,
            consumer_reads,
            detail: said,
            ..
        } = &findings[0]
        else {
            panic!("expected a TypeMismatch finding, got {:?}", findings[0]);
        };
        assert_eq!(
            consumer_reads,
            &vec![
                "src/client.ts:14".to_string(),
                "src/client.ts:20".to_string()
            ]
        );
        assert_eq!(consumer_type, "");
        assert_eq!(said, &detail_without_reads);
        assert!(said.contains("src/client.ts:14: Property 'total' does not exist"));

        let Finding::TypeMismatch {
            consumer_type,
            consumer_reads,
            ..
        } = &findings[1]
        else {
            panic!("expected a TypeMismatch finding, got {:?}", findings[1]);
        };
        assert!(consumer_reads.is_empty());
        assert_eq!(consumer_type, "Consumer_Alias");
    }

    /// The finding's verdict state comes from the outcome's `resolved` flag,
    /// never from its bucket (carrick#734). An `Incompatible` bucket whose
    /// deep walk found an `any` is a mismatch nobody established.
    #[test]
    fn verdict_state_follows_the_resolved_flag_not_the_bucket() {
        for (resolved, expected) in [
            (true, crate::findings::VerdictState::Resolved),
            (false, crate::findings::VerdictState::Unresolved),
        ] {
            let mut row = outcome(
                "GET",
                "/api/orders/:id",
                "src/client.ts:12",
                VerdictBucket::Incompatible,
                Some("Type 'A' is not assignable to type 'B'"),
            );
            row.resolved = resolved;
            row.unresolved_reason =
                (!resolved).then(|| "the producer type carries `any` at `data.items`".to_string());
            let analyzer = analyzer_with_outcomes(vec![row]);

            let findings = analyzer.get_type_mismatch_findings();
            assert_eq!(findings.len(), 1);
            let Finding::TypeMismatch { verdict_state, .. } = &findings[0] else {
                panic!("expected a TypeMismatch finding, got {:?}", findings[0]);
            };
            assert_eq!(*verdict_state, Some(expected), "resolved = {resolved}");
        }
    }

    /// The direction index joins an edge by the same key the verdict overlay
    /// used, keeps the two halves of one pairing APART (carrick#822), and gives
    /// an edge nobody checked nothing rather than `unresolved`.
    #[test]
    fn pair_directions_join_by_the_verdict_key_and_keep_the_halves_apart() {
        use crate::cloud_storage::ManifestTypeKind;

        // The request half proved a mismatch over two known types.
        let mut request_row = outcome(
            "GET",
            "/api/orders/:id",
            PAYMENTS_CONSUMER_LOC,
            VerdictBucket::Incompatible,
            Some("Property 'passwordHash' is missing"),
        );
        request_row.type_kind = ManifestTypeKind::Request;
        request_row.resolved = true;
        // The same pair, other type_kind, deep-walked to an `any`. Before the
        // split this took the whole row down with it.
        let mut response_row = outcome(
            "GET",
            "/api/orders/:id",
            PAYMENTS_CONSUMER_LOC,
            VerdictBucket::Compatible,
            None,
        );
        response_row.type_kind = ManifestTypeKind::Response;
        response_row.resolved = false;
        response_row.unresolved_reason =
            Some("the consumer type carries `any` at `body.meta`".to_string());

        let dirs = PairDirections::from_outcomes(&[request_row.clone(), response_row.clone()]);
        // Param spelling differs from the outcome's identity on purpose: the
        // shared key normalizes both sides, and a second spelling of it would
        // miss on exactly these routes.
        let matched = edge("http|GET|/api/orders/:orderId");
        let found = dirs.for_edge(&matched);

        let request = found.request.clone().expect("the request half is stated");
        assert_eq!(request.verdict, TypeVerdict::Incompatible);
        assert_eq!(
            request.reason.as_deref(),
            Some("Property 'passwordHash' is missing")
        );
        assert!(
            request.resolved,
            "the response half's `any` does not reach this one"
        );

        let response = found.response.clone().expect("the response half is stated");
        assert_eq!(response.verdict, TypeVerdict::Compatible);
        assert!(!response.resolved);
        assert_eq!(
            response.unresolved_reason.as_deref(),
            Some("the consumer type carries `any` at `body.meta`")
        );

        // Order must not decide it.
        let flipped = PairDirections::from_outcomes(&[response_row, request_row]);
        assert_eq!(flipped.for_edge(&matched), found);

        // A producer nobody filed an outcome for: absent, not unresolved.
        assert!(dirs.for_edge(&edge("http|GET|/api/other")).is_empty());

        // A shared-external-contract edge carries no producer contract at all.
        let mut peer = matched.clone();
        peer.relationship = carrick_match::MatchRelationship::SharedExternalContract;
        assert!(dirs.for_edge(&peer).is_empty());
    }

    /// Two manifest pairs landing on ONE direction of one edge collapse exactly
    /// as the per-edge overlay collapses them — worst-wins verdict, first
    /// diagnostic, conjunction on `resolved` — but only within that direction.
    #[test]
    fn several_outcomes_on_one_direction_collapse_worst_wins() {
        use crate::cloud_storage::ManifestTypeKind;

        let mut clean = outcome(
            "GET",
            "/api/orders/:id",
            PAYMENTS_CONSUMER_LOC,
            VerdictBucket::Compatible,
            None,
        );
        clean.type_kind = ManifestTypeKind::Request;
        clean.resolved = true;
        let mut broken = clean.clone();
        broken.bucket = VerdictBucket::Incompatible;
        broken.diagnostic = Some("Type 'A' is not assignable to type 'B'".to_string());
        broken.resolved = false;
        broken.unresolved_reason = Some("the producer type carries `any` at `data`".to_string());

        let dirs = PairDirections::from_outcomes(&[clean, broken]);
        let request = dirs
            .for_edge(&edge("http|GET|/api/orders/:id"))
            .request
            .expect("the request half is stated");
        assert_eq!(request.verdict, TypeVerdict::Incompatible);
        assert_eq!(
            request.reason.as_deref(),
            Some("Type 'A' is not assignable to type 'B'")
        );
        assert!(!request.resolved);
    }

    /// carrick#1516: a producer type wider than what its handler returns is a
    /// compatible direction carrying the class as a flag, never a mismatch and
    /// never a verdict value of its own: no reason, its note kept, the edge
    /// compatible, and the verified endpoint flagged.
    #[test]
    fn a_producer_wider_outcome_is_compatible_and_carries_the_class() {
        let mut wider = outcome(
            "GET",
            "/api/orders/:id",
            PAYMENTS_CONSUMER_LOC,
            VerdictBucket::ProducerWider,
            None,
        );
        wider.resolved = true;
        wider.notes = vec!["the producer's declared response is wider".to_string()];
        let response = |outcomes: &[PairCheckOutcome]| {
            PairDirections::from_outcomes(outcomes)
                .for_edge(&edge("http|GET|/api/orders/:id"))
                .response
                .expect("the response half is stated")
        };

        let alone = response(std::slice::from_ref(&wider));
        assert_eq!(alone.verdict, TypeVerdict::Compatible);
        assert!(alone.producer_wider);
        assert_eq!(alone.reason, None);
        assert!(alone.resolved);
        assert_eq!(alone.notes, wider.notes);

        // A sibling pair that agrees outright does not erase the drift.
        let mut agrees = wider.clone();
        agrees.bucket = VerdictBucket::Compatible;
        agrees.notes = Vec::new();
        assert!(response(&[agrees.clone(), wider.clone()]).producer_wider);
        assert!(!response(std::slice::from_ref(&agrees)).producer_wider);

        // A sibling pair that compared nothing decides the direction, and the
        // class goes with the agreement it described.
        let mut unverified = wider.clone();
        unverified.bucket = VerdictBucket::Unverifiable;
        unverified.resolved = false;
        let mixed = response(&[wider.clone(), unverified]);
        assert_eq!(mixed.verdict, TypeVerdict::Unverifiable);
        assert!(!mixed.producer_wider);

        let mut matches = vec![edge("http|GET|/api/orders/:id")];
        apply_pair_outcomes(std::slice::from_ref(&wider), &mut matches);
        assert_eq!(matches[0].type_verdict, Some(TypeVerdict::Compatible));
        assert_eq!(matches[0].type_compatible, Some(true));
        assert_eq!(matches[0].mismatch_reason, None);

        let mut verified = vec![VerifiedEndpointEntry::new(
            "GET".to_string(),
            "/api/orders/:id".to_string(),
            crate::operation::EndpointProvenance::Route,
        )];
        let dirs = PairDirections::from_outcomes(std::slice::from_ref(&wider));
        attach_verified_type_verdicts(&mut verified, &matches, &dirs);
        assert_eq!(verified[0].type_verdict, Some(TypeVerdict::Compatible));
        assert!(verified[0].producer_wider);
        attach_verified_type_verdicts(&mut verified, &matches, &PairDirections::default());
        assert!(!verified[0].producer_wider);

        // Another consumer of the same endpoint that compared nothing makes
        // the endpoint unverifiable, and the class goes with the agreement.
        let mut elsewhere = edge_at("http|GET|/api/orders/:id", "b", "b/y.ts:2");
        elsewhere.type_verdict = Some(TypeVerdict::Unverifiable);
        matches.push(elsewhere);
        attach_verified_type_verdicts(&mut verified, &matches, &dirs);
        assert_eq!(verified[0].type_verdict, Some(TypeVerdict::Unverifiable));
        assert!(!verified[0].producer_wider);
    }

    /// A consumer location outside the GitHub Actions workspace passes through
    /// untouched; the prefix strip must not eat local or repo-relative paths.
    #[test]
    fn strip_ci_workspace_prefix_leaves_non_runner_paths_alone() {
        assert_eq!(
            strip_ci_workspace_prefix("payments-svc/src/client.ts:12"),
            "payments-svc/src/client.ts:12"
        );
        assert_eq!(
            strip_ci_workspace_prefix("/home/runner/work/repo/repo/src/api.ts:7"),
            "src/api.ts:7"
        );
        // Degenerate: nothing after the checkout dir → keep the original.
        assert_eq!(
            strip_ci_workspace_prefix("/home/runner/work/repo/repo"),
            "/home/runner/work/repo/repo"
        );
    }

    /// No outcomes stored → compat was not evaluated → every edge keeps
    /// `None` (the load-bearing absent verdict, NOT a fake `Some(true)`).
    #[test]
    fn overlay_compat_verdicts_leaves_none_when_outcomes_absent() {
        let analyzer = Analyzer::new(Config::default());

        let mut matches = vec![edge("http|GET|/orders/:id")];
        analyzer.overlay_compat_verdicts(&mut matches);

        assert_eq!(
            matches[0].type_compatible, None,
            "no outcomes → compat not evaluated → verdict stays None (never fake true)"
        );
    }

    /// An edge whose pair was matched but could NOT be verified (a side
    /// decayed, or the probe gates fired) stays `None` (unverifiable) rather
    /// than compatible — asserting a compatibility the checker never
    /// established would mask a real shape mismatch (#235). The baked-any
    /// gate bucket lands identically.
    #[test]
    fn overlay_compat_verdicts_leaves_unverifiable_edge_none() {
        let analyzer = analyzer_with_outcomes(vec![
            outcome(
                "GET",
                "/orders/:id",
                "payments-svc/src/client.ts:12",
                VerdictBucket::Unverifiable,
                Some("consumer type resolves to unknown"),
            ),
            outcome(
                "POST",
                "/payments",
                "payments-svc/src/client.ts:12",
                VerdictBucket::Compatible,
                None,
            ),
        ]);

        let mut matches = vec![edge("http|GET|/orders/:id"), edge("http|POST|/payments")];
        analyzer.overlay_compat_verdicts(&mut matches);

        assert_eq!(
            matches[0].type_compatible, None,
            "an unverifiable edge stays None, never a fake Some(true)"
        );
        assert!(matches[0].mismatch_reason.is_none());
        assert_eq!(
            matches[1].type_compatible,
            Some(true),
            "a genuinely-checked compatible edge is compatible"
        );
    }

    /// The gate-caught baked-any bucket (a side decayed to `any` and the
    /// probe gate fired) maps to `None` exactly like unverifiable: the pair
    /// was NOT verified, and `any` must never read as compatible.
    #[test]
    fn overlay_compat_verdicts_gate_caught_baked_any_edge_none() {
        let analyzer = analyzer_with_outcomes(vec![outcome(
            "GET",
            "/orders/:id",
            "payments-svc/src/client.ts:12",
            VerdictBucket::GateCaughtBakedAny,
            Some("producer side resolved to any (baked at capture time)"),
        )]);

        let mut matches = vec![edge("http|GET|/orders/:id")];
        analyzer.overlay_compat_verdicts(&mut matches);

        assert_eq!(
            matches[0].type_compatible, None,
            "a gate-caught baked-any edge stays None — any is never compatible"
        );
        assert!(matches[0].mismatch_reason.is_none());
    }

    /// The `graphql|subscription|orderUpdated` false-positive class at the
    /// verdict-join layer: an unresolved consumer makes the pair
    /// unverifiable, and that must pin the edge to `None` — NOT a
    /// compatible-by-absence. With explicit verdicts the absence default is
    /// gone entirely, but the unverifiable pin is still the load-bearing
    /// half.
    #[test]
    fn apply_pair_outcomes_graphql_unverifiable_edge_none() {
        let outcomes = vec![
            outcome(
                "GRAPHQL",
                "subscription|orderUpdated",
                "web-frontend/lib/graphql.ts:84",
                VerdictBucket::Unverifiable,
                Some("consumer type was not resolved at capture time"),
            ),
            outcome(
                "GRAPHQL",
                "query|order",
                "web-frontend/lib/graphql.ts:76",
                VerdictBucket::Compatible,
                None,
            ),
        ];
        let mut matches = vec![
            edge_at(
                "graphql|subscription|orderUpdated",
                "web-frontend",
                "web-frontend/lib/graphql.ts:84",
            ),
            edge_at(
                "graphql|query|order",
                "web-frontend",
                "web-frontend/lib/graphql.ts:76",
            ),
        ];
        apply_pair_outcomes(&outcomes, &mut matches);

        assert_eq!(
            matches[0].type_compatible, None,
            "an unresolved graphql consumer makes the edge unverifiable (None), \
             never a fake Some(true)"
        );
        assert!(matches[0].mismatch_reason.is_none());
        assert_eq!(
            matches[1].type_compatible,
            Some(true),
            "the resolved graphql edge with an explicit compatible verdict reads Some(true)"
        );
    }

    /// THE live compat=1/6 regression class. The pair outcome may carry the
    /// producer path in normalized form (`/orders/:param`) while the edge's
    /// `producer_key` keeps the SOURCE param name (`/orders/:id`). The join
    /// must collapse both to `:param`; otherwise the incompatible verdict
    /// misses the edge.
    #[test]
    fn apply_pair_outcomes_joins_across_param_name_normalization() {
        let outcomes = vec![
            outcome(
                "GET",
                "/orders/:param",
                "web-frontend/lib/api.ts:36",
                VerdictBucket::Incompatible,
                Some("Order is not assignable to OrderView"),
            ),
            outcome(
                "GET",
                "/orders/:param",
                "payments-svc/clients/orders.client.ts:13",
                VerdictBucket::Compatible,
                None,
            ),
            outcome(
                "POST",
                "/payments",
                "web-frontend/lib/api.ts:48",
                VerdictBucket::Unverifiable,
                None,
            ),
            outcome(
                "GRAPHQL",
                "query|order",
                "web-frontend/lib/graphql.ts:50",
                VerdictBucket::Compatible,
                None,
            ),
        ];
        let mut matches = vec![
            edge_at(
                "http|GET|/orders/:id",
                "web-frontend",
                "web-frontend/lib/api.ts:36",
            ),
            edge_at(
                "http|GET|/orders/:id",
                "payments-svc",
                "payments-svc/clients/orders.client.ts:13",
            ),
            edge_at(
                "http|POST|/payments",
                "web-frontend",
                "web-frontend/lib/api.ts:48",
            ),
            edge_at(
                "graphql|query|order",
                "web-frontend",
                "web-frontend/lib/graphql.ts:50",
            ),
        ];

        apply_pair_outcomes(&outcomes, &mut matches);

        assert_eq!(
            matches[0].type_compatible,
            Some(false),
            "the web consumer's incompatible verdict must attach despite :id vs :param"
        );
        assert_eq!(
            matches[1].type_compatible,
            Some(true),
            "the payments consumer of the same producer keeps its own compatible verdict"
        );
        assert_eq!(
            matches[2].type_compatible, None,
            "POST /payments is unverifiable → None, never a fake compatible"
        );
        assert_eq!(
            matches[3].type_compatible,
            Some(true),
            "a graphql edge with an explicit compatible verdict reads Some(true)"
        );
    }

    #[test]
    fn verdict_join_reads_every_param_spelling_as_one_identity() {
        for spelled in [
            "/orders/:id",
            "/orders/{id}",
            "/orders/[id]",
            "/orders/<id>",
            "/orders/${id}",
        ] {
            assert_eq!(carrick_match::route_identity(spelled), "/orders/:");
            assert_eq!(pairing_key_path(spelled), "/orders/:param");
        }
        assert_eq!(carrick_match::route_identity("/payments"), "/payments");
        assert_eq!(carrick_match::route_identity("/"), "/");
    }

    /// carrick#3496 slice 2b: a producer key spelled `<id>` joins an outcome
    /// whose identity is `:id` (the old reader kept `<id>` and missed).
    #[test]
    fn apply_pair_outcomes_joins_angle_bracket_producer_key() {
        let outcomes = vec![outcome(
            "GET",
            "/orders/:id",
            "web-frontend/lib/api.ts:36",
            VerdictBucket::Incompatible,
            Some("Order is not assignable to OrderView"),
        )];
        let mut matches = vec![edge_at(
            "http|GET|/orders/<id>",
            "web-frontend",
            "web-frontend/lib/api.ts:36",
        )];
        apply_pair_outcomes(&outcomes, &mut matches);
        assert_eq!(matches[0].type_compatible, Some(false));
    }

    /// carrick#3170: the services read back out of a type pairing are the
    /// ones it was spelled from, and no other spelling reads as one.
    #[test]
    fn pair_key_services_reads_back_the_two_services() {
        let pair = pair_key_of(
            "orders-api",
            "GRAPHQL",
            "Query.order",
            "web",
            "src/a~b.ts",
            crate::cloud_storage::ManifestTypeKind::Response,
        );
        assert_eq!(pair_key_services(&pair), Some(("orders-api", "web")));
        assert_eq!(pair_key_services("POST /orders/:id~PUT"), None);
        assert_eq!(
            pair_key_services("orders-api|GET|/x~web|src/a.ts|both"),
            None
        );
    }

    /// carrick#3092: the pairing key is the type pairing's spelling without its
    /// direction, so the type pair keeps the spelling it always had.
    #[test]
    fn pairing_key_is_the_type_pair_key_without_its_direction() {
        let pairing = pairing_key_of("orders-api", "GET", "/orders/{id}", "web", "src/a.ts");
        assert_eq!(pairing, "orders-api|GET|/orders/:param~web|src/a.ts");
        for (kind, direction) in [
            (crate::cloud_storage::ManifestTypeKind::Request, "request"),
            (crate::cloud_storage::ManifestTypeKind::Response, "response"),
        ] {
            assert_eq!(
                pair_key_of("orders-api", "GET", "/orders/{id}", "web", "src/a.ts", kind),
                format!("{pairing}|{direction}")
            );
        }
    }

    /// THE #260 regression. One producer endpoint (`GET /orders/:id`) with TWO
    /// consumers of differing compatibility. Each pair outcome carries its own
    /// consumer identity, so the verdicts must be distinct and correctly
    /// attributed to each consumer's edge — never smeared.
    #[test]
    fn overlay_compat_verdicts_keys_per_consumer_no_smear() {
        let analyzer = analyzer_with_outcomes(vec![
            outcome(
                "GET",
                "/orders/:id",
                "web-frontend/src/orders.ts:42:3",
                VerdictBucket::Incompatible,
                Some("Order.id: number is not assignable to OrderView.id: string"),
            ),
            outcome(
                "GET",
                "/orders/:id",
                "payments-svc/src/orders-client.ts:18:5",
                VerdictBucket::Compatible,
                None,
            ),
        ]);

        // Two edges into the SAME producer endpoint, distinguished only by their
        // consumer identity (repo + call-site location).
        let payments = edge_at(
            "http|GET|/orders/:id",
            "payments-svc",
            "payments-svc/src/orders-client.ts:18:5",
        );
        let web = edge_at(
            "http|GET|/orders/:id",
            "web-frontend",
            "web-frontend/src/orders.ts:42",
        );
        let mut matches = vec![payments, web];
        analyzer.overlay_compat_verdicts(&mut matches);

        // payments-svc: compatible, from its own explicit verdict.
        assert_eq!(
            matches[0].consumer_repo, "payments-svc",
            "fixture ordering sanity"
        );
        assert_eq!(
            matches[0].type_compatible,
            Some(true),
            "the compatible consumer keeps its true verdict"
        );
        assert!(matches[0].mismatch_reason.is_none());

        // web-frontend: incompatible — and crucially NOT smeared with payments'
        // compatible verdict (the #260 false-negative).
        assert_eq!(matches[1].consumer_repo, "web-frontend");
        assert_eq!(
            matches[1].type_compatible,
            Some(false),
            "the incompatible consumer's edge must read Some(false), not the \
             smeared Some(true) — this is the #260 collapse"
        );
        assert_eq!(
            matches[1].mismatch_reason.as_deref(),
            Some("Order.id: number is not assignable to OrderView.id: string"),
        );
    }

    /// A GraphQL edge joins its explicit compatible verdict just like HTTP.
    #[test]
    fn overlay_compat_verdicts_graphql_edge_joins_compatible() {
        let analyzer = analyzer_with_outcomes(vec![outcome(
            "GRAPHQL",
            "query|order",
            "web-frontend/src/query.ts:7",
            VerdictBucket::Compatible,
            None,
        )]);

        let mut matches = vec![edge_at(
            "graphql|query|order",
            "web-frontend",
            "web-frontend/src/query.ts:7",
        )];
        analyzer.overlay_compat_verdicts(&mut matches);

        assert_eq!(
            matches[0].type_compatible,
            Some(true),
            "a GraphQL edge with an explicit compatible verdict reads Some(true)"
        );
        assert!(matches[0].mismatch_reason.is_none());
    }

    /// A GraphQL consumer row that selects a field its served schema does not
    /// declare decides its response pair (crate::graphql_selection): a break
    /// when the scan holds the whole schema, a doubt that keeps the pair from
    /// reading compatible when it may not. The check's own incompatible
    /// answer stands beside a doubt, and a request pair and a same-service pair
    /// are left as the check left them.
    #[test]
    fn an_undeclared_selection_decides_the_graphql_response_pair() {
        use crate::graphql_selection::{PartialSchema, UndeclaredField, UndeclaredSelection};
        use crate::operation::GraphqlOperationKind;
        let row = |field: &str, line: u32, partial: Option<PartialSchema>| ApiEndpointDetails {
            service_name: Some("consumer-svc".to_string()),
            undeclared_selection: Some(UndeclaredSelection {
                fields: vec![UndeclaredField {
                    on_type: "Order".to_string(),
                    field: "etaDays".to_string(),
                }],
                schema: "api/schema.graphql".to_string(),
                partial,
                types: Default::default(),
                base_declared: false,
            }),
            ..graphql_details(
                OperationKey::graphql(GraphqlOperationKind::Query, field),
                &format!("web/src/{field}.tsx:{line}"),
            )
        };
        let mut analyzer = Analyzer::new(Config::default());
        analyzer.calls = vec![
            row("order", 7, None),
            row("invoice", 3, Some(PartialSchema::SchemaTextInSource)),
            row("refund", 4, Some(PartialSchema::SeveralSchemas)),
            row("note", 5, None),
            row("ledger", 6, None),
        ];
        let mut same_service = outcome(
            "GRAPHQL",
            "query|note",
            "web/src/note.tsx:5",
            VerdictBucket::Compatible,
            None,
        );
        same_service.producer_service = "consumer-svc".to_string();
        let mut request = outcome(
            "GRAPHQL",
            "query|ledger",
            "web/src/ledger.tsx:6",
            VerdictBucket::Compatible,
            None,
        );
        request.type_kind = crate::cloud_storage::ManifestTypeKind::Request;
        analyzer.set_pair_outcomes(vec![
            outcome(
                "GRAPHQL",
                "query|order",
                "web/src/order.tsx:7",
                VerdictBucket::Compatible,
                None,
            ),
            outcome(
                "GRAPHQL",
                "query|invoice",
                "web/src/invoice.tsx:3",
                VerdictBucket::Compatible,
                None,
            ),
            outcome(
                "GRAPHQL",
                "query|refund",
                "web/src/refund.tsx:4",
                VerdictBucket::Incompatible,
                Some("Type 'string' is not assignable to type 'number'."),
            ),
            same_service,
            request,
        ]);
        let outcomes = analyzer.pair_outcomes();

        let broken = &outcomes[0];
        assert_eq!(broken.bucket, VerdictBucket::Incompatible);
        assert!(broken.resolved && broken.unresolved_reason.is_none());
        assert_eq!(
            broken.diagnostic.as_deref(),
            Some(
                "The operation selects `Order.etaDays`, which the schema `api/schema.graphql` \
                 does not declare; a GraphQL server rejects the whole operation."
            )
        );
        assert!(!broken.judged, "read from the rows again on every run");

        let doubted = &outcomes[1];
        assert_eq!(doubted.bucket, VerdictBucket::Unverifiable);
        assert!(!doubted.resolved);
        assert!(
            doubted
                .unresolved_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("`Order.etaDays`")
                    && reason.contains("builds its schema")),
            "{:?}",
            doubted.unresolved_reason
        );

        let checked = &outcomes[2];
        assert_eq!(checked.bucket, VerdictBucket::Incompatible);
        assert_eq!(
            checked.diagnostic.as_deref(),
            Some("Type 'string' is not assignable to type 'number'.")
        );
        assert!(checked.judged);

        assert_eq!(
            outcomes[3].bucket,
            VerdictBucket::Compatible,
            "same service"
        );
        assert_eq!(
            outcomes[4].bucket,
            VerdictBucket::Compatible,
            "request half"
        );
    }

    /// carrick#4670: a selection break the PR's own schema diff proves
    /// carries that mark onto its finding; a break with no base read behind
    /// it, and a GraphQL break the type check found, carry none.
    #[test]
    fn a_selection_break_the_pr_diff_proves_marks_its_finding() {
        use crate::graphql_selection::{UndeclaredField, UndeclaredSelection};
        use crate::operation::GraphqlOperationKind;
        let row = |field: &str, line: u32, base_declared: bool| ApiEndpointDetails {
            service_name: Some("consumer-svc".to_string()),
            undeclared_selection: Some(UndeclaredSelection {
                fields: vec![UndeclaredField {
                    on_type: "Order".to_string(),
                    field: "etaDays".to_string(),
                }],
                schema: "api/schema.graphql".to_string(),
                partial: None,
                types: Default::default(),
                base_declared,
            }),
            ..graphql_details(
                OperationKey::graphql(GraphqlOperationKind::Query, field),
                &format!("web/src/{field}.tsx:{line}"),
            )
        };
        let mut analyzer = Analyzer::new(Config::default());
        analyzer.calls = vec![row("order", 7, true), row("invoice", 3, false)];
        let compatible = |field: &str, site: &str| {
            outcome(
                "GRAPHQL",
                &format!("query|{field}"),
                site,
                VerdictBucket::Compatible,
                None,
            )
        };
        analyzer.set_pair_outcomes(vec![
            compatible("order", "web/src/order.tsx:7"),
            compatible("invoice", "web/src/invoice.tsx:3"),
            outcome(
                "GRAPHQL",
                "query|refund",
                "web/src/refund.tsx:4",
                VerdictBucket::Incompatible,
                Some("Type 'string' is not assignable to type 'number'."),
            ),
        ]);
        let marks: Vec<(String, bool)> = analyzer
            .get_type_mismatch_findings()
            .iter()
            .map(|finding| {
                let Finding::TypeMismatch { call_sites, .. } = finding else {
                    panic!("{finding:?}");
                };
                (call_sites.join(","), finding.decided_by_pr_diff())
            })
            .collect();
        assert_eq!(
            marks,
            [
                ("web/src/order.tsx:7".to_string(), true),
                ("web/src/invoice.tsx:3".to_string(), false),
                ("web/src/refund.tsx:4".to_string(), false),
            ]
        );
    }

    /// The socket cross-repo join. A `socket|DIRECTION|event` edge joins its
    /// outcome by the `("SOCKET", "<DIRECTION>|<event>")` identity that
    /// `parse_producer_key` recovers from the edge — `Some(false)` + reason
    /// on a mismatch, `Some(true)` on an explicit compatible.
    #[test]
    fn apply_pair_outcomes_joins_socket_edge() {
        let outcomes = vec![
            outcome(
                "SOCKET",
                "CLIENT->SERVER|chat:bad",
                "client/src/chat.ts:20",
                VerdictBucket::Incompatible,
                Some("Sent type is not assignable to listener type"),
            ),
            outcome(
                "SOCKET",
                "SERVER->CLIENT|payment:settled",
                "payments-svc/realtime/server.ts:27",
                VerdictBucket::Compatible,
                None,
            ),
        ];

        let mut matches = vec![
            edge_at(
                "socket|SERVER->CLIENT|payment:settled",
                "payments-svc",
                "payments-svc/realtime/server.ts:27",
            ),
            edge_at(
                "socket|CLIENT->SERVER|chat:bad",
                "chat-svc",
                "client/src/chat.ts:20:5",
            ),
        ];
        apply_pair_outcomes(&outcomes, &mut matches);

        assert_eq!(
            matches[0].type_compatible,
            Some(true),
            "the compatible socket edge reads Some(true) from its explicit verdict"
        );
        assert!(matches[0].mismatch_reason.is_none());

        assert_eq!(
            matches[1].type_compatible,
            Some(false),
            "the socket edge with an incompatible outcome reads Some(false)"
        );
        assert_eq!(
            matches[1].mismatch_reason.as_deref(),
            Some("Sent type is not assignable to listener type"),
        );
    }

    /// `parse_producer_key` recovers the `(pseudo-method, identity)` join pair
    /// from a graphql canonical key. The KIND stays lowercase on both the key
    /// and the v2 pair identity, so the two sides agree with no case folding.
    #[test]
    fn parse_producer_key_recovers_graphql_pair() {
        assert_eq!(
            parse_producer_key("graphql|query|order"),
            Some(("GRAPHQL".to_string(), "query|order".to_string())),
        );
        assert_eq!(
            parse_producer_key("graphql|subscription|orderUpdated"),
            Some((
                "GRAPHQL".to_string(),
                "subscription|orderUpdated".to_string()
            )),
        );
        // Malformed (missing field) → no join key, edge stays None.
        assert_eq!(parse_producer_key("graphql|query|"), None);
        assert_eq!(parse_producer_key("graphql|query"), None);
    }

    /// The graphql cross-repo join: incompatible direction. The outcome's
    /// `("GRAPHQL", "<kind>|<field>")` identity joins the edge's canonical
    /// key, landing `Some(false)` + reason.
    #[test]
    fn apply_pair_outcomes_joins_graphql_edge() {
        let outcomes = vec![
            outcome(
                "GRAPHQL",
                "subscription|orderUpdated",
                "web-frontend/lib/graphql.ts:80",
                VerdictBucket::Incompatible,
                Some("note?: optional producer field is not assignable to required consumer field"),
            ),
            outcome(
                "GRAPHQL",
                "query|order",
                "web-frontend/lib/graphql.ts:76",
                VerdictBucket::Compatible,
                None,
            ),
        ];

        let mut matches = vec![
            edge_at(
                "graphql|query|order",
                "web-frontend",
                "web-frontend/lib/graphql.ts:76",
            ),
            edge_at(
                "graphql|subscription|orderUpdated",
                "web-frontend",
                "web-frontend/lib/graphql.ts:80:5",
            ),
        ];
        apply_pair_outcomes(&outcomes, &mut matches);

        assert_eq!(
            matches[0].type_compatible,
            Some(true),
            "the compatible graphql edge reads Some(true) from its explicit verdict"
        );
        assert!(matches[0].mismatch_reason.is_none());

        assert_eq!(
            matches[1].type_compatible,
            Some(false),
            "the graphql edge with an incompatible outcome reads Some(false)"
        );
        assert_eq!(
            matches[1].mismatch_reason.as_deref(),
            Some("note?: optional producer field is not assignable to required consumer field"),
        );
    }

    /// Pub/sub canonical keys are 2-segment (`pubsub|<topic>`, broker excluded
    /// from identity), so the third `splitn(3, '|')` field is `None`.
    /// `parse_producer_key` must still recover `("PUBSUB", "<topic>")`. A
    /// topic carries no path params, so `route_identity` leaves it
    /// unchanged — guarding a future param-collapse refactor from silently
    /// breaking the pub/sub join.
    #[test]
    fn parse_producer_key_recovers_pubsub_pair() {
        assert_eq!(
            parse_producer_key("pubsub|order.placed"),
            Some(("PUBSUB".to_string(), "order.placed".to_string())),
        );
        // Empty topic → no join key, edge stays None.
        assert_eq!(parse_producer_key("pubsub|"), None);
        // A topic with dots/no slashes is unaffected by the HTTP path-param
        // collapse, so the two sides of the join still agree.
        assert_eq!(
            carrick_match::route_identity("order.placed"),
            "order.placed"
        );
    }

    /// The pub/sub cross-repo join. The outcome's `("PUBSUB", "<topic>")`
    /// identity joins the edge's canonical key — `Some(true)` on an explicit
    /// compatible, `Some(false)` + reason on a reported mismatch.
    #[test]
    fn apply_pair_outcomes_joins_pubsub_edge() {
        let outcomes = vec![
            outcome(
                "PUBSUB",
                "order.placed",
                "orders-svc/src/publisher.ts:42",
                VerdictBucket::Incompatible,
                Some("Type 'WideOrder' is not assignable to type 'StrictOrder'"),
            ),
            outcome(
                "PUBSUB",
                "metrics.page_view",
                "analytics-svc/src/track.ts:10",
                VerdictBucket::Compatible,
                None,
            ),
        ];

        let mut matches = vec![
            edge_at(
                "pubsub|metrics.page_view",
                "analytics-svc",
                "analytics-svc/src/track.ts:10",
            ),
            edge_at(
                "pubsub|order.placed",
                "orders-svc",
                "orders-svc/src/publisher.ts:42",
            ),
        ];
        apply_pair_outcomes(&outcomes, &mut matches);

        assert_eq!(
            matches[0].type_compatible,
            Some(true),
            "the compatible pub/sub edge reads Some(true) from its explicit verdict"
        );
        assert!(matches[0].mismatch_reason.is_none());

        assert_eq!(
            matches[1].type_compatible,
            Some(false),
            "the pub/sub edge with an incompatible outcome reads Some(false)"
        );
        assert_eq!(
            matches[1].mismatch_reason.as_deref(),
            Some("Type 'WideOrder' is not assignable to type 'StrictOrder'"),
        );
    }

    /// When the check itself failed, the engine degrades every probing pair
    /// to unverifiable with the failure as the reason — the edge reads
    /// `None`, never compatible.
    #[test]
    fn overlay_compat_verdicts_treats_check_failure_as_unverifiable() {
        let analyzer = analyzer_with_outcomes(vec![outcome(
            "POST",
            "/payments",
            PAYMENTS_CONSUMER_LOC,
            VerdictBucket::Unverifiable,
            Some("type check did not run: v2 check failed: pnpm missing"),
        )]);

        let mut matches = vec![edge("http|POST|/payments")];
        analyzer.overlay_compat_verdicts(&mut matches);

        assert_eq!(
            matches[0].type_compatible, None,
            "a failed check is not a verdict — edges stay None"
        );
    }

    // ---- #378/#381: path-specificity gate on cross-repo pairing ----

    /// Repo-tagged producer endpoint for the specificity-gate tests.
    fn resolved_in(
        method: &str,
        full_path: &str,
        repo: &str,
    ) -> crate::mount_graph::ResolvedEndpoint {
        crate::mount_graph::ResolvedEndpoint {
            repo_name: Some(repo.to_string()),
            ..resolved(method, full_path)
        }
    }

    /// Consumer-side data call, repo-tagged as the cross-repo merge does, so
    /// `build_cross_repo_match` can attribute the consumer repo. The
    /// `(METHOD, canonical_path, file_location)` triple must mirror the
    /// `analyzer.calls` entry it corresponds to.
    fn data_call_in(
        method: &str,
        canonical_path: &str,
        file: &str,
        repo: &str,
    ) -> crate::mount_graph::DataFetchingCall {
        crate::mount_graph::DataFetchingCall {
            procedure: None,
            method: method.to_string(),
            target_url: canonical_path.to_string(),
            canonical_path: canonical_path.to_string(),
            client: "fetch".to_string(),
            file_location: file.to_string(),
            call_kind: None,
            repo_name: Some(repo.to_string()),
            service_name: None,
            host: None,
            line: None,
            base: None,
            consumers_not_resolved: None,
            resolution_source: None,
            dispatch: None,
            role: None,
            reaches_request: None,
            library_semantics: Vec::new(),
            own_route: false,
            static_asset: None,
            claim: None,
        }
    }

    /// Convention pin (#368): both sides of a cross-repo match row carry the
    /// `service_name ?? repo_name` id. In a monorepo (carrick.json
    /// `services[]`) producer AND consumer are named by service; a repo-only
    /// consumer id left rows asymmetric (`web -> <repo>`), breaking every
    /// join on edge identity — the eval scorer's owner attribution and the
    /// cloud's `attach_compat_verdicts` consumer filter included.
    #[test]
    fn match_row_ids_are_service_qualified_on_both_sides() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(http_call(
            "POST",
            "/api/v2/client/:workspaceId/user",
            "apps/web/src/client.ts:12",
        ));

        let mut mount_graph = MountGraph::new();
        // Producer: the `api` service of monorepo `acme-mono`.
        let mut producer = resolved_in("POST", "/api/v2/client/:workspaceId/user", "acme-mono");
        producer.service_name = Some("api".to_string());
        mount_graph.endpoints.push(producer);
        // Consumer: the `web` service of the same monorepo.
        let mut consumer = data_call_in(
            "POST",
            "/api/v2/client/:workspaceId/user",
            "apps/web/src/client.ts:12",
            "acme-mono",
        );
        consumer.service_name = Some("web".to_string());
        mount_graph.data_calls.push(consumer);

        let (_, _, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(edges.len(), 1, "expected one edge, got {edges:?}");
        assert_eq!(
            (
                edges[0].producer_repo.as_str(),
                edges[0].consumer_repo.as_str()
            ),
            ("api", "web"),
            "both sides must carry the service-qualified id"
        );
    }

    /// KILL (#381): a wildcard-only producer (`GET /*`, the SPA fallback
    /// shape) routes every call but corroborates none of them. The pairing
    /// must not produce a cross-repo edge, must not mark the fallback
    /// verified, must not turn the absorbed call into a missing endpoint, and
    /// must not report the fallback as orphaned.
    #[test]
    fn catch_all_only_producer_absorbs_but_never_pairs() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(http_call(
            "GET",
            "/internal/metrics/export",
            "metrics-svc/src/client.ts:9",
        ));

        let mut mount_graph = MountGraph::new();
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/*", "site-shell"));
        mount_graph.data_calls.push(data_call_in(
            "GET",
            "/internal/metrics/export",
            "metrics-svc/src/client.ts:9",
            "metrics-svc",
        ));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert!(
            edges.is_empty(),
            "a wildcard-only producer must not pair with arbitrary calls, got {edges:?}"
        );
        assert!(
            verified.is_empty(),
            "no-signal absorption is not verification, got {verified:?}"
        );
        assert!(
            findings.is_empty(),
            "absorbed call is not missing, and a catch-all is never orphaned; got {findings:?}"
        );
    }

    /// KILL (#537): a consumer call whose own path never resolved — the shape
    /// a config-object request the scanner could not read leaves behind — must
    /// never pair with anything, least of all the producer catch-all that
    /// routes literally every path. Both sides being `/*` is the case the
    /// exact-equality shortcut in `match_agreement` scored as a match. The
    /// call stays UNMATCHED and says so, rather than vanishing into a
    /// confident-looking edge.
    #[test]
    fn unknown_path_call_never_pairs_and_is_reported_unmatched() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer
            .calls
            .push(http_call("POST", "/*", "action-svc/src/client.ts:45"));

        let mut mount_graph = MountGraph::new();
        mount_graph
            .endpoints
            .push(resolved_in("POST", "/*", "site-shell"));
        mount_graph.data_calls.push(data_call_in(
            "POST",
            "/*",
            "action-svc/src/client.ts:45",
            "action-svc",
        ));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert!(
            edges.is_empty(),
            "an unresolved call path must not pair with any producer, got {edges:?}"
        );
        assert!(
            verified.is_empty(),
            "absorbing a path-less call verifies nothing, got {verified:?}"
        );
        let missing: Vec<_> = findings
            .iter()
            .filter(|f| matches!(f, Finding::MissingEndpoint { .. }))
            .collect();
        assert_eq!(
            missing.len(),
            1,
            "the call must surface as unmatched, got {findings:?}"
        );
        assert!(
            !findings
                .iter()
                .any(|f| matches!(f, Finding::OrphanedEndpoint { .. })),
            "a catch-all producer is never orphaned, got {findings:?}"
        );
    }

    /// KILL (#381): a catch-all producer must not pair with a call that has a
    /// more specific in-org producer available — the call pairs with the
    /// maximal-agreement producer only.
    #[test]
    fn catch_all_never_outranks_specific_producer() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(http_call(
            "GET",
            "/api/v1/chat/new",
            "web-client/src/chat.ts:14",
        ));

        let mut mount_graph = MountGraph::new();
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/api/**", "gateway"));
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/api/v1/chat/new", "chat-svc"));
        mount_graph.data_calls.push(data_call_in(
            "GET",
            "/api/v1/chat/new",
            "web-client/src/chat.ts:14",
            "web-client",
        ));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            edges.len(),
            1,
            "only the most specific producer pairs, got {edges:?}"
        );
        assert_eq!(edges[0].producer_repo, "chat-svc");
        assert_eq!(edges[0].consumer_repo, "web-client");
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "GET".to_string(),
                "/api/v1/chat/new".to_string(),
                crate::operation::EndpointProvenance::Route
            )],
            "the catch-all is not verified by a call it lost"
        );
        assert!(
            findings.is_empty(),
            "the out-ranked catch-all is a mount, not an orphan; got {findings:?}"
        );
    }

    /// KILL (#378): a consumer call whose base is an UNDECLARED template
    /// variable (`${authHost}/oauth/token`) must not silently strip the base
    /// and pair with an in-org producer that happens to serve the same
    /// generic path. The call (its base read from the AST as `AUTH_HOST`) surfaces as an env-var advisory (declare the
    /// base in carrick.json) and the producer keeps its honest orphan state.
    #[test]
    fn unknown_template_base_is_advisory_not_match() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(http_call(
            "POST",
            "${AUTH_HOST}/oauth/token",
            "billing-svc/src/auth.ts:21",
        ));

        let mut mount_graph = MountGraph::new();
        mount_graph
            .endpoints
            .push(resolved_in("POST", "/oauth/token", "auth-shim"));
        let mut stated = data_call_in(
            "POST",
            "${AUTH_HOST}/oauth/token",
            "billing-svc/src/auth.ts:21",
            "billing-svc",
        );
        stated.base = Some(crate::call_base::CallBaseResolution {
            written: "${AUTH_HOST}".to_string(),
            kind: crate::call_base::CallBaseKind::Env,
            env_var: Some("AUTH_HOST".to_string()),
            fallback: None,
            fallback_is_loopback: false,
            declared_optional: None,
        });
        mount_graph.data_calls.push(stated);

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert!(
            edges.is_empty(),
            "an undeclared base must never pair across repos, got {edges:?}"
        );
        assert!(verified.is_empty());
        assert_eq!(
            findings,
            vec![
                Finding::orphaned_endpoint("POST", "/oauth/token", Some("auth-shim".to_string())),
                Finding::env_var_call(
                    "POST",
                    "/oauth/token",
                    "AUTH_HOST",
                    vec!["billing-svc/src/auth.ts:21".into()],
                ),
            ],
            "the call is an advisory to classify the base, not a match or a missing endpoint"
        );
    }

    /// KEEP (#378): the SAME generic path pairs fine once the base is
    /// declared internal — corroboration comes from the declared base, not
    /// from the path's shape. No path is ever blanket-excluded.
    #[test]
    fn declared_internal_base_still_pairs_generic_path() {
        let config = Config {
            internal_env_vars: ["AUTH_HOST".to_string()].into_iter().collect(),
            ..Config::default()
        };
        let mut analyzer = Analyzer::new(config);

        analyzer.calls.push(http_call(
            "POST",
            "ENV_VAR:AUTH_HOST:/oauth/token",
            "billing-svc/src/auth.ts:21",
        ));

        let mut mount_graph = MountGraph::new();
        mount_graph
            .endpoints
            .push(resolved_in("POST", "/oauth/token", "auth-shim"));
        mount_graph.data_calls.push(data_call_in(
            "POST",
            "ENV_VAR:AUTH_HOST:/oauth/token",
            "billing-svc/src/auth.ts:21",
            "billing-svc",
        ));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            edges.len(),
            1,
            "declared base corroborates the pair, got {edges:?}"
        );
        assert_eq!(edges[0].producer_repo, "auth-shim");
        assert_eq!(edges[0].consumer_repo, "billing-svc");
        assert_eq!(edges[0].consumer_key, "http|POST|/oauth/token");
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "POST".to_string(),
                "/oauth/token".to_string(),
                crate::operation::EndpointProvenance::Route
            )]
        );
        assert!(findings.is_empty(), "got {findings:?}");
    }

    /// KEEP (carrick#1926, reversing the HTTP half of #397): a service
    /// calling its OWN endpoint is a consumer of it, so the pair is an edge
    /// whose two ends are one id, and that equality is its only mark. The
    /// endpoint is verified by the call and not orphaned. Pins the monorepo
    /// shape, where both sides carry the same `service_name ?? repo_name` id
    /// (#368). Putting the `producer_repo != consumer_repo` test back in the
    /// matcher's producer/consumer arm empties `edges` and fails this.
    #[test]
    fn http_same_service_pair_is_an_edge_and_verifies_the_endpoint() {
        let config = Config {
            internal_env_vars: ["API_URL".to_string()].into_iter().collect(),
            ..Config::default()
        };
        let mut analyzer = Analyzer::new(config);

        analyzer.calls.push(http_call(
            "GET",
            "ENV_VAR:API_URL:/api/self-status",
            "apps/web/src/status.ts:7",
        ));

        let mut mount_graph = MountGraph::new();
        // Producer: the `web` service of monorepo `acme-mono`.
        let mut producer = resolved_in("GET", "/api/self-status", "acme-mono");
        producer.service_name = Some("web".to_string());
        mount_graph.endpoints.push(producer);
        // Consumer: the SAME `web` service calling its own endpoint.
        let mut consumer = data_call_in(
            "GET",
            "ENV_VAR:API_URL:/api/self-status",
            "apps/web/src/status.ts:7",
            "acme-mono",
        );
        consumer.service_name = Some("web".to_string());
        mount_graph.data_calls.push(consumer);

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(
            edges.len(),
            1,
            "a service calling its own route is one edge, got {edges:?}"
        );
        assert_eq!(edges[0].producer_repo, "web");
        assert_eq!(
            edges[0].consumer_repo, edges[0].producer_repo,
            "the pair's two ends are one service id"
        );
        assert_eq!(edges[0].producer_key, "http|GET|/api/self-status");
        assert_eq!(edges[0].consumer_key, "http|GET|/api/self-status");
        assert_eq!(
            edges[0].consumer_location.as_deref(),
            Some("apps/web/src/status.ts:7")
        );
        assert_eq!(
            edges[0].relationship,
            carrick_match::MatchRelationship::ProducerConsumer
        );
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "GET".to_string(),
                "/api/self-status".to_string(),
                crate::operation::EndpointProvenance::Route
            )],
            "the endpoint is verified by its own service's call"
        );
        assert!(
            findings.is_empty(),
            "matched means neither missing nor orphaned, got {findings:?}"
        );
    }

    /// Must-not 3 of carrick#1944: a call its own service's catch-all would
    /// route goes to the sibling that serves it on more literal segments.
    /// The row still says `own_route`, because that is what one service knows
    /// about itself, and the edge is the sibling's, because the pair is
    /// decided over every service's routes by maximal literal agreement.
    /// Nothing in the matcher reads the mark: narrowing the pool to the
    /// caller's own routes on it would draw the edge to the catch-all.
    #[test]
    fn a_call_a_sibling_serves_on_more_literal_segments_is_the_sibling_s_edge() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer
            .calls
            .push(http_call("GET", "/api/orders/:id", "web/src/orders.ts:4"));

        let mut mount_graph = MountGraph::new();
        // The caller's own catch-all, and the sibling's concrete route.
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/api/**", "web"));
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/api/orders/:orderId", "api"));
        let mut call = data_call_in("GET", "/api/orders/:id", "web/src/orders.ts:4", "web");
        call.own_route = true;
        mount_graph.data_calls.push(call);

        let (_findings, _verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        let pairs: Vec<(&str, &str, &str)> = edges
            .iter()
            .map(|e| {
                (
                    e.producer_repo.as_str(),
                    e.producer_key.as_str(),
                    e.consumer_repo.as_str(),
                )
            })
            .collect();
        assert_eq!(
            pairs,
            vec![("api", "http|GET|/api/orders/:orderId", "web")],
            "the sibling's concrete route is the producer, and no edge goes to the catch-all"
        );
    }

    /// KEEP: literal paths keep pairing on their own signal — a
    /// single-segment `/nodes` as much as a deep `/api/v1/chat/new`, and a
    /// param route against a concrete caller value. No specificity threshold
    /// is applied to a pairing that literal segments corroborate.
    #[test]
    fn literal_and_param_paths_keep_pairing() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer
            .calls
            .push(http_call("GET", "/nodes", "web-client/src/graph.ts:3"));
        analyzer.calls.push(http_call(
            "GET",
            "/api/v1/chat/new",
            "web-client/src/chat.ts:14",
        ));
        analyzer
            .calls
            .push(http_call("GET", "/users/123", "web-client/src/user.ts:8"));

        let mut mount_graph = MountGraph::new();
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/nodes", "graph-svc"));
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/api/v1/chat/new", "chat-svc"));
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/users/:id", "user-svc"));
        for (path, file) in [
            ("/nodes", "web-client/src/graph.ts:3"),
            ("/api/v1/chat/new", "web-client/src/chat.ts:14"),
            ("/users/123", "web-client/src/user.ts:8"),
        ] {
            mount_graph
                .data_calls
                .push(data_call_in("GET", path, file, "web-client"));
        }

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        let producer_repos: std::collections::BTreeSet<&str> =
            edges.iter().map(|e| e.producer_repo.as_str()).collect();
        assert_eq!(
            producer_repos,
            ["chat-svc", "graph-svc", "user-svc"].into_iter().collect(),
            "got {edges:?}"
        );
        assert_eq!(verified.len(), 3);
        assert!(findings.is_empty(), "got {findings:?}");
    }

    /// KEEP: a catch-all with a literal mount prefix (the shape file-based
    /// routing synthesizes for a Next.js `[...slug]` route) still pairs when
    /// it is the most specific producer available — the literal prefix is the
    /// corroborating signal.
    #[test]
    fn sole_prefixed_catch_all_still_pairs() {
        let mut analyzer = Analyzer::new(Config::default());

        analyzer.calls.push(http_call(
            "GET",
            "/files/report/pdf",
            "web-client/src/files.ts:5",
        ));

        let mut mount_graph = MountGraph::new();
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/files/**", "files-svc"));
        mount_graph.data_calls.push(data_call_in(
            "GET",
            "/files/report/pdf",
            "web-client/src/files.ts:5",
            "web-client",
        ));

        let (findings, verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert_eq!(edges.len(), 1, "got {edges:?}");
        assert_eq!(edges[0].producer_repo, "files-svc");
        assert_eq!(
            verified,
            vec![VerifiedEndpointEntry::new(
                "GET".to_string(),
                "/files/**".to_string(),
                crate::operation::EndpointProvenance::Route
            )]
        );
        assert!(findings.is_empty(), "got {findings:?}");
    }

    /// A call path with no literal segment names no operation, so it pairs
    /// with nothing before any method is asked (carrick#3496 slice 2: the
    /// pool checks the unknown path first). A param-only route under another
    /// method is therefore no wrong-verb candidate: the call is missing.
    #[test]
    fn unknown_call_path_is_missing_before_any_wrong_verb_lookup() {
        let mut analyzer = Analyzer::new(Config::default());
        analyzer
            .calls
            .push(http_call("POST", "/:a/:b", "web/src/client.ts:4"));
        let mut mount_graph = MountGraph::new();
        mount_graph
            .endpoints
            .push(resolved_in("GET", "/:x/:y", "api"));
        mount_graph
            .data_calls
            .push(data_call_in("POST", "/:a/:b", "web/src/client.ts:4", "web"));

        let (findings, _verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);

        assert!(edges.is_empty(), "got {edges:?}");
        let kinds: Vec<&str> = findings
            .iter()
            .map(Finding::kind)
            .filter(|kind| *kind != "orphaned_endpoint")
            .collect();
        assert_eq!(kinds, vec!["missing_endpoint"], "got {findings:?}");
    }

    /// The pinned pairing vectors (`crates/carrick-match/tests/fixtures/
    /// pairing.vectors.json`, carrick#3496) run through the scanner's own
    /// call path: each case's producers and call become mount-graph routes
    /// and data calls (HTTP) or index rows (GraphQL, socket, pub/sub), the
    /// analyzer's matchers run, and what they report must be what the
    /// case's `expect` means for the scanner's edges and missing rows. So a
    /// scanner that stops asking `carrick_match::PairingPool`, or reads its
    /// answer differently, fails here and not only on a replay.
    #[test]
    fn pairing_vectors_hold_through_the_scanners_matchers() {
        use sha2::{Digest, Sha256};

        const VECTORS: &[u8] =
            include_bytes!("../../crates/carrick-match/tests/fixtures/pairing.vectors.json");
        // The crate pins the same file (`crates/carrick-match/tests/
        // pairing_vectors.rs` `PINNED_SHA256`); re-pin both together.
        const PINNED_SHA256: &str =
            "48373db96c94a323dc1d8353ae0c1fc51e4ceb8838db13964b5ebff23741c3ff";
        let digest: String = Sha256::digest(VECTORS)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(digest, PINNED_SHA256, "the pairing vector file moved");

        let file: serde_json::Value = serde_json::from_slice(VECTORS).expect("vector JSON");
        let cases = file["cases"].as_array().expect("cases");
        assert!(!cases.is_empty());
        for case in cases {
            let id = case["id"].as_str().expect("case id");
            let producers: Vec<carrick_match::Producer> =
                serde_json::from_value(case["input"]["producers"].clone())
                    .unwrap_or_else(|err| panic!("{id}: producers: {err}"));
            let call: carrick_match::Call = serde_json::from_value(case["input"]["call"].clone())
                .unwrap_or_else(|err| panic!("{id}: call: {err}"));
            // A call that names a procedure is paired by the pool alone: the
            // scanner states no procedure on a call or an endpoint yet, so
            // its matchers cannot be driven by these cases. Its own test
            // arrives with the rows that carry one. An empty call path is
            // the same call as the scanner reads it: the route-shape gate
            // drops an empty target before pairing, so it reports nothing
            // (the pool still answers `unknown_call_path`).
            if call.procedure.is_some() || call.path.as_deref() == Some("") {
                continue;
            }
            let expect = &case["expect"];
            let outcome = expect["outcome"].as_str().expect("outcome");
            let winners = expect["winners"].as_array().expect("winners");
            if call.protocol == "http" {
                check_http_vector(id, &producers, &call, outcome, winners);
            } else {
                check_exact_key_vector(id, &producers, &call, outcome, winners);
            }
        }
    }

    /// A vector's `dispatch_key` string (`body:action=list`) as the row's
    /// dispatch object.
    fn vector_dispatch(key: Option<&str>) -> Option<crate::dispatch::Dispatch> {
        let (location, rest) = key?.split_once(':').expect("location:field=value");
        let (field, value) = rest.split_once('=').expect("field=value");
        Some(crate::dispatch::Dispatch {
            location: match location {
                "body" => crate::dispatch::DispatchLocation::Body,
                "header" => crate::dispatch::DispatchLocation::Header,
                other => panic!("dispatch location {other}"),
            },
            field: field.to_string(),
            value: value.to_string(),
        })
    }

    fn vector_kinds(findings: &[Finding]) -> Vec<&'static str> {
        findings
            .iter()
            .map(Finding::kind)
            .filter(|kind| !matches!(*kind, "orphaned_endpoint" | "shared_external_contract"))
            .collect()
    }

    fn check_http_vector(
        id: &str,
        producers: &[carrick_match::Producer],
        call: &carrick_match::Call,
        outcome: &str,
        winners: &[serde_json::Value],
    ) {
        let method = call.method.as_deref().expect("http call method");
        let path = call.path.as_deref().expect("http call path");
        let file = format!("{}/src/client.ts:1", call.service);
        let mut analyzer = Analyzer::new(Config::default());
        let mut details = http_call(method, path, &file);
        details.dispatch = vector_dispatch(call.dispatch.as_deref());
        analyzer.calls.push(details);
        let mut mount_graph = MountGraph::new();
        for (index, producer) in producers.iter().enumerate() {
            let mut endpoint = resolved_in(
                producer.method.as_deref().expect("http producer method"),
                producer.path.as_deref().expect("http producer path"),
                &producer.service,
            );
            endpoint.file_location = format!("{}/src/server.ts:{}", producer.service, index + 1);
            endpoint.evidence = producer.evidence;
            endpoint.dispatch = vector_dispatch(producer.dispatch.as_deref());
            mount_graph.endpoints.push(endpoint);
        }
        let mut data_call = data_call_in(method, path, &file, &call.service);
        data_call.dispatch = vector_dispatch(call.dispatch.as_deref());
        mount_graph.data_calls.push(data_call);

        let (findings, _verified, edges) = analyzer.analyze_matches_with_mount_graph(&mount_graph);
        let drawn: BTreeSet<(String, String)> = edges
            .iter()
            .map(|edge| (edge.producer_repo.clone(), edge.producer_key.clone()))
            .collect();
        // Every winner is an edge, the caller's own route included
        // (carrick#1926), except the caller's own call-site twin (#379).
        let wanted: BTreeSet<(String, String)> = winners
            .iter()
            .map(|winner| &producers[winner["producer"].as_u64().expect("index") as usize])
            .filter(|producer| {
                producer.evidence == carrick_match::MatchEvidence::RouteDefinition
                    || producer.service != call.service
            })
            .map(|producer| {
                (
                    producer.service.clone(),
                    OperationKey::http(
                        producer.method.as_deref().unwrap_or_default(),
                        producer.path.clone().unwrap_or_default(),
                    )
                    .canonical(),
                )
            })
            .collect();
        assert_eq!(drawn, wanted, "{id}: edges; findings {findings:?}");
        let kinds = vector_kinds(&findings);
        match outcome {
            "matched" | "route_case_unknown" | "no_literal_agreement" => {
                assert!(kinds.is_empty(), "{id}: {outcome} reports {findings:?}")
            }
            "unknown_call_path" | "no_case_answers" => {
                assert_eq!(kinds, vec!["missing_endpoint"], "{id}: {findings:?}")
            }
            // No route under the call's method: missing, or a wrong verb on
            // a route declared at exactly this path.
            "no_route" => assert!(
                kinds == vec!["missing_endpoint"] || kinds == vec!["method_mismatch"],
                "{id}: {findings:?}"
            ),
            other => panic!("{id}: outcome {other}"),
        }
    }

    /// A vector row's key: GraphQL `<kind>|<field>`, socket event plus the
    /// serde direction, pub/sub topic.
    fn vector_key(protocol: &str, name: &str, direction: Option<&str>) -> OperationKey {
        use crate::operation::{GraphqlOperationKind, SocketDirection};
        match protocol {
            "graphql" => {
                let (kind, field) = name.split_once('|').expect("<kind>|<field>");
                let kind = match kind {
                    "query" => GraphqlOperationKind::Query,
                    "mutation" => GraphqlOperationKind::Mutation,
                    "subscription" => GraphqlOperationKind::Subscription,
                    other => panic!("graphql kind {other}"),
                };
                OperationKey::graphql(kind, field)
            }
            "socket" => OperationKey::socket(
                name,
                match direction.expect("socket direction") {
                    "client_to_server" => SocketDirection::ClientToServer,
                    "server_to_client" => SocketDirection::ServerToClient,
                    "unknown" => SocketDirection::Unknown,
                    other => panic!("socket direction {other}"),
                },
            ),
            "pubsub" => OperationKey::pubsub(name),
            other => panic!("protocol {other}"),
        }
    }

    fn check_exact_key_vector(
        id: &str,
        producers: &[carrick_match::Producer],
        call: &carrick_match::Call,
        outcome: &str,
        winners: &[serde_json::Value],
    ) {
        let row = |protocol: &str,
                   name: Option<&str>,
                   direction: Option<&str>,
                   service: &str,
                   file: String,
                   name_scope: Option<carrick_match::NameScope>| {
            let mut details = graphql_details(
                vector_key(protocol, name.expect("exact-key name"), direction),
                &file,
            );
            details.service_name = Some(service.to_string());
            details.name_scope = name_scope;
            details
        };
        let mut analyzer = Analyzer::new(Config::default());
        for (index, producer) in producers.iter().enumerate() {
            analyzer.endpoints.push(row(
                &producer.protocol,
                producer.name.as_deref(),
                producer.direction.as_deref(),
                &producer.service,
                format!("{}/src/server.ts:{}", producer.service, index + 1),
                producer.name_scope.clone(),
            ));
        }
        analyzer.calls.push(row(
            &call.protocol,
            call.name.as_deref(),
            call.direction.as_deref(),
            &call.service,
            format!("{}/src/client.ts:1", call.service),
            call.name_scope.clone(),
        ));
        let protocol = analyzer.calls[0].key.protocol();

        let (findings, _verified, edges) = analyzer.analyze_exact_key_matches(protocol);
        let drawn: BTreeSet<String> = edges
            .iter()
            .map(|edge| edge.producer_repo.clone())
            .collect();
        // GraphQL, socket and pub/sub draw no same-service edge (#397/#410);
        // the pair still keeps the call off the missing list.
        let wanted: BTreeSet<String> = winners
            .iter()
            .map(|winner| &producers[winner["producer"].as_u64().expect("index") as usize])
            .filter(|producer| producer.service != call.service)
            .map(|producer| producer.service.clone())
            .collect();
        assert_eq!(drawn, wanted, "{id}: edges; findings {findings:?}");
        let kinds = vector_kinds(&findings);
        match outcome {
            "matched" => assert!(kinds.is_empty(), "{id}: {findings:?}"),
            "no_route" => assert_eq!(kinds, vec!["missing_endpoint"], "{id}: {findings:?}"),
            other => panic!("{id}: outcome {other}"),
        }
    }
}
