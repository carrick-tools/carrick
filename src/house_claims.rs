//! House claims: kept answers about the service's own wrappers, applied
//! where the walk stopped (the model-built index plan, ticket W2).
//!
//! A later step asks one question per definition of the helper queue
//! ([`crate::claim_queue`]) and writes the answers to the file
//! `CARRICK_HOUSE_CLAIMS` names (`carrick.house-claims/1`). A scan that reads
//! it states rows from each answer at the call sites that wait on that
//! definition, and nowhere else.
//!
//! - **Fallback only.** A claim is read only at a waiting site: a call the
//!   walk saved as unread, with a labelled end, that the queue groups under
//!   the claimed definition ([`crate::claim_queue::waiting_sites`]). Every
//!   site the walk read keeps its rows byte for byte, and a scan without
//!   claims is the scan it was.
//! - **Valid.** A claim applies only when its definition's identity (file,
//!   name, occurrence and the sha256 of its lines) is the one this scan
//!   reads; else it is stale and applies nothing.
//! - **Stated, never a fact.** A row from a claim has source `model` and a
//!   `claim` mark naming the definition and how its base was read
//!   ([`ClaimMark`]), on the call row and on its graph row. Every reader of
//!   candidate-ness reads `model`; the reader-row fold skips a row with the
//!   mark, and the call-through pass never sees one ([`set_aside`]).
//! - **One request, one row.** Where the wrapper's own call states an op (its
//!   name needs no parameter), its callers are read but state it again
//!   nowhere, as a decided request is stated once.
//! - **The four apply rules** ([`crate::request_summary::house_apply`]): a
//!   quoted base is evaluated by the value resolver, never read as text; a
//!   method the code does not write is the sink's own label's default, else
//!   none; a name must evaluate to wire text; a slot that is not a
//!   parameter, a key, a type argument or a quote found in source refuses
//!   its op.
//! - **Shadowed.** A row at a place and side where a row of the same
//!   operation already stands is dropped and counted
//!   (`claim_rows_shadowed`); another operation there stands beside it.
//!
//! The kept answers go on the blob as `house_claims` (no `path`, no `steps`,
//! at most [`MAX_PER_SERVICE`]), so a later run reads what it applied.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::claim_queue::Definition;
use crate::request_summary::Stop;

/// The file a scan reads every service's kept answers from.
pub const HOUSE_CLAIMS_ENV: &str = "CARRICK_HOUSE_CLAIMS";

/// The version that file states.
pub const VERSION: &str = "carrick.house-claims/1";

/// The most kept answers one service's blob carries.
pub const MAX_PER_SERVICE: usize = 1000;

/// The method answer the question asks for a default the code does not
/// write.
pub const DEFAULT_NOT_WRITTEN: &str = "default, not written";

/// The file `CARRICK_HOUSE_CLAIMS` names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClaimsFile {
    pub version: String,
    #[serde(default)]
    pub claims: Vec<HouseClaim>,
}

/// One kept answer, or the status of a definition no answer is kept for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HouseClaim {
    /// The service id the queue entry carried (its service name, else the
    /// repository's). In the file only; a blob's claims are its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    pub definition: Definition,
    pub status: Status,
    /// With `failed_check`, the check; with `cannot_tell` or `none`, the
    /// answer's reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The answer, with `answered`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
}

/// Where a queue entry stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// The answer passed the runner's checks and states ops.
    Answered,
    /// The answer says a call sends and serves nothing.
    None,
    CannotTell,
    FailedCheck,
    OverBudget,
    Pending,
    /// The definition changed since the answer was kept.
    Stale,
}

/// The helper question's answer, as the runner keeps it: no `path`, no
/// `steps`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub wire: String,
    #[serde(default)]
    pub ops: Vec<Op>,
}

/// One op the answer states.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Op {
    /// `request`, `send`, `receive` or `execute`.
    pub op: String,
    /// `http`, `graphql`, `rpc`, `socket` or `message`.
    pub protocol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sink: Option<Quote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<Slot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<Slot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Slot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Slot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returns: Option<Slot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<Slot>,
}

/// Source text the answer points at: the text, the file it is in (the
/// definition's when absent), which occurrence there (1-based), and the
/// function that holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub quote: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_function: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// A slot: a parameter (or one key of it), a type argument, a quote of
/// source, or a list of pieces of those. Anything else (a typed value, a
/// bare string piece) is kept as written and refused when applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Slot {
    Pieces {
        pieces: Vec<Slot>,
    },
    Param(ParamSlot),
    Quote(Quote),
    TypeArgument {
        type_argument: u32,
    },
    /// Only a default: the method the code does not write.
    Default {
        default: String,
    },
    Other(serde_json::Value),
}

