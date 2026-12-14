//! What a pull request removed that main's copy of this repo states, and the
//! pairings main had, for marking the rows of a pairing the PR lost
//! (carrick#3092, S-B; the marking itself is
//! [`crate::pr_baseline::mark_lost_pairings`]).
//!
//! Two lists, each compared by key with this run's services and kept apart
//! from the displayed delta, which stays as it is:
//!
//! - removed operations: main endpoint rows whose `(service, delta_identity)`
//!   this run lacks, compared as `delta_candidates` compares them;
//! - removed sends: main socket and pub/sub call rows whose
//!   `(service, key, file)` this run lacks. A send is a call row, so the
//!   delta, which reads endpoints, never sees one go.
//!
//! Each list goes through the delta's diff anchor once
//! ([`crate::pr_delta_anchor::run`]): a removal it lists is one the PR's own
//! diff places. A run with no base, or a diff git cannot read, places none,
//! and the marking reads that as doubt.

use std::collections::{BTreeSet, HashMap, HashSet};

use tracing::info;

use crate::agents::file_analyzer_agent::ResolutionSource;
use crate::analyzer::{CrossRepoMatch, location_file};
use crate::cloud_storage::CloudRepoData;
use crate::config::Config;
use crate::operation::{OperationKey, Protocol};
use crate::pr_baseline::{MainConsumer, MainPairing, MainProducer, RemovedOperation, RemovedSend};
use crate::pr_delta_anchor::{Candidate, MainSource, Place};

use super::{DeltaRow, ServiceEndpointKey, UnreadAt, delta_identity, keep_first_spelling};

/// The key a removed operation and a pairing's producer are compared by: the
/// delta's identity, so a route only re-spelled is no removal (carrick#3079).
fn operation_identity(key: &OperationKey) -> String {
    delta_identity(key).canonical()
}

fn is_message_protocol(key: &OperationKey) -> bool {
    key.protocol().is_message()
}

/// The id a row's service is named by in a match: `service_name`, else the
/// repo.
fn service_id(service_name: &Option<String>, repo_name: &str) -> String {
    service_name
        .clone()
        .unwrap_or_else(|| repo_name.to_string())
}

/// What the PR removed of main's copy, each removal placed or not.
#[derive(Debug, Default)]
pub(super) struct Removals {
    pub(super) operations: Vec<RemovedOperation>,
    pub(super) sends: Vec<RemovedSend>,
    /// Delta identities of the HTTP operations this run states and main's
    /// copy does not (carrick#4277).
    pub(super) added: BTreeSet<String>,
}

impl Removals {
    pub(super) fn is_empty(&self) -> bool {
        self.operations.is_empty() && self.sends.is_empty()
    }

    /// How many removals the diff placed, for the log line a failed main
    /// side writes.
    pub(super) fn placed(&self) -> usize {
        self.operations.iter().filter(|op| op.placed).count()
            + self.sends.iter().filter(|send| send.placed).count()
    }

