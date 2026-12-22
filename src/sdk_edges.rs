//! The SDK-mediated consumer edge: consumer → package → member → producer.
//!
//! A consumer that calls a service through its published client writes no
//! route, so the HTTP matcher has nothing to match. The three facts that
//! bridge the gap are already computed elsewhere and this module joins them:
//!
//! 1. the consumer's [`crate::external_call_candidates::CallMechanism::Sdk`]
//!    row, which names the package, the export the receiver came from, and the
//!    callee as written;
//! 2. the SDK repo's [`crate::sdk_surface`], which maps that export and member
//!    chain to the source span implementing it;
//! 3. the [`crate::analyzer::CrossRepoMatch`] the SDK repo's OWN outbound call
//!    inside that span — or inside one of the member's delegate spans, for a
//!    client that layers its transport below the published method — already
//!    formed with the producer endpoint.
//!
//! Nothing new is matched here. Step 3 reads the edges the cross-repo analyzer
//! produced this run — it merges every repo's calls and endpoints into one
//! analyzer, so a peer SDK repo's calls are matched against producers exactly
//! like the current repo's are — and the result is a relationship of its own,
//! never folded back into `endpoints`/`calls`.
//!
//! # The type verdict (#525)
//!
//! An edge's `type_compatible` is the verdict for the SDK→producer pair, not
//! for a comparison this run performs. Cross-repo type checking only evaluates
//! pairs where a CURRENT service is the consumer, and in the consumer's run the
//! SDK repo is a peer — so the `CrossRepoMatch` its call formed carries no
//! verdict. Two sources are read, in order:
//!
//! 1. the verdict overlaid on the match this run (present only when the SDK
//!    repo is itself one of the current services);
//! 2. the verdict the SDK repo's OWN scan persisted on its blob
//!    ([`CompatVerdict`]), looked up by the four canonical fields of that same
//!    match: `(producer_repo, producer_key, consumer_repo, consumer_key)`.
//!
//! `sdk_location` is what selects WHICH match — the member's span is what the
//! SDK's own call site has to fall inside — but it is not part of the lookup
//! key, because `attach_compat_verdicts` stores one verdict per canonical pair
//! and no location. Two members whose calls collapse onto the same canonical
//! producer/consumer pair therefore share one verdict (incompatible-wins, as
//! stored).
//!
//! Neither source is a fresh comparison against the producer as it stands
//! today: a stored verdict was computed when the SDK repo last scanned, and
//! nothing in [`CompatVerdict`] records which producer revision it judged. A
//! producer that changed since then is not re-judged here (#530).
//! Absent both sources the edge stays `None` — "no verdict stored", never
//! "compatible" (#324).
//!
//! # Where it stops
//!
//! Each dead end is recorded as an [`SdkUnresolved`] reason rather than
//! dropped:
//!
//! - `no_sdk_repo_in_project` — no scanned repo declares that package name, or
//!   several do (which one publishes it is then a guess).
//! - `receiver_unresolved` — the receiver is a namespace import, so there is no
//!   export to anchor the chain to. An accessor call INSIDE the chain is not
//!   this case: `client.transfers().send` names the member the surface
//!   walks as `transfers.send`, and whether it exists is
//!   `member_not_found`'s answer.
//! - `member_not_found` — the SDK repo publishes no such member UNDER THE
//!   SPECIFIER THIS CALL IMPORTED, and for a peer scanned before `sdk_surface`
//!   existed. A subpath import (`pkg/edge`) is resolved when the surface says
//!   that subpath reaches the module the member was walked from
//!   ([`crate::sdk_surface::SdkMember::subpaths`]) and declined otherwise: the
//!   two names are one module only when the package's own manifest says so,
//!   and a peer scanned before subpaths were recorded says it of the root
//!   alone.
//! - `no_matching_producer` — the member's span contains no outbound call that
//!   matched a producer. Two structural causes are worth naming, because
//!   each is a real shape rather than a bug here. A vendor client whose
//!   hardcoded host the project does not declare internal is classified
//!   external at extraction, so it never matches. And
//!   `MountGraph::merge_from_repos` dedupes data calls on
//!   `method:target_url:file_location` without repo identity, so two repos
//!   whose relative paths, method and target all coincide collapse to one
//!   merged call and the second repo's consumer attribution is lost.
//!
//! `export { default as Ledger } from './client'` with no `export default`
//! publishes under the name `Ledger`, not `default` — deliberately, because
//! that is what the consumer's `import_symbol` carries for a named import of
//! it. A default import of such a package carries `default` and correctly
//! finds no member.

use crate::analyzer::{CrossRepoMatch, PairDirections};
use crate::cloud_storage::{CloudRepoData, CompatVerdict, SdkEdge, SdkUnresolved};
use crate::external_call_candidates::{CallMechanism, ExternalCallCandidate};
use crate::findings::Finding;
use crate::sdk_surface::SdkMember;
use crate::type_manifest::parse_file_location;
use std::collections::BTreeMap;
use tracing::debug;

const NO_SDK_REPO: &str = "no_sdk_repo_in_project";
const MEMBER_NOT_FOUND: &str = "member_not_found";
const RECEIVER_UNRESOLVED: &str = "receiver_unresolved";
const NO_MATCHING_PRODUCER: &str = "no_matching_producer";

/// Everything the join reads out of the repo blobs.
///
/// Collected before `all_repo_data` and `current_services_data` are moved into
/// the cross-repo analyzer, because the join's other input — the analyzer's
/// `CrossRepoMatch` edges — only exists after that. A compact projection
/// rather than a clone of the blobs: the blobs carry megabytes of caches and
/// bundled types this needs none of.
#[derive(Debug, Default)]
pub struct SdkJoinInput {
    peers: Vec<SdkPeer>,
    consumers: Vec<SdkConsumer>,
}

/// A repo that might publish a package some consumer calls.
#[derive(Debug)]
struct SdkPeer {
    service_id: String,
    package_names: Vec<String>,
    /// `None` = scanned before the channel existed, which is not the same as
    /// an empty surface and is logged differently.
    surface: Option<Vec<SdkMember>>,
    /// `(file, line)` of every outbound call the SDK repo makes.
    data_calls: Vec<(String, u32)>,
    /// The verdicts the SDK repo's own scan persisted for the pairs where it
    /// is the consumer. Empty when it stored none — which includes every blob
    /// written before the field existed, and every scan whose type check did
    /// not evaluate the pair. Absent is never read as compatible (#324).
    compat_verdicts: Vec<CompatVerdict>,
}

/// A current service whose SDK calls are being resolved.
#[derive(Debug)]
struct SdkConsumer {
    service_id: String,
    candidates: Vec<ExternalCallCandidate>,
}

/// The join's output, addressable per consumer service (for the blobs) and in
/// full (for the report).
#[derive(Debug, Default)]
pub struct SdkJoin {
    edges: Vec<SdkEdge>,
    /// `(consumer service id, aggregated reason)`.
    unresolved: Vec<(String, SdkUnresolved)>,
}

impl SdkJoin {
    pub fn edges(&self) -> &[SdkEdge] {
        &self.edges
    }

    pub fn unresolved(&self) -> Vec<SdkUnresolved> {
        self.unresolved
            .iter()
            .map(|(_, entry)| entry.clone())
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.edges.is_empty() && self.unresolved.is_empty()
    }

    fn edges_for(&self, service_id: &str) -> Vec<SdkEdge> {
        self.edges
            .iter()
            .filter(|edge| edge.consumer_repo == service_id)
            .cloned()
            .collect()
    }

    pub fn unresolved_for(&self, service_id: &str) -> Vec<SdkUnresolved> {
        self.unresolved
            .iter()
            .filter(|(consumer, _)| consumer == service_id)
            .map(|(_, entry)| entry.clone())
            .collect()
    }
}

fn service_id(repo: &CloudRepoData) -> String {
    repo.service_name
        .clone()
        .unwrap_or_else(|| repo.repo_name.clone())
}