/// A parameter slot, by the name the definition gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamSlot {
    pub param: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

impl Slot {
    /// The default the slot states, when it states one.
    pub fn default_text(&self) -> Option<&str> {
        match self {
            Slot::Param(param) => param.default.as_deref(),
            Slot::Quote(quote) => quote.default.as_deref(),
            Slot::Default { default } => Some(default),
            _ => None,
        }
    }
}

/// How a claim row's base was read (rule (a), R11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseRead {
    /// The name opens with text the source writes (a literal origin, or
    /// one a constant holds).
    Literal,
    /// The name opens with an environment read.
    Env,
    /// The name is a path: no base is stated.
    Relative,
    /// The name opens with a value the resolver read as an expression and
    /// not as a value (a field, a parameter of the enclosing code, a config
    /// property that reads no environment variable): the kind
    /// [`crate::call_base::CallBaseKind::Injected`] gives any other row.
    Injected,
    /// Nothing read the base (a slot the caller leaves out, or text with no
    /// scheme, host or leading slash): the row pairs with nothing. Also
    /// what a base word this build does not know reads as (fail closed).
    #[serde(other)]
    Unresolved,
}

/// May this row pair with a producer? The one answerer every pairing site
/// reads (model-built index A9): a row without a claim always may; a claim
/// row may only when its base is one the scanner states for a pairable row
/// (`literal`, `env`, `relative`, `injected`). An unresolved row is stored and shown,
/// and pairs with nothing, as an external call does.
///
/// The same rule as the cloud's `rowMayPair`
/// (`carrick-cloud/lambdas/mcp-server/src/utils/resolution-source.ts`): keep
/// the two in step.
pub fn row_may_pair(claim: Option<&ClaimMark>) -> bool {
    match claim {
        None => true,
        Some(mark) => matches!(
            mark.base,
            BaseRead::Literal | BaseRead::Env | BaseRead::Relative | BaseRead::Injected
        ),
    }
}

/// The mark on a row a claim states (`claim`, on the call row and its graph
/// row).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ClaimMark {
    /// The wrapper the row was read from, by the identity the queue and the
    /// claim name it with (file, name, occurrence, line, sha256).
    pub definition: Definition,
    pub base: BaseRead,
}

/// Every service's answers from the file `CARRICK_HOUSE_CLAIMS` names, read
/// once. `None` when no file is named, or it cannot be read or is of another
/// version (the reason is logged once): each service then reads what its
/// stored index kept ([`input`]).
pub fn loaded() -> Option<&'static [HouseClaim]> {
    static LOADED: OnceLock<Option<Vec<HouseClaim>>> = OnceLock::new();
    LOADED
        .get_or_init(|| {
            let path = std::env::var(HOUSE_CLAIMS_ENV).ok()?;
            match read(std::path::Path::new(&path)) {
                Ok(claims) => Some(claims),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "house claims: the claims file was not read; using the stored answers"
                    );
                    None
                }
            }
        })
        .as_deref()
}

/// The claims one service reads: the answers file's, those for `service_id`
/// or naming no service, when one is given; else every claim `stored` (the
/// service's previous generation: main's copy on a pull request, the hosted
/// copy in local mode, the last index on a push) kept, whatever package the
/// wrapper is in. A kept claim is the blob's own service's.
pub fn input(
    service_id: &str,
    stored: Option<&crate::cloud_storage::CloudRepoData>,
) -> Vec<HouseClaim> {
    match loaded() {
        Some(file) => of_service(file, Some(service_id))
            .into_values()
            .cloned()
            .collect(),
        None => stored
            .and_then(|stored| stored.house_claims.as_ref())
            .map(|kept| kept.claims.clone())
            .unwrap_or_default(),
    }
}

/// True when an answers file is given and the claims it holds for
/// `stored`'s service are not the ones `stored` kept (R23): the service must
/// be analysed, not carried, or the new answers are dropped. False with no
/// file, so every other run carries as before.
pub fn file_answers_differ(stored: &crate::cloud_storage::CloudRepoData) -> bool {
    loaded().is_some_and(|file| answers_differ(file, stored))
}