    /// The removals of `main_self` (main's copy of this repo) that `current`
    /// (this run's services) no longer states, placed through the diff from
    /// `base` when the run knows it.
    pub(super) fn of(
        repo_path: &str,
        base: Option<&str>,
        main_self: &[CloudRepoData],
        current: &[CloudRepoData],
        services: &[Config],
        changes: Option<&crate::change_scope::ChangedSince>,
        unread: &[UnreadAt],
    ) -> Self {
        let mut operations = removed_operations(main_self, current);
        let added = added_operations(main_self, current);
        let mut sends = removed_sends(main_self, current);
        let Some(base) = base else {
            if !operations.is_empty() || !sends.is_empty() {
                info!(
                    "This run does not know the PR's base commit, so no removal it finds is \
                     placed in the PR's diff"
                );
            }
            return Removals {
                operations: operations.into_iter().flat_map(|op| op.rows).collect(),
                sends: sends.into_iter().flat_map(|send| send.rows).collect(),
                added,
            };
        };

        let endpoint_places: Vec<Place> = current
            .iter()
            .flat_map(|data| {
                data.endpoints
                    .iter()
                    .map(|row| Place::parse(&data.service_name, &row.file_path.to_string_lossy()))
            })
            .collect();
        let call_places: Vec<Place> = current
            .iter()
            .flat_map(|data| {
                data.calls
                    .iter()
                    .filter(|row| is_message_protocol(&row.key))
                    .map(|row| Place::parse(&data.service_name, &row.file_path.to_string_lossy()))
            })
            .collect();
        let main_rows = |calls: bool| -> Vec<MainSource> {
            main_self
                .iter()
                .flat_map(|repo| {
                    let rows = if calls { &repo.calls } else { &repo.endpoints };
                    rows.iter().map(|row| MainSource {
                        place: Place::parse(&repo.service_name, &row.file_path.to_string_lossy()),
                        commit: repo.commit_hash.clone(),
                    })
                })
                .collect()
        };
        // The unread registrations that could serve a removed HTTP route,
        // socket or pub/sub operation: where the PR wrote one, the
        // registration may still be there, so the break row it would mark is
        // a candidate, as the delta's removed row is (carrick#3224,
        // carrick#3225).
        let serving: Vec<Vec<Place>> = operations
            .iter()
            .map(|removal| serving_places(removal, unread))
            .collect();
        let serving_all: Vec<Place> = serving
            .iter()
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let unread_written = place(
            repo_path,
            base,
            &mut operations,
            &endpoint_places,
            main_rows(false),
            "operation",
            services,
            changes,
            &serving_all,
        );
        for (removal, serving) in operations.iter_mut().zip(&serving) {
            if serving.iter().any(|place| unread_written.contains(place)) {
                for row in &mut removal.rows {
                    row.unread_registration = true;
                }
            }
        }
        place(
            repo_path,
            base,
            &mut sends,
            &call_places,
            main_rows(true),
            "send",
            services,
            changes,
            &[],
        );
        Removals {
            operations: operations.into_iter().flat_map(|op| op.rows).collect(),
            sends: sends.into_iter().flat_map(|send| send.rows).collect(),
            added,
        }
    }
}

/// The first service in `stale` whose operations this run (`current`) states
/// otherwise than main's copy of it (`main_self`), compared by the keys a
/// removal is compared by: every served operation of each protocol, and
/// every socket or pub/sub send (F1-D15). A stale service this run read
/// again may then make another service's call pair with another producer
/// than main's, so no finding is comparable with main's copy. `None` when
/// each stale service states what its copy states; a service this run did
/// not scan counts as moved. With `base_moved`, a service this run states
/// that the copy lacks, which main may have added since its index, counts as
/// moved too when it serves or sends anything.
pub(super) fn moved_surface(
    current: &[CloudRepoData],
    main_self: &[CloudRepoData],
    stale: &BTreeSet<String>,
    base_moved: bool,
) -> Option<String> {
    let keys = |data: &CloudRepoData| -> BTreeSet<String> {
        data.endpoints
            .iter()
            .map(|row| format!("serves {}", operation_identity(&row.key)))
            .chain(
                data.calls
                    .iter()
                    .filter(|row| is_message_protocol(&row.key))
                    .map(|row| format!("sends {}", operation_identity(&row.key))),
            )
            .collect()
    };
    main_self
        .iter()
        .map(|copy| (service_id(&copy.service_name, &copy.repo_name), copy))
        .filter(|(id, _)| stale.contains(id))
        .find(|(id, copy)| {
            current
                .iter()
                .find(|data| service_id(&data.service_name, &data.repo_name) == *id)
                .is_none_or(|data| keys(data) != keys(copy))
        })
        .map(|(id, _)| id)
        .or_else(|| {
            if !base_moved {
                return None;
            }
            current
                .iter()
                .map(|data| (service_id(&data.service_name, &data.repo_name), data))
                .find(|(id, data)| {
                    !keys(data).is_empty()
                        && !main_self
                            .iter()
                            .any(|copy| service_id(&copy.service_name, &copy.repo_name) == *id)
                })
                .map(|(id, _)| id)
        })
}

/// One key main states and this run lacks: every row of it on main, as the
/// removal rows the marking reads, and the places the anchor judges.
struct Removed<R> {
    rows: Vec<R>,
    places: Vec<Place>,
}

trait Placeable {
    fn set_placed(&mut self, placed: bool, by_main: bool);
}

impl Placeable for RemovedOperation {
    fn set_placed(&mut self, placed: bool, by_main: bool) {
        self.placed = placed;
        self.placed_by_main = by_main;
    }
}

impl Placeable for RemovedSend {
    fn set_placed(&mut self, placed: bool, by_main: bool) {
        self.placed = placed;
        self.placed_by_main = by_main;
    }
}

