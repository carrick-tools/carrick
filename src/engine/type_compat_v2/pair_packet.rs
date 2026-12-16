//! The pair packet's spans: what a reader of one pair part is shown, and the
//! two hashes that say whether an answer about it still holds (pair judge,
//! ticket PJ-S1).
//!
//! This is the one answerer of "what does the packet show". The scan lists
//! the spans in the pair queue ([`super::pair_queue`]); the runner reads the
//! files and lays them out. A later run asks the same function whether a kept
//! answer's packet is unchanged, so the scanner never builds packet text.

// The span function lands in the next commit; its types and signature are what
// the answer-applying ticket builds on.
#![allow(dead_code)]

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::analyzer::PairCheckOutcome;
use crate::cloud_storage::CloudRepoData;

/// The preimage tag of [`packet_sha256`].
pub(crate) const PACKET_TAG: &str = "pair-packet/1";

/// The preimage tag of [`stale_key`].
pub(crate) const STALE_TAG: &str = "pair-stale/1";

/// What a span is for.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SpanRole {
    Call,
    Helper,
    Route,
    Type,
}

impl SpanRole {
    pub(crate) fn word(self) -> &'static str {
        match self {
            SpanRole::Call => "call",
            SpanRole::Helper => "helper",
            SpanRole::Route => "route",
            SpanRole::Type => "type",
        }
    }
}

/// Which end a type span belongs to.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TypeSide {
    Consumer,
    Producer,
}

impl TypeSide {
    pub(crate) fn word(self) -> &'static str {
        match self {
            TypeSide::Consumer => "consumer",
            TypeSide::Producer => "producer",
        }
    }
}

/// One span of source the packet shows. `start` and `end` are 1-based and
/// inclusive; `mark` is the line the question is about (the call span only).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(crate) struct PacketSpan {
    pub role: SpanRole,
    /// A type span's end. Named `side` on the wire because `end` is the last
    /// line (the plan's example repeats the key).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<TypeSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub file: String,
    pub start: u32,
    pub end: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<u32>,
    /// sha256 of the span's lines joined by `\n`, with no line numbers.
    pub sha256: String,
}

/// Every span of one pair part's packet, in the order the packet shows them:
/// the call, its helpers, the route, then the consumer's types and the
/// producer's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PacketSpans {
    pub pair_id: String,
    /// `request` or `response`.
    pub part: String,
    pub spans: Vec<PacketSpan>,
    /// The call's holder as [`stale_key`] reads it.
    pub call_holder: String,
    /// The characters of every span's text, before the runner cuts any.
    pub pre_cut_chars: usize,
}

/// Why a pair part has no packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotListed {
    /// An end is in a service this checkout does not hold.
    OtherCheckout,
    /// The route's code could not be placed.
    NoRouteSpan,
    /// The call's file could not be read.
    Unreadable,
}

/// The spans of `outcome`'s packet, read under `repo_root`.
pub(crate) fn spans_of(
    outcome: &PairCheckOutcome,
    repos: &[&CloudRepoData],
    repo_root: &Path,
) -> Result<PacketSpans, NotListed> {
    let _ = (outcome, repos, repo_root);
    Err(NotListed::NoRouteSpan)
}

/// sha256 over the canonical JSON of the preimage the plan's F-Q names.
pub(crate) fn packet_sha256(spans: &PacketSpans) -> String {
    let rows: Vec<serde_json::Value> = spans
        .spans
        .iter()
        .map(|s| {
            serde_json::json!([
                s.role.word(),
                s.file,
                s.name,
                s.side.map(TypeSide::word),
                s.sha256,
                s.mark.map(|m| m.saturating_sub(s.start)),
            ])
        })
        .collect();
    let preimage = serde_json::json!([PACKET_TAG, spans.pair_id, spans.part, rows]);
    super::type_queue::sha256_hex(&preimage.to_string())
}

/// sha256 over `["pair-stale/1", pair_id, call holder]`: the same for every
/// edit of the packet, so an edited answer is stale and not unknown.
pub(crate) fn stale_key(spans: &PacketSpans) -> String {
    let preimage = serde_json::json!([STALE_TAG, spans.pair_id, spans.call_holder]);
    super::type_queue::sha256_hex(&preimage.to_string())
}