/// Whether the claims `file` holds for `stored`'s service differ from the
/// ones `stored` kept, compared as [`digest`] reads them.
pub fn answers_differ(file: &[HouseClaim], stored: &crate::cloud_storage::CloudRepoData) -> bool {
    let id = crate::claim_queue::service_id(stored);
    let from_file = ClaimsFile {
        version: VERSION.to_string(),
        claims: of_service(file, Some(&id))
            .into_values()
            .map(|claim| HouseClaim {
                service: None,
                ..claim.clone()
            })
            .collect(),
    };
    digest(Some(&from_file)) != digest(stored.house_claims.as_ref())
}

/// Main's copy of each service, held back from a pull request's delta where
/// a wrapper changed: the rows a claim stated in main's copy, whose claim
/// main kept and this run (`head`, the same service at the pull request's
/// head) did not keep at the same identity, leave main's copy, so the delta
/// reads no removed call and no lost pairing from a wrapper the pull request
/// edited. Those rows are read again on merge. Returns how many rows it held
/// back.
pub fn hold_back_changed(
    main: &mut [crate::cloud_storage::CloudRepoData],
    head: &[crate::cloud_storage::CloudRepoData],
) -> usize {
    let kept =
        |data: &crate::cloud_storage::CloudRepoData| -> std::collections::BTreeSet<Definition> {
            data.house_claims
                .iter()
                .flat_map(|file| file.claims.iter().map(|claim| claim.definition.clone()))
                .collect()
        };
    let mut held = 0;
    for base in main.iter_mut() {
        let id = crate::claim_queue::service_id(base);
        let at_head = head
            .iter()
            .find(|data| crate::claim_queue::service_id(data) == id)
            .map(kept)
            .unwrap_or_default();
        let changed: std::collections::BTreeSet<Definition> =
            kept(base).difference(&at_head).cloned().collect();
        if changed.is_empty() {
            continue;
        }
        let gone = |mark: &Option<ClaimMark>| {
            mark.as_ref()
                .is_some_and(|mark| changed.contains(&mark.definition))
        };
        let before = base.calls.len() + base.endpoints.len();
        base.calls.retain(|row| !gone(&row.claim));
        base.endpoints.retain(|row| !gone(&row.claim));
        held += before - base.calls.len() - base.endpoints.len();
        if let Some(graph) = base.mount_graph.as_mut() {
            graph.data_calls.retain(|call| !gone(&call.claim));
        }
    }
    held
}

/// The claims of `path`, a `carrick.house-claims/1` file.
pub fn read(path: &std::path::Path) -> Result<Vec<HouseClaim>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: ClaimsFile = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if file.version != VERSION {
        return Err(format!("version {} is not {VERSION}", file.version));
    }
    Ok(file.claims)
}

/// Claims by definition file, name and occurrence.
pub type ClaimsBy<'a> = BTreeMap<(String, String, u32), &'a HouseClaim>;

/// The claims of the service `id` (a claim with no service is every
/// service's; no `id`, every claim), by definition file, name and
/// occurrence. The id is the one the queue file names a service by
/// ([`crate::claim_queue::service_id`]).
pub fn of_service<'a>(claims: &'a [HouseClaim], id: Option<&str>) -> ClaimsBy<'a> {
    claims
        .iter()
        .filter(|claim| {
            claim
                .service
                .as_deref()
                .zip(id)
                .is_none_or(|(service, id)| service == id)
        })
        .map(|claim| {
            (
                (
                    claim.definition.file.clone(),
                    claim.definition.name.clone(),
                    claim.definition.occurrence,
                ),
                claim,
            )
        })
        .collect()
}

/// What applying a service's claims did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// The waiting sites a claim stated a row at (or whose every row was
    /// already stated there): no longer unread.
    pub sites: std::collections::BTreeSet<crate::claim_queue::At>,
    pub rows: usize,
    /// Rows dropped because a row of the same operation already stood at
    /// their place and side.
    pub shadowed: usize,
    /// Waiting sites whose claim's definition changed since it was kept.
    pub stale: usize,
    /// Ops that applied no row, by check.
    pub refused: BTreeMap<&'static str, usize>,
    /// Claim rows stated at a place and side where a per-file reader row
    /// (no claim mark) of another operation already stands: counted only,
    /// until a measured rule says which stands.
    pub beside_reader: usize,
    /// Rows not stated at a caller because a call inside the wrapper (or
    /// down a chain of claimed wrappers) states the same operation.
    pub stated_inside: usize,
    /// Per claimed definition (file, name): rows stated, and ops withheld
    /// by cause, for the per-claim log line.
    pub by_claim: ClaimOutcomes,
    /// The waiting sites whose wrapper's question has a status and no
    /// applied answer, with the stop word that says so.
    pub words: BTreeMap<crate::claim_queue::At, Stop>,
}