/// The places of the unread registrations that could serve a removed HTTP
/// route (a procedure included), socket or pub/sub operation of main's copy:
/// the same service and protocol ([`UnreadAt::could_serve`]), the delta's own
/// rule (carrick#3225). Empty for any other protocol, which has no unread
/// record.
fn serving_places(removal: &Removed<RemovedOperation>, unread: &[UnreadAt]) -> Vec<Place> {
    let Some(row) = removal.rows.first() else {
        return Vec::new();
    };
    let Some(key) = OperationKey::from_canonical(&row.key) else {
        return Vec::new();
    };
    unread
        .iter()
        .filter(|site| site.could_serve(&row.service_name, &key))
        .map(|site| site.place.clone())
        .collect()
}

/// Mark each of `removed` placed when the PR's diff lists it. Returns, of
/// `serving` (unread registrations), those the PR wrote.
#[allow(clippy::too_many_arguments)]
fn place<R: Placeable>(
    repo_path: &str,
    base: &str,
    removed: &mut [Removed<R>],
    scan: &[Place],
    main: Vec<MainSource>,
    what: &str,
    services: &[Config],
    changes: Option<&crate::change_scope::ChangedSince>,
    serving: &[Place],
) -> Vec<Place> {
    if removed.is_empty() {
        return Vec::new();
    }
    let candidates: Vec<Candidate<usize>> = removed
        .iter()
        .enumerate()
        .map(|(index, removal)| Candidate {
            item: index,
            places: removal.places.clone(),
        })
        .collect();
    let reading_moved = |merge_base: &str| {
        crate::change_scope::reading_moved_services(repo_path, services, changes, merge_base)
    };
    match crate::pr_delta_anchor::run(
        repo_path,
        changes,
        base,
        Vec::new(),
        candidates,
        scan,
        main,
        reading_moved,
        serving,
        &[],
    ) {
        Ok(anchored) => {
            let listed: HashSet<usize> = anchored.removed.into_iter().collect();
            let by_main: HashSet<usize> = anchored.placed_by_main.into_iter().collect();
            info!(
                "Removed {what}s against main: {} placed in the PR's diff, {} not",
                listed.len(),
                removed.len() - listed.len()
            );
            for (index, removal) in removed.iter_mut().enumerate() {
                for row in &mut removal.rows {
                    row.set_placed(listed.contains(&index), by_main.contains(&index));
                }
            }
            anchored.unread_written
        }
        Err(reason) => {
            info!(
                "Git could not read this PR's diff ({}), so no removed {what} is placed in it",
                reason.trim()
            );
            Vec::new()
        }
    }
}

/// The HTTP operations `current` states that main's copy does not, by delta
/// identity.
fn added_operations(main_self: &[CloudRepoData], current: &[CloudRepoData]) -> BTreeSet<String> {
    let identities = |repos: &[CloudRepoData]| -> BTreeSet<String> {
        repos
            .iter()
            .flat_map(|data| data.endpoints.iter())
            .filter(|row| row.key.protocol() == Protocol::Http)
            .map(|row| operation_identity(&row.key))
            .collect()
    };
    let on_main = identities(main_self);
    identities(current)
        .into_iter()
        .filter(|key| !on_main.contains(key))
        .collect()
}

fn removed_operations(
    main_self: &[CloudRepoData],
    current: &[CloudRepoData],
) -> Vec<Removed<RemovedOperation>> {
    let current_keys: HashSet<ServiceEndpointKey> = current
        .iter()
        .flat_map(|data| {
            data.endpoints
                .iter()
                .map(|row| (data.service_name.clone(), delta_identity(&row.key)))
        })
        .collect();
    // Main's spelling of each key, as the delta keeps it, beside each row.
    let mut spelled: HashMap<ServiceEndpointKey, DeltaRow> = HashMap::new();
    let mut rows: HashMap<ServiceEndpointKey, Vec<(String, String, Option<ResolutionSource>)>> =
        HashMap::new();
    for repo in main_self {
        for row in &repo.endpoints {
            let id = (repo.service_name.clone(), delta_identity(&row.key));
            if current_keys.contains(&id) {
                continue;
            }
            keep_first_spelling(&mut spelled, &repo.service_name, row, &repo.commit_hash);
            rows.entry(id).or_default().push((
                service_id(&repo.service_name, &repo.repo_name),
                row.file_path.to_string_lossy().into_owned(),
                row.resolution_source,
            ));
        }
    }
    let mut removed: Vec<Removed<RemovedOperation>> = rows
        .into_iter()
        .map(|(id, rows)| {
            let (method, path) = spelled[&id].key.display_labels();
            let key = operation_identity(&id.1);
            Removed {
                places: rows
                    .iter()
                    .map(|(_, place, _)| Place::parse(&id.0, place))
                    .collect(),
                rows: rows
                    .into_iter()
                    .map(|(service, place, source)| RemovedOperation {
                        service,
                        service_name: id.0.clone(),
                        key: key.clone(),
                        method: method.clone(),
                        path: path.clone(),
                        place,
                        placed: false,
                        placed_by_main: false,
                        unread_registration: false,
                        source,
                    })
                    .collect(),
            }
        })
        .collect();
    for removal in &mut removed {
        removal.rows.sort_by(|a, b| a.place.cmp(&b.place));
    }
    removed.sort_by(|a, b| {
        let first = |r: &Removed<RemovedOperation>| {
            r.rows
                .first()
                .map(|row| (row.service.clone(), row.key.clone()))
        };
        first(a).cmp(&first(b))
    });
    removed
}