impl SdkJoinInput {
    /// Project the blobs the join needs.
    ///
    /// `all_repos` is every blob in the run (peers plus the current services):
    /// any of them can be the SDK publisher. `consumers` is the current
    /// services only, because an edge is stored on the consumer's blob and this
    /// run only writes its own.
    pub fn collect<'a>(
        all_repos: impl Iterator<Item = &'a CloudRepoData>,
        consumers: impl Iterator<Item = &'a CloudRepoData>,
    ) -> Self {
        let peers = all_repos
            .map(|repo| SdkPeer {
                service_id: service_id(repo),
                package_names: repo
                    .packages
                    .as_ref()
                    .map(|packages| {
                        packages
                            .package_jsons
                            .iter()
                            .filter_map(|manifest| manifest.name.clone())
                            .collect()
                    })
                    .unwrap_or_default(),
                surface: repo.sdk_surface.clone(),
                data_calls: repo
                    .mount_graph
                    .as_ref()
                    .map(|graph| {
                        graph
                            .data_calls
                            .iter()
                            .map(|call| parse_file_location(&call.file_location))
                            .collect()
                    })
                    .unwrap_or_default(),
                compat_verdicts: repo.compat_verdicts.clone().unwrap_or_default(),
            })
            .collect();
        let consumers = consumers
            .map(|repo| SdkConsumer {
                service_id: service_id(repo),
                candidates: repo
                    .external_call_candidates
                    .as_ref()
                    .map(|rows| {
                        rows.iter()
                            .filter(|row| row.mechanism == CallMechanism::Sdk)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect();
        Self { peers, consumers }
    }
}

/// Resolve every current service's SDK call candidates against the peers'
/// published surfaces and the cross-repo edges those peers' own calls formed.
///
/// `directions` answers, for an edge this run checked, what the check found on
/// each half of the pairing and whether that half compared two known types —
/// the facts the cloud needs to keep a verdict produced over an `any` from
/// reading as type agreement (cloud#622), and to say which half it is about
/// (carrick#822).
pub fn join(
    input: &SdkJoinInput,
    matches: &[CrossRepoMatch],
    directions: &PairDirections,
) -> SdkJoin {
    let scanner_version = env!("CARGO_PKG_VERSION");

    // Producer side of every match, keyed by the consumer that formed it. The
    // consumer here is the SDK repo: its own outbound call is what matched.
    let mut producers_by_call: BTreeMap<(String, String, u32), Vec<&CrossRepoMatch>> =
        BTreeMap::new();
    for edge in matches {
        let Some(location) = edge.consumer_location.as_deref() else {
            continue;
        };
        let (file, line) = parse_file_location(location);
        producers_by_call
            .entry((edge.consumer_repo.clone(), file, line))
            .or_default()
            .push(edge);
    }

    // Deduped by the pair the cloud joins on, which also fixes emission order.
    let mut edges: BTreeMap<(String, String, String), SdkEdge> = BTreeMap::new();
    let mut unresolved: BTreeMap<(String, String, String), usize> = BTreeMap::new();

    for consumer in &input.consumers {
        for candidate in &consumer.candidates {
            let mut record = |reason: &str| {
                *unresolved
                    .entry((
                        consumer.service_id.clone(),
                        candidate.package.clone(),
                        reason.to_string(),
                    ))
                    .or_insert(0) += 1;
            };

            // 1. Which scanned repo publishes this package?
            let publishers: Vec<&SdkPeer> = input
                .peers
                .iter()
                .filter(|peer| peer.package_names.iter().any(|n| n == &candidate.package))
                .collect();
            let peer = match publishers.as_slice() {
                [only] => *only,
                [] => {
                    record(NO_SDK_REPO);
                    continue;
                }
                several => {
                    debug!(
                        "{} repos declare the package name '{}'; which one publishes it is a \
                         guess, so no SDK edge is emitted",
                        several.len(),
                        candidate.package
                    );
                    record(NO_SDK_REPO);
                    continue;
                }
            };

            // 2. Which member does the callee name?
            let Some(import_symbol) = candidate.import_symbol.as_deref() else {
                // A namespace import binds the module, not one of its exports,
                // so there is no export to anchor the chain to.
                record(RECEIVER_UNRESOLVED);
                continue;
            };
            let Some(chain) = member_chain(&candidate.callee) else {
                record(RECEIVER_UNRESOLVED);
                continue;
            };
            if chain.is_empty() {
                record(MEMBER_NOT_FOUND);
                continue;
            }
            let Some(surface) = peer.surface.as_deref() else {
                debug!(
                    "Peer '{}' publishes '{}' but was scanned before sdk_surface existed; its \
                     members cannot be resolved until it is re-scanned",
                    peer.service_id, candidate.package
                );
                record(MEMBER_NOT_FOUND);
                continue;
            };
            let specifier = imported_subpath(candidate.subpath.as_deref());
            let named: Vec<&SdkMember> = surface
                .iter()
                .filter(|m| m.export == import_symbol && m.chain == chain)
                .collect();
            let Some(member) = named
                .iter()
                .copied()
                .find(|m| publishes_subpath(m, &specifier))
            else {
                if !named.is_empty() {
                    // The member exists under a name this consumer did not
                    // write. Saying so keeps a wrong subpath diagnosable from
                    // a member that is simply absent.
                    debug!(
                        "'{}' publishes '{}' on export '{}', but under {:?} rather than the '{}' \
                         this call imported",
                        peer.service_id,
                        chain,
                        import_symbol,
                        named
                            .iter()
                            .flat_map(|m| m.subpaths.iter())
                            .collect::<Vec<_>>(),
                        specifier
                    );
                }
                record(MEMBER_NOT_FOUND);
                continue;
            };

            // 3. Which producer does the SDK's own call inside that member reach?
            let mut matched = false;
            for (file, line) in &peer.data_calls {
                let inside = member_spans(member).any(|(span_file, start, end)| {
                    span_file == file && *line >= start && *line <= end
                });
                if !inside {
                    continue;
                }
                let Some(producers) =
                    producers_by_call.get(&(peer.service_id.clone(), file.clone(), *line))
                else {
                    continue;
                };
                for producer in producers {
                    matched = true;
                    let consumer_location = format!("{}:{}", candidate.file, candidate.line);
                    let verdict = pair_verdict(peer, producer, directions);
                    edges.insert(
                        (
                            consumer.service_id.clone(),
                            consumer_location.clone(),
                            producer.producer_key.clone(),
                        ),
                        SdkEdge {
                            consumer_repo: consumer.service_id.clone(),
                            consumer_location,
                            package: candidate.package.clone(),
                            import_symbol: Some(import_symbol.to_string()),
                            callee: candidate.callee.clone(),
                            sdk_repo: peer.service_id.clone(),
                            sdk_member: member.chain.clone(),
                            sdk_location: format!("{}:{}", member.file, member.line),
                            producer_repo: producer.producer_repo.clone(),
                            producer_key: producer.producer_key.clone(),
                            request: verdict.request,
                            response: verdict.response,
                            scanner_version: scanner_version.to_string(),
                        },
                    );
                }
            }
            if !matched {
                record(NO_MATCHING_PRODUCER);
            }
        }
    }

    SdkJoin {
        edges: edges.into_values().collect(),
        unresolved: unresolved
            .into_iter()
            .map(|((consumer, package, reason), count)| {
                (
                    consumer,
                    SdkUnresolved {
                        package,
                        count,
                        reason,
                    },
                )
            })
            .collect(),
    }
}

/// The type verdict for one SDK→producer pair (#525).
///
/// Prefers the verdict this run overlaid on the match — present only when the
/// SDK repo is itself a current service, because compat is evaluated for
/// current-service consumers only — and otherwise reads the verdict the SDK
/// repo's own scan persisted for the same canonical pair. Returns
/// `(None, None)` when neither source has one, which downstream reads as "no
/// verdict stored", never as compatible (#324).
///
/// The lookup key is the match's four canonical fields. `CompatVerdict` stores
/// no location, so this cannot key on the SDK call site; see the module docs.
fn pair_verdict(
    peer: &SdkPeer,
    producer: &CrossRepoMatch,
    directions: &PairDirections,
) -> SdkVerdict {
    // Checked this run: read both directions from this run's outcomes, by the
    // same lookup `attach_compat_verdicts` makes for a direct pair and keyed by
    // the same edge. Empty when no outcome was filed — nothing was checked,
    // which is not "unresolved".
    let dirs = directions.for_edge(producer);
    if !dirs.is_empty() {
        return SdkVerdict {
            request: dirs
                .request
                .as_ref()
                .map(crate::cloud_storage::direction_verdict),
            response: dirs
                .response
                .as_ref()
                .map(crate::cloud_storage::direction_verdict),
        };
    }
    let stored = peer.compat_verdicts.iter().find(|verdict| {
        verdict.producer_repo == producer.producer_repo
            && verdict.producer_key == producer.producer_key
            && verdict.consumer_repo == producer.consumer_repo
            && verdict.consumer_key == producer.consumer_key
    });
    match stored {
        // The SDK repo's own scan stated each direction alongside its verdict,
        // so both are carried verbatim rather than recomputed: this run never
        // saw the two types.
        //
        // A blob written before the per-direction split (carrick#822) states
        // neither direction — its folded fields are not on this struct and are
        // dropped on deserialize — so this edge says nothing at all until that
        // peer re-scans. Nothing is the honest read: the folded row never said
        // which half its verdict was about, so there is no direction to
        // reconstruct it into.
        Some(verdict) => SdkVerdict {
            request: verdict.request.clone(),
            response: verdict.response.clone(),
        },
        None => {
            debug!(
                "No type verdict for {} → {} ({}): neither this run nor '{}'s own scan stored one",
                producer.consumer_key,
                producer.producer_key,
                producer.producer_repo,
                peer.service_id
            );
            SdkVerdict::default()
        }
    }
}

/// The verdict half of an [`SdkEdge`], as one value so the two directions can
/// never be filled from different sources — this run's outcomes for one half
/// and a peer's older blob for the other.
#[derive(Default)]
struct SdkVerdict {
    request: Option<crate::cloud_storage::DirectionVerdict>,
    response: Option<crate::cloud_storage::DirectionVerdict>,
}

/// Project every INCOMPATIBLE SDK edge into a [`Finding::TypeMismatch`], so a
/// contract break reached through a published client counts toward the PR
/// verdict exactly like a direct incompatible pair (#525).
///
/// This is the only route to the verdict: the PR result payload the cloud
/// renders the comment from carries `findings`, not `sdk_edges`, so an edge
/// that stayed inside the SDK section would render a red row under a green
/// headline.
///
/// `producer_type` / `consumer_type` are SIDE LABELS here, not type symbols:
/// the SDK repo's scan persists a verdict and a diagnostic but no type names,
/// so naming a symbol would mean inventing one. The hop the break travels
/// through is spelled out in `detail`, ahead of the stored diagnostic.
///
/// `edge_source` and `verdict_state` (cloud#599) are left UNSTATED on these
/// rows. For `edge_source` that is a fact about this scan: the pairing is three
/// rows across two repos — the consumer's call into the package, the SDK
/// member, and the producer's route — and this scan holds only the persisted
/// verdict, not the sources of the two rows in the other repo. Saying "fact"
/// would claim what this run cannot see, and saying "candidate" would demote a
/// pairing that may be entirely deterministic; the absence reads as "not
/// stated", which leaves these rows enforced as they are today. A direct
/// mismatch whose consumer row this scan does not hold is a candidate
/// (carrick#1735); whether these rows follow is carrick#1753.
///
/// `verdict_state` is a different case since cloud#622: `SdkEdge::resolved` now
/// rides on the edge, so this function COULD state it, and an edge whose
/// verdict compared nothing is still emitted here as an enforced mismatch.
/// Stamping the state (and what the PR check should then do with it) is
/// carrick#758, kept out of the wire change so it does not ride on the same
/// release.
///
/// Nothing is deduped against the direct findings, and in one shape that shows:
/// a `carrick.json` whose `services` array holds BOTH the SDK service and a
/// service that consumes it. The SDK's own pair is then checked this run and
/// emits its own risk row, alongside this one. Two rows for one broken field,
/// deliberately — they cite different call sites, and in that layout both are
/// the reader's to fix.
pub fn type_mismatch_findings(edges: &[SdkEdge]) -> Vec<Finding> {
    edges
        .iter()
        .filter_map(|edge| {
            // Either direction proving a mismatch is a broken contract, and
            // the finding names WHICH one — the whole point of the split
            // (carrick#822). Request first when both broke: it is the half the
            // consumer controls.
            let (side, direction) = [("request", &edge.request), ("response", &edge.response)]
                .into_iter()
                .find_map(|(side, dir)| {
                    dir.as_ref()
                        .filter(|d| d.verdict == crate::operation::TypeVerdict::Incompatible)
                        .map(|d| (side, d))
                })?;
            let (method, path) = key_labels(&edge.producer_key);
            let reason = direction
                .reason
                .as_deref()
                .filter(|reason| !reason.is_empty())
                .unwrap_or("producer and consumer types are incompatible");
            Some(
                Finding::type_mismatch(
                    method,
                    path,
                    None,
                    vec![edge.consumer_location.clone()],
                    edge.producer_repo.clone(),
                    format!("{} ({})", edge.package, edge.sdk_member),
                    &format!(
                        "reached through `{}` (`{}` at {}:{}): the {} types are incompatible: {}",
                        edge.package,
                        edge.sdk_member,
                        edge.sdk_repo,
                        edge.sdk_location,
                        side,
                        reason
                    ),
                )
                // The pairing, for the PR run's comparison with main
                // (carrick-cloud#1369): the stored edge's own keys, with the
                // consumer's file but not its line.
                .with_pair(Some(format!(
                    "sdk|{}|{}~{}|{}|{}.{}|{}",
                    edge.producer_repo,
                    edge.producer_key,
                    edge.consumer_repo,
                    crate::type_manifest::parse_file_location(&edge.consumer_location).0,
                    edge.package,
                    edge.sdk_member,
                    side
                ))),
            )
        })
        .collect()
}

/// Split an `OperationKey::canonical()` into the `(method, path)` display
/// labels a finding carries. Three-segment keys (`http|POST|/v1/payments`,
/// `graphql|query|orders`, `socket|emit|tick`) name both; the two-segment
/// pub/sub key names only a topic, so the protocol stands in for the method.
fn key_labels(producer_key: &str) -> (String, String) {
    let parts: Vec<&str> = producer_key.splitn(3, '|').collect();
    match parts.as_slice() {
        [_protocol, method, path] => (method.to_string(), path.to_string()),
        [protocol, topic] => (protocol.to_string(), topic.to_string()),
        _ => (String::new(), producer_key.to_string()),
    }
}

/// The member path a callee names, with the root binding dropped.
///
/// `ledger.payments.create` → `payments.create`. `None` when a segment after
/// the root is itself a call (`client.transport().send`): the value the chain
/// continues from only exists at runtime, so no published member is named.
/// The root segment's own `()` is not read — what bound the receiver is
/// already answered by `import_symbol`.
fn member_chain(callee: &str) -> Option<String> {
    let mut segments = callee.split('.');
    // The root binding's own `()` is not read: what bound the receiver is
    // already answered by `import_symbol`.
    segments.next()?;
    let mut chain = Vec::new();
    for segment in segments {
        // An accessor call inside the chain names a member exactly as a field
        // does — `client.transfers().send` reaches what the published
        // surface walks as `transfers.send`. Whether that member exists is
        // the surface's answer, not a reason to stop here.
        let name = segment.trim_end_matches("()");
        if name.contains('(') || name.contains(')') {
            return None;
        }
        chain.push(name);
    }
    Some(chain.join("."))
}

/// The `exports` key a consumer's import specifier names, as the publishing
/// manifest spells it.
///
/// A candidate records what followed the package name (`v3` for `pkg/v3`) and
/// nothing for a bare import; a manifest writes the same two things as `./v3`
/// and `.`. This is the only translation between them, and it is spelling
/// only — no subpath is resolved or invented here.
fn imported_subpath(subpath: Option<&str>) -> String {
    match subpath {
        Some(sub) => format!("./{}", sub.trim_start_matches("./")),
        None => ".".to_string(),
    }
}

/// Whether the package publishes this member under the specifier the consumer
/// wrote.
///
/// An EMPTY list is a surface walked before subpaths were recorded, when the
/// root entry was the only module walked. Reading it as root-only keeps such a
/// peer's members joinable by a bare import and declines its subpath imports,
/// which is exactly the behaviour that surface was produced under — never
/// "publishes everything" (carrick#656).
fn publishes_subpath(member: &SdkMember, specifier: &str) -> bool {
    match member.subpaths.as_slice() {
        [] => specifier == ".",
        declared => declared.iter().any(|sub| sub == specifier),
    }
}

/// Every span the SDK's own outbound call for `member` may sit in: the member
/// itself, and the same-repo methods it delegates to. A layered client writes
/// its route one hop below the published method.
fn member_spans(member: &SdkMember) -> impl Iterator<Item = (&str, u32, u32)> {
    std::iter::once((member.file.as_str(), member.line, member.end_line)).chain(
        member
            .delegates
            .iter()
            .map(|span| (span.file.as_str(), span.line, span.end_line)),
    )
}

/// Attach each service's SDK edges to its upload payload, mirroring
/// [`crate::cloud_storage::attach_compat_verdicts`]: consumer-side only, and
/// absent rather than empty when there is nothing to say.
pub fn attach_sdk_edges(payloads: &mut [CloudRepoData], join: &SdkJoin) {
    for payload in payloads.iter_mut() {
        let id = service_id(payload);
        // Always `Some`, even when empty: presence is how the cloud tells
        // "the join ran and found nothing" from "this blob predates the join"
        // (`sdkJoinRan` in the MCP server). Emitting `None` for an empty
        // result left every service without SDK edges permanently listed as
        // `sdk_consumers_unknown`, and no rescan could clear it.
        payload.sdk_edges = Some(join.edges_for(&id));
        payload.sdk_unresolved = Some(join.unresolved_for(&id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzer::CrossRepoMatch;
    use crate::external_call_candidates::CallMechanism;
    use crate::mount_graph::{DataFetchingCall, MountGraph};
    use crate::packages::{PackageJson, Packages};
    use crate::sdk_surface::SdkMember;
    use std::collections::HashMap;

    const SDK_PACKAGE: &str = "@fixture/ledger-sdk";
    const PRODUCER_KEY: &str = "http|POST|/v1/payments";

    fn blob(repo_name: &str) -> CloudRepoData {
        CloudRepoData {
            implementation_answers: None,
            library_verdicts: None,
            tried: Vec::new(),
            repo_name: repo_name.to_string(),
            service_name: None,
            endpoints: vec![],
            calls: vec![],
            mounts: vec![],
            apps: HashMap::new(),
            imported_handlers: vec![],
            function_definitions: HashMap::new(),
            config_json: None,
            package_json: None,
            packages: None,
            last_updated: chrono::Utc::now(),
            commit_hash: "abc123".to_string(),
            dirty: None,
            mount_graph: None,
            bundled_types: None,
            type_manifest: None,
            file_results: None,
            cached_detection: None,
            cached_guidance: None,
            cached_extraction_config: None,
            package_json_hash: None,
            cache_version: None,
            type_extraction_status: None,
            types_degraded: None,
            compat_verdicts: None,
            type_queue: None,
            type_queue_not_listed: None,
            type_places: None,
            type_places_not_listed: None,
            pair_judgements: None,
            pair_judgements_not_listed: None,
            capture_stub: None,
            external_call_candidates: None,
            sdk_surface: None,
            sdk_edges: None,
            sdk_unresolved: None,
            scanner_version: None,
            scanner_build: None,
            boundary: None,
            dispatch_tables: None,
            graphql_types: None,
            possible_calls: None,
            possible_calls_omitted: None,
            unread_sites: None,
            unread_sites_total: None,
            unread_sites_not_listed: None,
            claim_queue: None,
            claim_queue_not_listed: None,
            claim_queue_unresolved: None,
            house_claims: None,
            claim_queue_unresolved_by_cause: None,
            unread_sites_by_reason: None,
            call_through: None,
            route_boundaries: None,
            memory_peaks: None,
            unfollowed_member_calls: Vec::new(),
            unfollowed_member_calls_total: 0,
            type_reach: None,
            position_rows: None,
            pair_outcomes: None,
        }
    }

    /// The producer: it owns `POST /v1/payments`. Only its identity is read by
    /// the join (the endpoint itself reaches the join through the match).
    fn producer() -> CloudRepoData {
        blob("payments-api")
    }

    /// The SDK repo: it declares the package name, publishes one member, and
    /// makes its own outbound call inside that member's span.
    fn sdk_repo() -> CloudRepoData {
        let mut data = blob("ledger-sdk");
        let mut packages = Packages::default();
        packages.package_jsons.push(PackageJson {
            name: Some(SDK_PACKAGE.to_string()),
            version: Some("1.0.0".to_string()),
            dependencies: BTreeMap::new(),
            dev_dependencies: BTreeMap::new(),
            peer_dependencies: BTreeMap::new(),
            optional_dependencies: BTreeMap::new(),
            resolutions: BTreeMap::new(),
        });
        data.packages = Some(packages);
        data.sdk_surface = Some(vec![SdkMember {
            export: "default".to_string(),
            chain: "payments.create".to_string(),
            file: "src/resources/payments.ts".to_string(),
            line: 28,
            end_line: 33,
            delegates: vec![],
            subpaths: vec![".".to_string()],
        }]);
        let mut graph = MountGraph::new();
        graph.data_calls = vec![DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "/v1/payments".to_string(),
            canonical_path: "/v1/payments".to_string(),
            client: "fetch(".to_string(),
            file_location: "src/resources/payments.ts:32".to_string(),
            call_kind: None,
            repo_name: None,
            service_name: None,
            host: None,
            line: Some(32),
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
        }];
        data.mount_graph = Some(graph);
        data
    }

    /// The consumer: it calls `ledger.payments.create(...)`, and its source
    /// contains no route at all.
    fn consumer_with(
        candidate: crate::external_call_candidates::ExternalCallCandidate,
    ) -> CloudRepoData {
        let mut data = blob("checkout");
        data.external_call_candidates = Some(vec![candidate]);
        data
    }

    fn candidate(callee: &str) -> crate::external_call_candidates::ExternalCallCandidate {
        crate::external_call_candidates::ExternalCallCandidate {
            file: "src/checkout.ts".to_string(),
            line: 42,
            callee: callee.to_string(),
            package: SDK_PACKAGE.to_string(),
            mechanism: CallMechanism::Sdk,
            import_symbol: Some("default".to_string()),
            subpath: None,
        }
    }

    /// The `CrossRepoMatch` the SDK repo's own call already formed with the
    /// producer. Nothing in the join re-matches; this is the edge it reads.
    fn sdk_to_producer_match() -> CrossRepoMatch {
        CrossRepoMatch {
            producer_repo: "payments-api".to_string(),
            producer_key: PRODUCER_KEY.to_string(),
            consumer_repo: "ledger-sdk".to_string(),
            consumer_key: "http|POST|/v1/payments".to_string(),
            consumer_location: Some("src/resources/payments.ts:32".to_string()),
            match_score: 1.0,
            type_compatible: Some(true),
            type_verdict: None,
            mismatch_reason: None,
            producer_provenance: Default::default(),
            relationship: carrick_match::MatchRelationship::ProducerConsumer,
        }
    }

    /// The join with no pair outcomes filed — the shape of a run whose type
    /// check did not evaluate the SDK repo's own pair, which is every run where
    /// the SDK repo is a peer rather than a current service.
    fn run(
        repos: &[CloudRepoData],
        consumers: &[CloudRepoData],
        matches: &[CrossRepoMatch],
    ) -> SdkJoin {
        run_with(repos, consumers, matches, &PairDirections::default())
    }

    fn run_with(
        repos: &[CloudRepoData],
        consumers: &[CloudRepoData],
        matches: &[CrossRepoMatch],
        directions: &PairDirections,
    ) -> SdkJoin {
        let all: Vec<&CloudRepoData> = repos.iter().chain(consumers.iter()).collect();
        let input = SdkJoinInput::collect(all.into_iter(), consumers.iter());
        join(&input, matches, directions)
    }

    fn reasons(join: &SdkJoin) -> Vec<(String, String, usize)> {
        join.unresolved()
            .into_iter()
            .map(|entry| (entry.package, entry.reason, entry.count))
            .collect()
    }

    #[test]
    fn resolves_a_consumer_call_through_the_sdk_to_the_producer_endpoint() {
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
        );

        assert_eq!(joined.edges().len(), 1, "{:?}", joined);
        let edge = &joined.edges()[0];
        assert_eq!(edge.consumer_repo, "checkout");
        assert_eq!(edge.consumer_location, "src/checkout.ts:42");
        assert_eq!(edge.package, SDK_PACKAGE);
        assert_eq!(edge.import_symbol.as_deref(), Some("default"));
        assert_eq!(edge.callee, "ledger.payments.create");
        assert_eq!(edge.sdk_repo, "ledger-sdk");
        assert_eq!(edge.sdk_member, "payments.create");
        assert_eq!(edge.sdk_location, "src/resources/payments.ts:28");
        assert_eq!(edge.producer_repo, "payments-api");
        // Byte-identical to the producer endpoint's own canonical key: the
        // cloud de-orphans by exact match on this string.
        assert_eq!(edge.producer_key, PRODUCER_KEY);
        // No outcome was filed this run and the peer stored nothing, so the
        // edge states no direction — never a fabricated agreement (#324).
        assert!(edge.request.is_none());
        assert!(edge.response.is_none());
        assert!(joined.unresolved().is_empty());
    }

    /// carrick#679, end to end over the REAL published surface: a consumer
    /// writes `vaults.list(...)` off a named import of a package whose entry
    /// publishes `export * as vaults from "./vaults.js"`. Nothing in the
    /// accept rule moves — the group publishes `(export "vaults", chain
    /// "list")`, which is exactly the pair a named import and a one-hop callee
    /// form. Before the namespace form was admitted this surface held no
    /// `vaults` member at all and the call was `member_not_found`.
    #[test]
    fn resolves_a_call_through_a_namespace_reexport_group() {
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sdk-surface");
        let surface = crate::sdk_surface::scan(&fixture, &fixture);
        let member = surface
            .iter()
            .find(|m| m.export == "vaults" && m.chain == "list")
            .expect("the fixture publishes the group's `list`")
            .clone();
        let location = format!("{}:{}", member.file, member.line);

        // The SDK's own outbound call, inside that member's own span.
        let mut sdk = sdk_repo();
        sdk.sdk_surface = Some(surface);
        let mut graph = MountGraph::new();
        graph.data_calls = vec![DataFetchingCall {
            procedure: None,
            method: "GET".to_string(),
            target_url: "/v1/vaults".to_string(),
            canonical_path: "/v1/vaults".to_string(),
            client: "fetch(".to_string(),
            file_location: location.clone(),
            call_kind: None,
            repo_name: None,
            service_name: None,
            host: None,
            line: Some(member.line),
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
        }];
        sdk.mount_graph = Some(graph);

        let mut edge = sdk_to_producer_match();
        edge.consumer_location = Some(location.clone());

        let mut candidate = candidate("vaults.list");
        candidate.import_symbol = Some("vaults".to_string());

        let joined = run(&[producer(), sdk], &[consumer_with(candidate)], &[edge]);

        assert_eq!(joined.edges().len(), 1, "{:?}", joined);
        let resolved = &joined.edges()[0];
        assert_eq!(resolved.import_symbol.as_deref(), Some("vaults"));
        assert_eq!(resolved.callee, "vaults.list");
        assert_eq!(resolved.sdk_member, "list");
        assert_eq!(resolved.sdk_location, location);
        assert_eq!(resolved.producer_key, PRODUCER_KEY);
        assert!(joined.unresolved().is_empty());
    }

    /// A layered client: the member a consumer calls holds no route, and the
    /// SDK's own outbound call sits in the api wrapper one hop below it. The
    /// consumer writes the accessor call in the middle of the chain.
    ///
    /// Both halves of the join move here — `transfers().send` has to reduce to
    /// the member `transfers.send`, and the producer has to be found through
    /// the member's delegate span rather than its own.
    fn layered_sdk_repo() -> CloudRepoData {
        let mut data = sdk_repo();
        data.sdk_surface = Some(vec![SdkMember {
            export: "default".to_string(),
            chain: "transfers.send".to_string(),
            file: "src/resources/transfers.ts".to_string(),
            line: 6,
            end_line: 8,
            delegates: vec![crate::sdk_surface::SdkSpan {
                file: "src/api/transfers.ts".to_string(),
                line: 2,
                end_line: 7,
            }],
            subpaths: vec![".".to_string()],
        }]);
        let mut graph = MountGraph::new();
        graph.data_calls = vec![DataFetchingCall {
            procedure: None,
            method: "POST".to_string(),
            target_url: "/v1/payments".to_string(),
            canonical_path: "/v1/payments".to_string(),
            client: "fetch(".to_string(),
            file_location: "src/api/transfers.ts:3".to_string(),
            call_kind: None,
            repo_name: None,
            service_name: None,
            host: None,
            line: Some(3),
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
        }];
        data.mount_graph = Some(graph);
        data
    }

    fn layered_match() -> CrossRepoMatch {
        let mut edge = sdk_to_producer_match();
        edge.consumer_location = Some("src/api/transfers.ts:3".to_string());
        edge
    }

    #[test]
    fn an_accessor_call_in_the_chain_resolves_to_the_member_it_names() {
        let joined = run(
            &[producer(), layered_sdk_repo()],
            &[consumer_with(candidate("ledger.transfers().send"))],
            &[layered_match()],
        );

        assert_eq!(joined.edges().len(), 1, "{:?}", joined);
        let edge = &joined.edges()[0];
        assert_eq!(edge.sdk_member, "transfers.send");
        assert_eq!(edge.callee, "ledger.transfers().send");
        // The location stays the member's own: the delegate is where the call
        // was found, not what the consumer reached.
        assert_eq!(edge.sdk_location, "src/resources/transfers.ts:6");
        assert_eq!(edge.producer_key, PRODUCER_KEY);
        assert!(joined.unresolved().is_empty());
    }

    /// Without the delegate span the same call has nowhere to land: the
    /// member's own body holds no route.
    #[test]
    fn a_layered_call_outside_every_known_span_is_unresolved() {
        let mut sdk = layered_sdk_repo();
        if let Some(members) = sdk.sdk_surface.as_mut() {
            members[0].delegates.clear();
        }
        let joined = run(
            &[producer(), sdk],
            &[consumer_with(candidate("ledger.transfers().send"))],
            &[layered_match()],
        );

        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), NO_MATCHING_PRODUCER.to_string(), 1)]
        );
    }

    /// The edge lands on the CONSUMER's blob, the same storage convention the
    /// compat verdicts follow — never on the producer's or the SDK's.
    #[test]
    fn edges_attach_to_the_consumer_payload_only() {
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
        );
        let mut payloads = vec![producer(), sdk_repo(), blob("checkout")];
        attach_sdk_edges(&mut payloads, &joined);

        // Ran and found nothing is `Some(empty)`, never `None`: the cloud
        // reads `None` as "never ran" and reports the service as unknown.
        assert_eq!(payloads[0].sdk_edges.as_deref(), Some(&[][..]));
        assert_eq!(payloads[1].sdk_edges.as_deref(), Some(&[][..]));
        assert_eq!(payloads[2].sdk_edges.as_ref().map(Vec::len), Some(1));
    }

    #[test]
    fn no_scanned_repo_publishes_the_package() {
        let joined = run(
            &[producer()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), NO_SDK_REPO.to_string(), 1)]
        );
    }

    /// Two repos declaring one package name make the publisher a guess, so the
    /// join declines rather than picking one.
    #[test]
    fn two_repos_declaring_one_package_resolve_to_neither() {
        let mut twin = sdk_repo();
        twin.repo_name = "ledger-sdk-fork".to_string();
        let joined = run(
            &[producer(), sdk_repo(), twin],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), NO_SDK_REPO.to_string(), 1)]
        );
    }

    /// A namespace import binds the module, not one of its exports, so there
    /// is no export to anchor the member chain to.
    #[test]
    fn a_namespace_receiver_is_unresolved() {
        let mut row = candidate("ledger.payments.create");
        row.import_symbol = None;
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(row)],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), RECEIVER_UNRESOLVED.to_string(), 1)]
        );
    }

    /// A call in the middle of the chain names a member the surface may or may
    /// not publish. When it does not, that is `member_not_found` — the same
    /// answer a field spelled the same way would get, and not a claim that the
    /// receiver was unresolvable.
    #[test]
    fn an_accessor_the_sdk_does_not_publish_is_not_found() {
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.transport().create"))],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), MEMBER_NOT_FOUND.to_string(), 1)]
        );
    }

    #[test]
    fn a_member_the_sdk_does_not_publish_is_not_found() {
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.refund"))],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), MEMBER_NOT_FOUND.to_string(), 1)]
        );
    }

    /// A peer scanned before this channel existed carries no surface at all,
    /// which cannot be told apart from a repo that publishes nothing.
    #[test]
    fn a_peer_without_a_published_surface_is_not_found() {
        let mut stale = sdk_repo();
        stale.sdk_surface = None;
        let joined = run(
            &[producer(), stale],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), MEMBER_NOT_FOUND.to_string(), 1)]
        );
    }

    /// A subpath the surface does not name reaches a different module, so
    /// matching it against the members published elsewhere would be a guess.
    #[test]
    fn a_subpath_the_surface_does_not_publish_is_not_matched() {
        let mut row = candidate("ledger.payments.create");
        row.subpath = Some("edge".to_string());
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(row)],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), MEMBER_NOT_FOUND.to_string(), 1)]
        );
    }

    /// The SDK repo as a scanner that records subpaths writes it: the member
    /// is published under the root AND under `./v3`, which is one module the
    /// manifest gives two names.
    ///
    /// Built from JSON rather than the struct on purpose — this is the row a
    /// peer downloads, and a scanner that records no subpaths deserializes it
    /// as a root-only member, which is what makes the test below fail there
    /// rather than fail to compile.
    fn sdk_repo_publishing_a_subpath() -> CloudRepoData {
        let mut data = sdk_repo();
        data.sdk_surface = Some(vec![
            serde_json::from_value(serde_json::json!({
                "export": "default",
                "chain": "payments.create",
                "file": "src/resources/payments.ts",
                "line": 28,
                "end_line": 33,
                "delegates": [],
                "subpaths": [".", "./v3"],
            }))
            .expect("member deserializes"),
        ]);
        data
    }

    /// The reference shape this channel was missing: every consumer call site
    /// imports `pkg/v3`, the package's manifest says `./v3` and `.` are one
    /// module, and the edge is the same edge a root import produces
    /// (carrick#656).
    #[test]
    fn a_subpath_the_surface_publishes_resolves_to_the_producer() {
        let mut row = candidate("ledger.payments.create");
        row.subpath = Some("v3".to_string());
        let joined = run(
            &[producer(), sdk_repo_publishing_a_subpath()],
            &[consumer_with(row)],
            &[sdk_to_producer_match()],
        );

        assert_eq!(joined.edges().len(), 1, "{:?}", joined);
        let edge = &joined.edges()[0];
        assert_eq!(edge.consumer_repo, "checkout");
        assert_eq!(edge.sdk_member, "payments.create");
        assert_eq!(edge.producer_key, PRODUCER_KEY);
        assert!(joined.unresolved().is_empty());
    }

    /// A member the surface publishes under a subpath ALONE is not reachable
    /// by importing the package root. The decline is symmetric: what the
    /// manifest does not say, the join does not assume in either direction.
    #[test]
    fn a_root_import_does_not_reach_a_subpath_only_member() {
        let mut sdk = sdk_repo_publishing_a_subpath();
        if let Some(members) = sdk.sdk_surface.as_mut() {
            members[0].subpaths = vec!["./v3".to_string()];
        }
        let joined = run(
            &[producer(), sdk],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), MEMBER_NOT_FOUND.to_string(), 1)]
        );
    }

    /// A surface written before subpaths were recorded carries none, and that
    /// is read as root-only — exactly what such a surface was. A bare import
    /// of it still resolves; a subpath import of it still does not.
    #[test]
    fn a_surface_without_subpaths_is_read_as_root_only() {
        let mut sdk = sdk_repo();
        if let Some(members) = sdk.sdk_surface.as_mut() {
            members[0].subpaths.clear();
        }
        let joined = run(
            &[producer(), sdk.clone()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
        );
        assert_eq!(joined.edges().len(), 1, "a bare import still resolves");

        let mut row = candidate("ledger.payments.create");
        row.subpath = Some("v3".to_string());
        let joined = run(
            &[producer(), sdk],
            &[consumer_with(row)],
            &[sdk_to_producer_match()],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), MEMBER_NOT_FOUND.to_string(), 1)]
        );
    }

    /// The member resolves, but the SDK's own call inside it matched no
    /// producer — the shape that fires when the cross-repo analyzer
    /// classified the call external.
    #[test]
    fn a_member_whose_call_matched_no_producer_has_no_edge() {
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), NO_MATCHING_PRODUCER.to_string(), 1)]
        );
    }

    /// A data call outside the member's span belongs to a different member and
    /// must not be attributed to this one.
    #[test]
    fn a_call_outside_the_member_span_is_not_attributed_to_it() {
        let mut sdk = sdk_repo();
        if let Some(graph) = sdk.mount_graph.as_mut() {
            graph.data_calls[0].file_location = "src/resources/payments.ts:99".to_string();
        }
        let mut edge = sdk_to_producer_match();
        edge.consumer_location = Some("src/resources/payments.ts:99".to_string());
        let joined = run(
            &[producer(), sdk],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[edge],
        );
        assert!(joined.edges().is_empty());
        assert_eq!(
            reasons(&joined),
            vec![(SDK_PACKAGE.to_string(), NO_MATCHING_PRODUCER.to_string(), 1)]
        );
    }

    /// Two call sites onto one pair collapse; two producers behind one member
    /// each get their own edge.
    #[test]
    fn edges_dedup_on_the_pair_the_cloud_joins_on() {
        let mut consumer = consumer_with(candidate("ledger.payments.create"));
        // The SAME call site, extracted twice.
        if let Some(rows) = consumer.external_call_candidates.as_mut() {
            rows.push(candidate("ledger.payments.create"));
        }
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer],
            &[sdk_to_producer_match()],
        );
        assert_eq!(joined.edges().len(), 1);
    }

    // ---- #525: the type verdict on an SDK edge ----

    /// The same match, with compat NOT overlaid — what the CONSUMER's run
    /// actually sees, because the check only evaluates pairs whose consumer is
    /// a current service and the SDK repo is a peer there.
    fn unjudged_match() -> CrossRepoMatch {
        let mut edge = sdk_to_producer_match();
        edge.type_compatible = None;
        edge.mismatch_reason = None;
        edge
    }

    /// One direction as a peer's blob states it.
    fn stored_direction(
        verdict: crate::operation::TypeVerdict,
        reason: Option<&str>,
    ) -> crate::cloud_storage::DirectionVerdict {
        crate::cloud_storage::DirectionVerdict {
            verdict,
            reason: reason.map(String::from),
            resolved: true,
            unresolved_reason: None,
            notes: Vec::new(),
            producer_wider: false,
            model: None,
        }
    }

    /// A verdict as the SDK repo's own scan persisted it, keyed by the four
    /// canonical fields `attach_compat_verdicts` writes. The response direction
    /// is the one the SDK repo's own call formed a verdict on.
    fn stored_verdict(compatible: bool) -> CompatVerdict {
        CompatVerdict {
            producer_repo: "payments-api".to_string(),
            producer_key: PRODUCER_KEY.to_string(),
            consumer_repo: "ledger-sdk".to_string(),
            consumer_key: "http|POST|/v1/payments".to_string(),
            request: None,
            response: Some(stored_direction(
                if compatible {
                    crate::operation::TypeVerdict::Compatible
                } else {
                    crate::operation::TypeVerdict::Incompatible
                },
                (!compatible).then_some("Property 'amountCents' is missing in type 'Payment'"),
            )),
            // The SDK join reads the pair-level directions, which are what a
            // peer's blob has always carried; the per-site list (carrick#1385)
            // is beside them and nothing here reads it.
            sites: Vec::new(),
            scanner_version: "0.0.0-test".to_string(),
        }
    }

    fn sdk_repo_storing(verdicts: Vec<CompatVerdict>) -> CloudRepoData {
        let mut data = sdk_repo();
        data.compat_verdicts = Some(verdicts);
        data
    }

    #[test]
    fn an_incompatible_stored_verdict_reaches_the_edge() {
        let joined = run(
            &[producer(), sdk_repo_storing(vec![stored_verdict(false)])],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[unjudged_match()],
        );

        let edge = &joined.edges()[0];
        let response = edge.response.as_ref().expect("the stored direction");
        assert_eq!(
            response.verdict,
            crate::operation::TypeVerdict::Incompatible
        );
        assert_eq!(
            response.reason.as_deref(),
            Some("Property 'amountCents' is missing in type 'Payment'")
        );
        assert!(
            edge.request.is_none(),
            "the peer stated no request direction, so this edge claims none"
        );
    }

    #[test]
    fn a_compatible_stored_verdict_reaches_the_edge_without_a_reason() {
        let joined = run(
            &[producer(), sdk_repo_storing(vec![stored_verdict(true)])],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[unjudged_match()],
        );

        let edge = &joined.edges()[0];
        let response = edge.response.as_ref().expect("the stored direction");
        assert_eq!(response.verdict, crate::operation::TypeVerdict::Compatible);
        assert!(response.reason.is_none());
    }

    /// This run's own check is the fresher fact, so it wins over anything the
    /// SDK repo stored on a previous scan — including when this run's answer is
    /// `unverifiable`, which carries no boolean and used to fall through to the
    /// stale stored row.
    #[test]
    fn this_runs_verdict_wins_over_the_stored_one() {
        let dirs = PairDirections::from_outcomes(&[{
            let mut o = sdk_pair_outcome(true, None);
            o.bucket = crate::services::type_sidecar::VerdictBucket::Incompatible;
            o.diagnostic = Some("checked this run".to_string());
            o
        }]);

        let joined = run_with(
            &[producer(), sdk_repo_storing(vec![stored_verdict(true)])],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
            &dirs,
        );

        let edge = &joined.edges()[0];
        let response = edge.response.as_ref().expect("this run's direction");
        assert_eq!(
            response.verdict,
            crate::operation::TypeVerdict::Incompatible
        );
        assert_eq!(response.reason.as_deref(), Some("checked this run"));
    }

    /// A `PairCheckOutcome` for the SDK repo's own call, keyed the way
    /// `verdict_key_of_edge` reads [`sdk_to_producer_match`]: the producer key's
    /// method and path, and the SDK repo's own call site.
    fn sdk_pair_outcome(resolved: bool, reason: Option<&str>) -> crate::analyzer::PairCheckOutcome {
        crate::analyzer::PairCheckOutcome {
            pair_key: "payments-api/Payment~ledger-sdk/PaymentBody".to_string(),
            pseudo_method: "POST".to_string(),
            identity: "/v1/payments".to_string(),
            consumer_file: "src/resources/payments.ts".to_string(),
            consumer_line: 32,
            type_kind: crate::cloud_storage::ManifestTypeKind::Response,
            bucket: crate::services::type_sidecar::VerdictBucket::Compatible,
            gate: None,
            diagnostic: None,
            producer_alias: "Payment".to_string(),
            consumer_alias: "PaymentBody".to_string(),
            producer_service: "payments-api".to_string(),
            consumer_service: "ledger-sdk".to_string(),
            resolved,
            unresolved_reason: reason.map(str::to_string),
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

    /// When the SDK repo is itself a current service, its pair is checked this
    /// run — and the resolution of that check rides onto the edge, on the
    /// direction it belongs to, so a `compatible` produced over an `any` is not
    /// readable as type agreement (cloud#622).
    #[test]
    fn this_runs_resolution_rides_with_this_runs_verdict() {
        let directions = PairDirections::from_outcomes(&[sdk_pair_outcome(
            false,
            Some("the producer type carries `any` at `data`"),
        )]);
        let joined = run_with(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
            &directions,
        );

        let edge = &joined.edges()[0];
        let response = edge.response.as_ref().expect("this run's direction");
        assert_eq!(response.verdict, crate::operation::TypeVerdict::Compatible);
        assert!(
            !response.resolved,
            "a verdict that compared nothing must say so on its own direction"
        );
        assert_eq!(
            response.unresolved_reason.as_deref(),
            Some("the producer type carries `any` at `data`")
        );
        assert!(
            edge.request.is_none(),
            "and the request half, which no outcome reached, claims nothing"
        );
    }

    /// The other half of the same fact: a check that walked two known types
    /// says so, and carries no reason.
    #[test]
    fn a_resolved_check_this_run_reaches_the_edge() {
        let directions = PairDirections::from_outcomes(&[sdk_pair_outcome(true, None)]);
        let joined = run_with(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
            &directions,
        );

        let edge = &joined.edges()[0];
        let response = edge.response.as_ref().expect("this run's direction");
        assert!(response.resolved);
        assert!(response.unresolved_reason.is_none());
    }

    /// No outcome was filed for the pair and the peer stored nothing: nothing
    /// was checked, which is "not stated" and never "compatible".
    #[test]
    fn a_verdict_with_no_outcome_filed_states_no_direction() {
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[sdk_to_producer_match()],
        );

        let edge = &joined.edges()[0];
        assert!(edge.request.is_none());
        assert!(edge.response.is_none());
    }

    /// The stored path carries the SDK repo's own directions verbatim: this run
    /// never saw those two types, so it cannot recompute one.
    #[test]
    fn a_stored_resolution_is_carried_verbatim() {
        let mut stored = stored_verdict(true);
        stored.response = Some(crate::cloud_storage::DirectionVerdict {
            verdict: crate::operation::TypeVerdict::Compatible,
            reason: None,
            resolved: false,
            unresolved_reason: Some(
                "the consumer type carries `unknown` at `body.items`".to_string(),
            ),
            notes: Vec::new(),
            producer_wider: false,
            model: None,
        });

        let joined = run(
            &[producer(), sdk_repo_storing(vec![stored])],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[unjudged_match()],
        );

        let edge = &joined.edges()[0];
        let response = edge.response.as_ref().expect("the stored direction");
        assert_eq!(response.verdict, crate::operation::TypeVerdict::Compatible);
        assert!(!response.resolved);
        assert_eq!(
            response.unresolved_reason.as_deref(),
            Some("the consumer type carries `unknown` at `body.items`")
        );
    }

    /// A verdict from a scan that predates the per-direction split states no
    /// direction at all, and this side must not invent one: its folded fields
    /// never said which half they were about (carrick#822).
    #[test]
    fn a_folded_stored_verdict_reaches_the_edge_as_nothing() {
        let older: CompatVerdict = serde_json::from_value(serde_json::json!({
            "producer_repo": "payments-api",
            "producer_key": PRODUCER_KEY,
            "consumer_repo": "ledger-sdk",
            "consumer_key": "http|POST|/v1/payments",
            "verdict": "compatible",
            "compatible": true,
            "resolved": true,
            "scanner_version": "0.3.48"
        }))
        .unwrap();

        let joined = run(
            &[producer(), sdk_repo_storing(vec![older])],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[unjudged_match()],
        );

        let edge = &joined.edges()[0];
        assert!(edge.request.is_none());
        assert!(
            edge.response.is_none(),
            "a folded row is never up-converted into a direction it never named"
        );
    }

    /// The directions are the WIRE, not just the struct: present when stated,
    /// and omitted entirely — never `null` — when they are not.
    #[test]
    fn the_directions_are_on_the_wire_and_absent_when_unstated() {
        let unresolved = PairDirections::from_outcomes(&[sdk_pair_outcome(
            false,
            Some("the producer type carries `any` at `data`"),
        )]);
        for (directions, stated) in [(&unresolved, true), (&PairDirections::default(), false)] {
            let joined = run_with(
                &[producer(), sdk_repo()],
                &[consumer_with(candidate("ledger.payments.create"))],
                &[sdk_to_producer_match()],
                directions,
            );
            let mut payloads = vec![blob("checkout")];
            attach_sdk_edges(&mut payloads, &joined);

            let json = serde_json::to_string(&payloads[0]).unwrap();
            let raw: serde_json::Value = serde_json::from_str(&json).unwrap();
            let row = &raw["sdk_edges"][0];
            if stated {
                assert_eq!(row["response"]["verdict"], "compatible", "got: {row}");
                assert_eq!(row["response"]["resolved"], false, "got: {row}");
                assert_eq!(
                    row["response"]["unresolved_reason"],
                    "the producer type carries `any` at `data`",
                    "got: {row}"
                );
                assert!(
                    row.get("request").is_none(),
                    "the unreached half is absent, not null: {row}"
                );
                for gone in ["type_compatible", "mismatch_reason", "resolved"] {
                    assert!(
                        row.get(gone).is_none(),
                        "the folded field `{gone}` is replaced, not kept beside: {row}"
                    );
                }
            } else {
                assert!(row.get("request").is_none(), "got: {row}");
                assert!(row.get("response").is_none(), "got: {row}");
            }

            let back: CloudRepoData = serde_json::from_str(&json).unwrap();
            let edge = &back.sdk_edges.unwrap()[0];
            assert_eq!(edge.response.is_some(), stated);
        }
    }

    /// An edge written before the per-direction split still reads, and reads as
    /// "not stated" — the folded keys are gone from the struct and are dropped,
    /// never up-converted into a direction the row never named (carrick#822).
    #[test]
    fn an_older_sdk_edge_deserializes_without_a_direction() {
        let older = serde_json::json!({
            "consumer_repo": "checkout",
            "consumer_location": "src/checkout.ts:42",
            "package": SDK_PACKAGE,
            "import_symbol": "default",
            "callee": "ledger.payments.create",
            "sdk_repo": "ledger-sdk",
            "sdk_member": "payments.create",
            "sdk_location": "src/resources/payments.ts:28",
            "producer_repo": "payments-api",
            "producer_key": PRODUCER_KEY,
            "type_compatible": true,
            "resolved": true,
            "scanner_version": "0.3.48"
        });
        let edge: SdkEdge = serde_json::from_value(older).unwrap();
        assert_eq!(edge.request, None);
        assert_eq!(edge.response, None);
        // The identity survives, so the edge still joins.
        assert_eq!(edge.producer_key, PRODUCER_KEY);
        assert_eq!(edge.scanner_version, "0.3.48");
    }

    /// The whole reason the lookup key is a four-tuple: a verdict stored for a
    /// DIFFERENT pair must never be carried onto this edge. Fabricating a
    /// `true` here is the #324 fail-open trap.
    #[test]
    fn a_verdict_for_another_pair_is_never_borrowed() {
        let other_consumer_key = {
            let mut verdict = stored_verdict(true);
            verdict.consumer_key = "http|POST|/v1/refunds".to_string();
            verdict
        };
        let other_producer_repo = {
            let mut verdict = stored_verdict(true);
            verdict.producer_repo = "ledger-api".to_string();
            verdict
        };
        let other_producer_key = {
            let mut verdict = stored_verdict(true);
            verdict.producer_key = "http|POST|/v1/refunds".to_string();
            verdict
        };
        let other_consumer_repo = {
            let mut verdict = stored_verdict(true);
            verdict.consumer_repo = "billing-sdk".to_string();
            verdict
        };

        for verdict in [
            other_consumer_key,
            other_producer_repo,
            other_producer_key,
            other_consumer_repo,
        ] {
            let joined = run(
                &[producer(), sdk_repo_storing(vec![verdict.clone()])],
                &[consumer_with(candidate("ledger.payments.create"))],
                &[unjudged_match()],
            );
            assert!(
                joined.edges()[0].response.is_none(),
                "borrowed a verdict from {verdict:?}"
            );
        }
    }

    /// No verdict anywhere: the edge states no direction — "no verdict stored",
    /// never "compatible".
    #[test]
    fn no_verdict_anywhere_leaves_the_edge_unverified() {
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[unjudged_match()],
        );

        let edge = &joined.edges()[0];
        assert!(edge.request.is_none());
        assert!(edge.response.is_none());
    }

    /// A shared-external-contract match is two call sites encoding the same
    /// externally-served contract; compat is never overlaid on one and the
    /// stored verdicts are keyed by producer identity, so no verdict is
    /// fabricated from it.
    #[test]
    fn a_shared_external_contract_edge_carries_no_verdict() {
        let mut shared = unjudged_match();
        shared.relationship = carrick_match::MatchRelationship::SharedExternalContract;
        let joined = run(
            &[producer(), sdk_repo()],
            &[consumer_with(candidate("ledger.payments.create"))],
            &[shared],
        );
        assert!(joined.edges()[0].request.is_none());
        assert!(joined.edges()[0].response.is_none());
    }

    #[test]
    fn only_incompatible_edges_become_findings() {
        let edge = |request: Option<crate::cloud_storage::DirectionVerdict>| SdkEdge {
            consumer_repo: "checkout".to_string(),
            consumer_location: "src/checkout.ts:42".to_string(),
            package: SDK_PACKAGE.to_string(),
            import_symbol: Some("default".to_string()),
            callee: "ledger.payments.create".to_string(),
            sdk_repo: "ledger-sdk".to_string(),
            sdk_member: "payments.create".to_string(),
            sdk_location: "src/resources/payments.ts:28".to_string(),
            producer_repo: "payments-api".to_string(),
            producer_key: PRODUCER_KEY.to_string(),
            request,
            response: None,
            scanner_version: "0.0.0-test".to_string(),
        };

        let findings = type_mismatch_findings(&[
            edge(Some(stored_direction(
                crate::operation::TypeVerdict::Compatible,
                None,
            ))),
            edge(None),
            edge(Some(stored_direction(
                crate::operation::TypeVerdict::Unverifiable,
                None,
            ))),
            edge(Some(stored_direction(
                crate::operation::TypeVerdict::Incompatible,
                Some("Property 'amountCents' is missing"),
            ))),
        ]);
        assert_eq!(findings.len(), 1);
        match &findings[0] {
            Finding::TypeMismatch {
                method,
                path,
                call_sites,
                producer_type,
                consumer_type,
                detail,
                ..
            } => {
                assert_eq!(method, "POST");
                assert_eq!(path, "/v1/payments");
                // The consumer's own call site is the actionable location.
                assert_eq!(call_sites, &["src/checkout.ts:42".to_string()]);
                assert_eq!(producer_type, "payments-api");
                assert_eq!(consumer_type, "@fixture/ledger-sdk (payments.create)");
                assert!(detail.contains("reached through"));
                assert!(detail.contains("src/resources/payments.ts:28"));
                // Which half broke is stated, not left to be guessed.
                assert!(detail.contains("the request types are incompatible"));
                assert!(detail.contains("Property 'amountCents' is missing"));
            }
            other => panic!("expected a type mismatch, got {other:?}"),
        }
        // The pairing a PR run compares with main's on (carrick-cloud#1369):
        // the edge's own keys and the consumer's file, never its line.
        assert_eq!(
            findings[0].pair(),
            Some(
                "sdk|payments-api|http|POST|/v1/payments~checkout|src/checkout.ts\
                 |@fixture/ledger-sdk.payments.create|request"
            )
        );
    }

    /// A break on the RESPONSE half is a break too, and names itself as one.
    #[test]
    fn a_response_side_break_becomes_its_own_finding() {
        let edge = SdkEdge {
            consumer_repo: "checkout".to_string(),
            consumer_location: "src/checkout.ts:42".to_string(),
            package: SDK_PACKAGE.to_string(),
            import_symbol: Some("default".to_string()),
            callee: "ledger.payments.create".to_string(),
            sdk_repo: "ledger-sdk".to_string(),
            sdk_member: "payments.create".to_string(),
            sdk_location: "src/resources/payments.ts:28".to_string(),
            producer_repo: "payments-api".to_string(),
            producer_key: PRODUCER_KEY.to_string(),
            request: Some(stored_direction(
                crate::operation::TypeVerdict::Compatible,
                None,
            )),
            response: Some(stored_direction(
                crate::operation::TypeVerdict::Incompatible,
                Some("Payment[] is not assignable to Payment"),
            )),
            scanner_version: "0.0.0-test".to_string(),
        };
        let findings = type_mismatch_findings(&[edge]);
        assert_eq!(findings.len(), 1);
        let Finding::TypeMismatch { detail, .. } = &findings[0] else {
            panic!("expected a type mismatch, got {:?}", findings[0]);
        };
        assert!(
            detail.contains("the response types are incompatible"),
            "{detail}"
        );
    }

    /// A finding is a contract risk, and risks are what the headline counts —
    /// so an incompatible SDK edge reaches the PR verdict by the same route a
    /// direct incompatible pair does.
    #[test]
    fn an_sdk_finding_is_a_contract_risk() {
        let edge = SdkEdge {
            consumer_repo: "checkout".to_string(),
            consumer_location: "src/checkout.ts:42".to_string(),
            package: SDK_PACKAGE.to_string(),
            import_symbol: Some("default".to_string()),
            callee: "ledger.payments.create".to_string(),
            sdk_repo: "ledger-sdk".to_string(),
            sdk_member: "payments.create".to_string(),
            sdk_location: "src/resources/payments.ts:28".to_string(),
            producer_repo: "payments-api".to_string(),
            producer_key: PRODUCER_KEY.to_string(),
            request: None,
            response: Some(stored_direction(
                crate::operation::TypeVerdict::Incompatible,
                None,
            )),
            scanner_version: "0.0.0-test".to_string(),
        };
        let findings = type_mismatch_findings(&[edge]);
        assert_eq!(
            findings[0].severity(),
            crate::findings::Severity::Risk,
            "an SDK break must weigh the same as a direct one"
        );
    }

    #[test]
    fn key_labels_split_every_protocol_key() {
        assert_eq!(
            key_labels("http|POST|/v1/payments"),
            ("POST".to_string(), "/v1/payments".to_string())
        );
        assert_eq!(
            key_labels("graphql|query|orders"),
            ("query".to_string(), "orders".to_string())
        );
        // Pub/sub identity is the topic alone, so the protocol stands in.
        assert_eq!(
            key_labels("pubsub|orders.created"),
            ("pubsub".to_string(), "orders.created".to_string())
        );
    }

    #[test]
    fn member_chain_drops_the_root_binding() {
        assert_eq!(
            member_chain("ledger.payments.create").as_deref(),
            Some("payments.create")
        );
        assert_eq!(member_chain("ledger.scrape").as_deref(), Some("scrape"));
        // The root's own `()` is not read: what bound the receiver is already
        // answered by `import_symbol`.
        assert_eq!(
            member_chain("getLedger().scrape").as_deref(),
            Some("scrape")
        );
        // An accessor call inside the chain names a member exactly as a field
        // does; whether that member exists is the surface's answer.
        assert_eq!(
            member_chain("ledger.transfers().send").as_deref(),
            Some("transfers.send")
        );
        // `Step::Call` renders as a bare `()` whatever its arguments, so a
        // curried factory repeats it rather than printing anything else.
        assert_eq!(
            member_chain("ledger.transfers()().send").as_deref(),
            Some("transfers.send")
        );
    }
}