/// The reason a `none` answer gives when the wrapper passes none of its
/// parameters into the request's name (R26): every caller sends one fixed
/// request, whose name is written inside a function the call reaches.
pub const NAME_FIXED_INSIDE: &str = "name_fixed_inside";

/// The stop word a question's status puts on the sites that wait on it;
/// none for an answer, which states rows. A `none` reason this build does
/// not know reads as the plain `none` word.
pub fn status_word(claim: &HouseClaim) -> Option<Stop> {
    match claim.status {
        Status::Answered => None,
        Status::None if claim.reason.as_deref() == Some(NAME_FIXED_INSIDE) => {
            Some(Stop::QuestionNameFixedInside)
        }
        Status::None => Some(Stop::QuestionNone),
        Status::CannotTell => Some(Stop::QuestionCannotTell),
        Status::FailedCheck => Some(Stop::QuestionFailedCheck),
        Status::OverBudget => Some(Stop::QuestionOverBudget),
        Status::Pending => Some(Stop::QuestionPending),
        Status::Stale => Some(Stop::QuestionStale),
    }
}

/// Per claimed definition (file, name): rows stated, and ops withheld by
/// cause.
pub type ClaimOutcomes = BTreeMap<(String, String), (usize, BTreeMap<&'static str, usize>)>;

/// State the rows `house` holds at each site of `waiting` (each waiting
/// site and the definition it waits on, [`crate::claim_queue::waiting_sites`])
/// whose claim in `claims` is valid: its definition reads as this scan
/// reads it (file, name, occurrence and the sha256 of its lines). `make`
/// builds a row as the index builds a protocol row of that side.
pub fn apply(
    data: &mut crate::cloud_storage::CloudRepoData,
    waiting: &BTreeMap<crate::claim_queue::At, Definition>,
    house: &crate::request_summary::house_apply::SiteClaims,
    claims: &ClaimsBy<'_>,
    root: &std::path::Path,
    in_pr: bool,
    make: impl Fn(
        crate::operation::OperationKey,
        &std::path::Path,
        u32,
        crate::site_rows::RowSide,
    ) -> crate::analyzer::ApiEndpointDetails,
) -> Applied {
    use crate::agents::file_analyzer_agent::ResolutionSource;
    use crate::operation::OperationKey;
    use crate::site_rows::RowSide;
    let mut out = Applied::default();
    // Each waiting site with a valid claim: its site claim. A claim whose
    // definition changed is stale and states nothing.
    let mut valid: Vec<(
        &crate::claim_queue::At,
        &crate::request_summary::house_apply::SiteClaim,
    )> = Vec::new();
    for (at, definition) in waiting {
        let Some(claim) = claims.get(&(
            definition.file.clone(),
            definition.name.clone(),
            definition.occurrence,
        )) else {
            continue;
        };
        // A site whose wrapper's question has a status and no applied
        // answer says so: the walk's own word stays as the second one.
        if claim.definition.sha256 != definition.sha256 {
            out.stale += 1;
            out.words.insert(
                at.clone(),
                if in_pr {
                    Stop::QuestionChangedInPr
                } else {
                    Stop::QuestionStale
                },
            );
            continue;
        }
        if let Some(word) = status_word(claim) {
            out.words.insert(at.clone(), word);
            continue;
        }
        let Some(site) = house.get(at) else {
            continue;
        };
        if site.definition != (definition.file.clone(), definition.name.clone()) {
            continue;
        }
        valid.push((at, site));
    }
    // One request, one row: an operation a call inside a definition states
    // (the wrapper's own call, or a call to another claimed wrapper down a
    // chain) is stated there, and the callers of that definition state it
    // again nowhere; they are read all the same.
    let inside: std::collections::HashSet<(&(String, String), &OperationKey)> = valid
        .iter()
        .filter_map(|(_, site)| Some((site.holder.as_ref()?, site)))
        .flat_map(|(holder, site)| {
            site.outcomes
                .iter()
                .flatten()
                .map(move |row| (holder, &row.key))
        })
        .collect();
    for (at, site) in valid {
        let mut stated_here = false;
        for outcome in &site.outcomes {
            let row = match outcome {
                Ok(row) => row,
                Err(refused) => {
                    *out.refused.entry(refused.as_str()).or_default() += 1;
                    *out.by_claim
                        .entry(site.definition.clone())
                        .or_default()
                        .1
                        .entry(refused.as_str())
                        .or_default() += 1;
                    continue;
                }
            };
            stated_here = true;
            if site.caller && inside.contains(&(&site.definition, &row.key)) {
                out.stated_inside += 1;
                continue;
            }
            let rows = match row.side {
                RowSide::Call => &mut data.calls,
                RowSide::Endpoint => &mut data.endpoints,
            };
            let here = |existing: &crate::analyzer::ApiEndpointDetails| {
                crate::site_rows::place(root, existing)
                    .is_some_and(|(file, line)| file == at.0 && line == site.line)
            };
            if rows
                .iter()
                .any(|existing| existing.key == row.key && here(existing))
            {
                out.shadowed += 1;
                continue;
            }
            if rows.iter().any(|existing| {
                existing.claim.is_none()
                    && existing.resolution_source == Some(ResolutionSource::Model)
                    && here(existing)
            }) {
                out.beside_reader += 1;
            }
            let mut stated = make(
                row.key.clone(),
                std::path::Path::new(&at.0),
                site.line,
                row.side,
            );
            stated.resolution_source = Some(ResolutionSource::Model);
            stated.name_scope = row.name_scope.clone();
            stated.claim = Some(row.mark.clone());
            rows.push(stated);
            out.rows += 1;
            out.by_claim.entry(site.definition.clone()).or_default().0 += 1;
            // An HTTP call joins the graph too: the cross-service pass and
            // the cloud read the graph's HTTP rows.
            if let (RowSide::Call, OperationKey::Http { method, path }) = (row.side, &row.key)
                && let Some(graph) = data.mount_graph.as_mut()
            {
                let normalizer = crate::url_normalizer::UrlNormalizer::default();
                let host = normalizer.absolute_host(path);
                graph.data_calls.push(crate::mount_graph::DataFetchingCall {
                    method: method.clone(),
                    target_url: path.clone(),
                    canonical_path: path.clone(),
                    client: String::new(),
                    file_location: format!("{}:{}", at.0, site.line),
                    call_kind: None,
                    repo_name: None,
                    service_name: None,
                    base: if host.is_some() {
                        None
                    } else {
                        row.base.clone()
                    },
                    host,
                    line: Some(site.line),
                    consumers_not_resolved: None,
                    resolution_source: Some(ResolutionSource::Model),
                    dispatch: None,
                    role: None,
                    reaches_request: None,
                    library_semantics: Vec::new(),
                    own_route: crate::call_through::serves_own_route(graph, method, path),
                    static_asset: None,
                    procedure: None,
                    claim: Some(row.mark.clone()),
                });
            }
        }
        if stated_here {
            out.sites.insert(at.clone());
        }
    }
    out
}

/// The rows a claim stated in one service, taken out of its blob while a
/// pass built for the per-file reader's rows runs ([`set_aside`]).
#[derive(Debug, Default)]
pub struct SetAside {
    calls: Vec<crate::analyzer::ApiEndpointDetails>,
    endpoints: Vec<crate::analyzer::ApiEndpointDetails>,
    graph: Vec<crate::mount_graph::DataFetchingCall>,
}

/// Take every row a claim stated out of `data`, with its graph row, so a
/// pass that reads `model` rows as the per-file reader's (the call-through
/// pass) never reads one; [`restore`] puts them back as they were. Read by
/// the mark on each row, whatever else the blob holds: a carried service, a
/// changed-only scan and a run without the claims file all hold claim rows
/// from an earlier generation.
pub fn set_aside(data: &mut crate::cloud_storage::CloudRepoData) -> SetAside {
    let mut out = SetAside::default();
    let (claimed, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut data.calls)
        .into_iter()
        .partition(|row| row.claim.is_some());
    data.calls = kept;
    out.calls = claimed;
    let (claimed, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut data.endpoints)
        .into_iter()
        .partition(|row| row.claim.is_some());
    data.endpoints = kept;
    out.endpoints = claimed;
    if let Some(graph) = data.mount_graph.as_mut() {
        let (claimed, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut graph.data_calls)
            .into_iter()
            .partition(|call| call.claim.is_some());
        graph.data_calls = kept;
        out.graph = claimed;
    }
    out
}

/// Put back what [`set_aside`] took out of `data`.
pub fn restore(data: &mut crate::cloud_storage::CloudRepoData, aside: SetAside) {
    data.calls.extend(aside.calls);
    data.endpoints.extend(aside.endpoints);
    if let Some(graph) = data.mount_graph.as_mut() {
        graph.data_calls.extend(aside.graph);
    }
}

/// The claims a service keeps, and how many the cap left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kept {
    /// `None` when none is kept.
    pub file: Option<ClaimsFile>,
    /// Valid claims past [`MAX_PER_SERVICE`], not kept.
    pub not_kept: usize,
    /// Claims whose definition changed (or is gone), not kept.
    pub stale: usize,
}