fn removed_sends(
    main_self: &[CloudRepoData],
    current: &[CloudRepoData],
) -> Vec<Removed<RemovedSend>> {
    let send_key = |service_name: &Option<String>, row: &crate::analyzer::ApiEndpointDetails| {
        (
            service_name.clone(),
            row.key.canonical(),
            location_file(&row.file_path.to_string_lossy()),
        )
    };
    let current_keys: HashSet<(Option<String>, String, String)> = current
        .iter()
        .flat_map(|data| {
            data.calls
                .iter()
                .filter(|row| is_message_protocol(&row.key))
                .map(|row| send_key(&data.service_name, row))
        })
        .collect();
    let mut by_key: HashMap<(Option<String>, String, String), Removed<RemovedSend>> =
        HashMap::new();
    for repo in main_self {
        for row in repo
            .calls
            .iter()
            .filter(|row| is_message_protocol(&row.key))
        {
            let id = send_key(&repo.service_name, row);
            if current_keys.contains(&id) {
                continue;
            }
            let place = row.file_path.to_string_lossy().into_owned();
            let (method, path) = row.key.display_labels();
            let removal = by_key.entry(id.clone()).or_insert_with(|| Removed {
                rows: Vec::new(),
                places: Vec::new(),
            });
            removal
                .places
                .push(Place::parse(&repo.service_name, &place));
            removal.rows.push(RemovedSend {
                service: service_id(&repo.service_name, &repo.repo_name),
                service_name: repo.service_name.clone(),
                key: id.1.clone(),
                file: id.2.clone(),
                method,
                path,
                place,
                placed: false,
                placed_by_main: false,
                source: row.resolution_source,
            });
        }
    }
    let mut removed: Vec<Removed<RemovedSend>> = by_key.into_values().collect();
    for removal in &mut removed {
        removal.rows.sort_by(|a, b| a.place.cmp(&b.place));
    }
    removed.sort_by(|a, b| {
        let first = |r: &Removed<RemovedSend>| {
            r.rows
                .first()
                .map(|row| (row.service.clone(), row.key.clone(), row.file.clone()))
        };
        first(a).cmp(&first(b))
    });
    removed
}