/// The claims a service keeps on its blob: every claim of every status
/// whose definition this scan reads as the claim names it (`current` gives
/// the definition's identity now, by file, name and occurrence; a `none`
/// or `cannot_tell` answer is kept until the code changes), under their
/// version tag, with no service id (a kept claim is the blob's own
/// service's), at most [`MAX_PER_SERVICE`] by definition. A stale claim is
/// not kept, so it is asked again.
pub fn kept(claims: &ClaimsBy<'_>, current: impl Fn(&Definition) -> Option<Definition>) -> Kept {
    let mut out = Kept::default();
    let mut kept: Vec<HouseClaim> = Vec::new();
    for claim in claims.values() {
        if current(&claim.definition).is_none_or(|now| now.sha256 != claim.definition.sha256) {
            out.stale += 1;
            continue;
        }
        if kept.len() == MAX_PER_SERVICE {
            out.not_kept += 1;
            continue;
        }
        kept.push(HouseClaim {
            service: None,
            ..(*claim).clone()
        });
    }
    out.file = (!kept.is_empty()).then(|| ClaimsFile {
        version: VERSION.to_string(),
        claims: kept,
    });
    out
}

/// The sha256 of exactly the claims a service keeps ([`kept`]), for its
/// cache key (R23, the second half of W2 wires it): `None` when it keeps
/// none, so a scan without claims keys as before.
pub fn digest(kept: Option<&ClaimsFile>) -> Option<String> {
    use sha2::{Digest, Sha256};
    let kept = kept.filter(|file| !file.claims.is_empty())?;
    let mut hasher = Sha256::new();
    for claim in &kept.claims {
        hasher.update(serde_json::to_vec(claim).unwrap_or_default());
        hasher.update(b"\n");
    }
    Some(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file shape a questions run writes: a slot is a parameter (or a
    /// key of one), a quote, a type argument, pieces, or a bare default;
    /// anything else (a typed value, a bare text piece) is kept as written,
    /// for the apply step to refuse. `path` and `steps` are not kept.
    #[test]
    fn a_claims_file_reads_each_slot_form_and_keeps_no_path() {
        let file: ClaimsFile = serde_json::from_value(serde_json::json!({
            "version": VERSION,
            "claims": [{
                "service": "api",
                "definition": {"file": "src/a.ts", "name": "A.post", "occurrence": 1, "line": 3, "sha256": "ab"},
                "status": "answered",
                "answer": {
                    "wire": "sends",
                    "ops": [{
                        "op": "request",
                        "protocol": "http",
                        "sink": {"quote": "fetch(url, init)", "occurrence": 1, "in_function": "post"},
                        "name": {"pieces": [{"quote": "BASE", "file": "src/c.ts"}, {"param": "path"}, "/x", {"literal": "y"}]},
                        "method": {"param": "init", "key": "method", "default": "default, not written"},
                        "base": null,
                        "payload": {"type_argument": 0},
                        "returns": {"quote": "schema", "literal": "z"},
                        "path": [{"from": "param url", "move": "argument_of"}]
                    }],
                    "steps": []
                }
            }]
        }))
        .unwrap();
        let op = &file.claims[0].answer.as_ref().unwrap().ops[0];
        let Some(Slot::Pieces { pieces }) = &op.name else {
            panic!("{op:?}")
        };
        assert!(matches!(pieces[0], Slot::Quote(_)));
        assert!(matches!(pieces[1], Slot::Param(_)));
        assert!(matches!(pieces[2], Slot::Other(_)));
        assert!(matches!(pieces[3], Slot::Other(_)));
        assert_eq!(
            op.method.as_ref().and_then(Slot::default_text),
            Some(DEFAULT_NOT_WRITTEN)
        );
        assert!(matches!(
            op.payload,
            Some(Slot::TypeArgument { type_argument: 0 })
        ));
        assert!(matches!(op.returns, Some(Slot::Other(_))));
        let written = serde_json::to_value(&file).unwrap();
        assert!(
            written["claims"][0]["answer"]["ops"][0]
                .get("path")
                .is_none()
        );
        assert!(written["claims"][0]["answer"].get("steps").is_none());
        let by = of_service(&file.claims, Some("api"));
        assert_eq!(by.len(), 1);
        assert!(of_service(&file.claims, Some("web")).is_empty());
        assert_eq!(of_service(&file.claims, None).len(), 1);
        let held = kept(&by, |definition| Some(definition.clone()));
        let file = held.file.unwrap();
        assert_eq!(file.version, VERSION);
        assert_eq!(file.claims[0].service, None);
        assert!(digest(Some(&file)).is_some());
        assert_eq!(digest(None), None);
        // A claim whose definition reads otherwise now is stale: not kept.
        let changed = kept(&by, |definition| {
            Some(Definition {
                sha256: "changed".to_string(),
                ..definition.clone()
            })
        });
        assert_eq!((changed.file, changed.stale), (None, 1));
    }

    fn definition(occurrence: u32) -> Definition {
        Definition {
            file: "src/a.ts".to_string(),
            name: "A.post".to_string(),
            occurrence,
            line: occurrence * 10,
            sha256: format!("{occurrence}"),
        }
    }

    fn blob() -> crate::cloud_storage::CloudRepoData {
        serde_json::from_value(serde_json::json!({
            "repo_name": "r",
            "endpoints": [], "calls": [], "mounts": [], "apps": {},
            "imported_handlers": [], "function_definitions": {},
            "config_json": null, "package_json": null, "packages": null,
            "last_updated": "2026-11-13T00:00:00Z", "commit_hash": "abc"
        }))
        .unwrap()
    }

    fn claim_of(definition: Definition) -> HouseClaim {
        HouseClaim {
            service: None,
            definition,
            status: Status::None,
            reason: None,
            answer: None,
        }
    }

    fn kept_file(claims: Vec<HouseClaim>) -> Option<ClaimsFile> {
        Some(ClaimsFile {
            version: VERSION.to_string(),
            claims,
        })
    }

    /// Plan test 10, the delta's side: main's rows of a wrapper whose claim
    /// main kept and the pull request's head did not (it edited the wrapper)
    /// leave main's copy, so the delta reads no removed call or lost pairing
    /// from them. A wrapper both keep, and every row no claim stated, stay.
    #[test]
    fn main_rows_of_a_wrapper_the_pr_changed_are_held_back() {
        let row = |occurrence| crate::analyzer::ApiEndpointDetails {
            claim: Some(ClaimMark {
                definition: definition(occurrence),
                base: BaseRead::Literal,
            }),
            ..Default::default()
        };
        let mut main = blob();
        main.house_claims = kept_file(vec![claim_of(definition(1)), claim_of(definition(2))]);
        main.calls = vec![
            row(1),
            row(2),
            crate::analyzer::ApiEndpointDetails::default(),
        ];
        let mut head = blob();
        head.house_claims = kept_file(vec![claim_of(definition(2))]);
        let mut mains = vec![main];
        assert_eq!(hold_back_changed(&mut mains, &[head]), 1);
        let left: Vec<Option<u32>> = mains[0]
            .calls
            .iter()
            .map(|row| row.claim.as_ref().map(|mark| mark.definition.occurrence))
            .collect();
        assert_eq!(left, vec![Some(2), None]);
    }

    /// R23: an answers file whose claims for the service are the ones the
    /// stored index kept changes nothing; any other answer does.
    #[test]
    fn answers_differ_from_the_kept_ones_only_when_they_do() {
        let mut stored = blob();
        stored.house_claims = kept_file(vec![claim_of(definition(1))]);
        let mut same = claim_of(definition(1));
        same.service = Some("r".to_string());
        assert!(!answers_differ(&[same.clone()], &stored));
        let mut other = same.clone();
        other.status = Status::CannotTell;
        assert!(answers_differ(&[other], &stored));
        // Another service's answers are not this one's.
        let mut elsewhere = same;
        elsewhere.service = Some("elsewhere".to_string());
        assert!(answers_differ(&[elsewhere], &stored));
    }

    /// A waiting site's wrapper question with a status puts that status's
    /// word on the site; a stale claim says the wrapper changed, on a pull
    /// request as "changed in this PR".
    #[test]
    fn a_question_status_is_the_word_on_its_waiting_sites() {
        let at = |start: u32| ("src/a.ts".to_string(), start, start + 5);
        let mut stale = claim_of(definition(1));
        stale.definition.sha256 = "old".to_string();
        let mut pending = claim_of(Definition {
            name: "B.send".to_string(),
            ..definition(1)
        });
        pending.status = Status::Pending;
        let claims = vec![stale, pending];
        let by = of_service(&claims, None);
        let waiting = BTreeMap::from([
            (at(10), definition(1)),
            (
                at(20),
                Definition {
                    name: "B.send".to_string(),
                    ..definition(1)
                },
            ),
        ]);
        let words = |in_pr| {
            let mut data = blob();
            apply(
                &mut data,
                &waiting,
                &Default::default(),
                &by,
                std::path::Path::new("/repo"),
                in_pr,
                |_, _, _, _| crate::analyzer::ApiEndpointDetails::default(),
            )
            .words
        };
        assert_eq!(
            words(false),
            BTreeMap::from([
                (at(10), Stop::QuestionStale),
                (at(20), Stop::QuestionPending)
            ])
        );
        assert_eq!(words(true)[&at(10)], Stop::QuestionChangedInPr);
    }

    /// A `none` answer whose reason is `name_fixed_inside` (R26) has its own
    /// word; any other reason, one this build does not know included, is the
    /// plain `none` word.
    #[test]
    fn a_none_answer_reads_its_reason_and_falls_back_to_none() {
        let none = |reason: Option<&str>| HouseClaim {
            reason: reason.map(str::to_string),
            ..claim_of(definition(1))
        };
        assert_eq!(
            status_word(&none(Some(NAME_FIXED_INSIDE))),
            Some(Stop::QuestionNameFixedInside)
        );
        assert_eq!(
            status_word(&none(Some("in_process"))),
            Some(Stop::QuestionNone)
        );
        assert_eq!(
            status_word(&none(Some("a_later_reason"))),
            Some(Stop::QuestionNone)
        );
        assert_eq!(status_word(&none(None)), Some(Stop::QuestionNone));
    }

    /// Two definitions of one name in one file are two claims.
    #[test]
    fn claims_are_keyed_by_occurrence_too() {
        let claim = |occurrence| HouseClaim {
            service: None,
            definition: definition(occurrence),
            status: Status::None,
            reason: None,
            answer: None,
        };
        let claims = vec![claim(1), claim(2)];
        assert_eq!(of_service(&claims, None).len(), 2);
    }

    /// A row with a claim mark is set aside from the call-through pass
    /// whatever else the blob holds: a carried service, a changed-only scan
    /// and a run without the claims file all keep claim rows from it.
    #[test]
    fn claim_rows_are_set_aside_on_any_blob() {
        let mut data = blob();
        assert!(data.house_claims.is_none());
        data.calls.push(crate::analyzer::ApiEndpointDetails {
            claim: Some(ClaimMark {
                definition: definition(1),
                base: BaseRead::Relative,
            }),
            ..Default::default()
        });
        data.calls
            .push(crate::analyzer::ApiEndpointDetails::default());
        let aside = set_aside(&mut data);
        assert_eq!(data.calls.len(), 1);
        assert!(data.calls[0].claim.is_none());
        restore(&mut data, aside);
        assert_eq!(data.calls.len(), 2);
    }

    /// A file of another version is not read.
    #[test]
    fn a_claims_file_of_another_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claims.json");
        std::fs::write(
            &path,
            r#"{"version": "carrick.house-claims/0", "claims": []}"#,
        )
        .unwrap();
        assert!(read(&path).unwrap_err().contains("is not"));
    }

    /// The base words round-trip, and one this build does not know reads as
    /// `unresolved` (fail closed): an older blob never pairs on a word it
    /// cannot read. Only `injected` and the three stated kinds may pair.
    #[test]
    fn a_base_word_reads_and_an_unknown_one_fails_closed() {
        let read =
            |word: &str| -> BaseRead { serde_json::from_str(&format!("\"{word}\"")).unwrap() };
        assert_eq!(read("injected"), BaseRead::Injected);
        assert_eq!(
            serde_json::to_string(&BaseRead::Injected).unwrap(),
            "\"injected\""
        );
        assert_eq!(read("a_word_from_a_later_build"), BaseRead::Unresolved);
        let may_pair = |base| {
            row_may_pair(Some(&ClaimMark {
                definition: crate::claim_queue::Definition {
                    file: "a.ts".to_string(),
                    name: "a".to_string(),
                    occurrence: 1,
                    line: 1,
                    sha256: String::new(),
                },
                base,
            }))
        };
        assert!(may_pair(BaseRead::Injected));
        assert!(!may_pair(BaseRead::Unresolved));
    }
}