/// Main's pairings (producer/consumer edges only) from main's matches
/// against the same peers, each side keyed as this run's removals and
/// unpaired rows are: the producer by its delta identity, the consumer by
/// its key as the match spells it and its file.
pub(super) fn main_pairings(matches: &[CrossRepoMatch]) -> Vec<MainPairing> {
    matches
        .iter()
        .filter(|edge| edge.relationship == carrick_match::MatchRelationship::ProducerConsumer)
        .filter_map(|edge| {
            let producer = OperationKey::from_canonical(&edge.producer_key)?;
            let (method, _) = producer.display_labels();
            Some(MainPairing {
                protocol: producer.protocol(),
                producer: MainProducer {
                    service: edge.producer_repo.clone(),
                    method,
                    key: operation_identity(&producer),
                },
                consumer: MainConsumer {
                    service: edge.consumer_repo.clone(),
                    key: edge.consumer_key.clone(),
                    file: location_file(edge.consumer_location.as_deref()?),
                    site: edge.consumer_location.clone()?,
                },
                confirmed: match (&producer, OperationKey::from_canonical(&edge.consumer_key)) {
                    (
                        OperationKey::Http { path: route, .. },
                        Some(OperationKey::Http { path: call, .. }),
                    ) => !carrick_match::leaves_route_literal_open(route, &call),
                    _ => true,
                },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http_edge(producer_path: &str, consumer_location: &str) -> CrossRepoMatch {
        CrossRepoMatch {
            producer_repo: "orders-api".into(),
            producer_key: OperationKey::http("GET", producer_path).canonical(),
            consumer_repo: "storefront".into(),
            consumer_key: OperationKey::http("GET", "/orders/:encoded").canonical(),
            relationship: carrick_match::MatchRelationship::ProducerConsumer,
            consumer_location: Some(consumer_location.into()),
            match_score: 1.0,
            type_compatible: None,
            type_verdict: None,
            mismatch_reason: None,
            producer_provenance: Default::default(),
        }
    }

    /// A pairing's producer is keyed as a removal of its route is, whatever
    /// the route's parameters are called, and its consumer by file alone.
    #[test]
    fn a_pairing_is_keyed_as_the_removal_and_the_unpaired_call_are() {
        let pairings = main_pairings(&[http_edge("/orders/:orderId", "src/checkout.ts:4")]);
        assert_eq!(pairings.len(), 1);
        let pairing = &pairings[0];
        assert_eq!(pairing.protocol, Protocol::Http);
        assert_eq!(pairing.producer.method, "GET");
        assert_eq!(
            pairing.producer.key,
            operation_identity(&OperationKey::http("GET", "/orders/:id"))
        );
        assert_eq!(pairing.consumer.file, "src/checkout.ts");
        assert_eq!(
            pairing.consumer.key,
            OperationKey::http("GET", "/orders/:encoded").canonical()
        );
    }

    fn row(method: &str, path: &str, file: &str) -> crate::analyzer::ApiEndpointDetails {
        crate::analyzer::ApiEndpointDetails {
            declared_at: None,
            procedure: None,
            view_module: false,
            owner: None,
            key: OperationKey::http(method, path.to_string()),
            params: vec![],
            request_body: None,
            response_body: None,
            handler_name: None,
            request_type: None,
            response_type: None,
            file_path: std::path::PathBuf::from(file),
            repo_name: None,
            service_name: None,
            provenance: Default::default(),
            resolution_source: None,
            dispatch: None,
            schema_binding: None,
            undeclared_selection: None,
            handler_span: None,
            handler_file: None,
            name_scope: None,
            library_semantics: Vec::new(),
            inference: None,
            claim: None,
        }
    }

    fn blob(
        service_name: Option<&str>,
        endpoints: Vec<crate::analyzer::ApiEndpointDetails>,
    ) -> CloudRepoData {
        let mut data: CloudRepoData = serde_json::from_value(serde_json::json!({
            "repo_name": "orders-repo",
            "endpoints": [],
            "calls": [],
            "mounts": [],
            "apps": {},
            "imported_handlers": [],
            "function_definitions": {},
            "last_updated": "2026-01-01T00:00:00Z",
            "commit_hash": "deadbeef"
        }))
        .expect("a minimal blob deserializes");
        data.service_name = service_name.map(str::to_string);
        data.endpoints = endpoints;
        data
    }

    /// F1-D15: a service this run states that main's copy lacks, added on
    /// main since its index, moves the surface when the copy sits at another
    /// commit than the base. Without that gap the copy and the run differ by
    /// configuration, not by main's moves.
    #[test]
    fn a_service_main_added_since_its_index_moves_the_surface() {
        let copy = [blob(Some("api"), vec![row("GET", "/a", "src/a.ts:1")])];
        let current = [
            blob(Some("api"), vec![row("GET", "/a", "src/a.ts:1")]),
            blob(Some("billing"), vec![row("GET", "/b", "src/b.ts:1")]),
        ];
        let none = BTreeSet::new();
        assert_eq!(
            moved_surface(&current, &copy, &none, true).as_deref(),
            Some("billing")
        );
        assert_eq!(moved_surface(&current, &copy, &none, false), None);
        // A service that states nothing moves nothing.
        let quiet = [copy[0].clone(), blob(Some("billing"), vec![])];
        assert_eq!(moved_surface(&quiet, &copy, &none, true), None);
    }

    /// carrick#4292: a removal carries the service name as the delta row
    /// spells it, and none for a root service.
    #[test]
    fn a_removal_carries_the_service_name_of_its_row() {
        let main = |name| vec![blob(name, vec![row("GET", "/orders", "src/orders.ts:9")])];
        let current = |name| vec![blob(name, vec![])];
        let named = Removals::of(
            "/nowhere",
            None,
            &main(Some("routes")),
            &current(Some("routes")),
            &[],
            None,
            &[],
        );
        assert_eq!(named.operations.len(), 1);
        assert_eq!(named.operations[0].service_name.as_deref(), Some("routes"));
        let root = Removals::of(
            "/nowhere",
            None,
            &main(None),
            &current(None),
            &[],
            None,
            &[],
        );
        assert_eq!(root.operations.len(), 1);
        assert_eq!(root.operations[0].service_name, None);
    }

    /// A shared external contract names no producer, so it is no pairing.
    #[test]
    fn a_shared_contract_is_no_pairing() {
        let mut edge = http_edge("/orders/:orderId", "src/checkout.ts:4");
        edge.relationship = carrick_match::MatchRelationship::SharedExternalContract;
        assert!(main_pairings(&[edge]).is_empty());
    }

    /// carrick#3224: the break row of a removed socket listener is softened
    /// only by an unread socket registration the PR wrote, found through the
    /// real path (`Removals::of`: `serving_places`, `place`, the marking).
    /// One on a line the PR left alone changes nothing.
    #[test]
    fn an_unread_registration_softens_a_removed_listener_only_where_the_pr_wrote_it() {
        use crate::operation::SocketDirection;
        use crate::site_rows::{UnreadKind, UnreadRegistration};
        let (repo, base) = crate::git_state::tests::committed_repo(&[
            ("src/realtime.ts", "a\nlistener\nc\nd\n"),
            ("src/other.ts", "p\nq\nr\n"),
        ]);
        // The PR rewrites the listener's line; `other.ts` is untouched.
        std::fs::write(repo.path().join("src/realtime.ts"), "a\nreworked\nc\nd\n").unwrap();
        let mut listener = row("GET", "/unused", "src/realtime.ts:2");
        listener.key = OperationKey::socket("order:update", SocketDirection::ClientToServer);
        let main = vec![blob(None, vec![listener])];
        let current = vec![blob(None, vec![])];
        let softened = |file: &str, line: u32| {
            let unread = [UnreadAt::of(
                &None,
                &UnreadRegistration {
                    file: file.to_string(),
                    line,
                    kind: UnreadKind::Socket,
                },
            )];
            let removals = Removals::of(
                &repo.path().to_string_lossy(),
                Some(&base),
                &main,
                &current,
                &[],
                None,
                &unread,
            );
            assert_eq!(removals.operations.len(), 1);
            removals.operations[0].unread_registration
        };
        assert!(!softened("src/other.ts", 2), "a line the PR did not write");
        assert!(softened("src/realtime.ts", 2), "a line the PR wrote");
    }

    /// carrick#3225: the break row of a removed HTTP route is softened by an
    /// unread route site of the same service and a method that serves its
    /// method, on a line the PR wrote. A site of another method, or on a line
    /// the PR left alone, changes nothing.
    #[test]
    fn an_unread_route_softens_a_removed_route_only_where_the_pr_wrote_it() {
        use crate::site_rows::{UnreadKind, UnreadRegistration};
        let (repo, base) = crate::git_state::tests::committed_repo(&[
            ("src/desk.ts", "a\nroute\nc\nd\n"),
            ("src/other.ts", "p\nq\nr\n"),
        ]);
        std::fs::write(repo.path().join("src/desk.ts"), "a\nreworked\nc\nd\n").unwrap();
        let main = vec![blob(
            None,
            vec![row("GET", "/desk/tickets", "src/desk.ts:2")],
        )];
        let current = vec![blob(None, vec![])];
        let softened = |method: &str, file: &str, line: u32| {
            let unread = [UnreadAt::of(
                &None,
                &UnreadRegistration {
                    file: file.to_string(),
                    line,
                    kind: UnreadKind::Http(method.to_string()),
                },
            )];
            let removals = Removals::of(
                &repo.path().to_string_lossy(),
                Some(&base),
                &main,
                &current,
                &[],
                None,
                &unread,
            );
            assert_eq!(removals.operations.len(), 1);
            removals.operations[0].unread_registration
        };
        assert!(softened("GET", "src/desk.ts", 2), "the same method");
        assert!(softened("ALL", "src/desk.ts", 2), "a site of every method");
        assert!(!softened("POST", "src/desk.ts", 2), "another method");
        assert!(
            !softened("GET", "src/other.ts", 2),
            "a line the PR did not write"
        );
    }
}
