//! What a kept house claim states at each call site that waits on its
//! definition ([`crate::house_claims`]): the slots evaluated by the
//! summaries' own reading of the source, under the four apply rules.
//!
//! - **Where.** A waiting site is a call the walk saved, with a labelled
//!   end. Its definition is what [`crate::claim_queue`] groups it under: the
//!   definition the call reaches (a caller of the wrapper), or the one whose
//!   body holds it (a call inside the wrapper). Only a caller fills the
//!   definition's parameters; inside the wrapper a name that needs one is
//!   not read.
//! - **Slots.** A parameter slot is the caller's argument at the
//!   parameter's position (down a destructured parameter's keys, then the
//!   slot's key). A quote is found in its file (the definition's when the
//!   answer names none), and read as the summaries read that expression
//!   ([`super::FileIr::arg_pieces`], links to constants resolved); a quoted
//!   string literal is its text, and a quoted name is the constant the file
//!   declares or imports. Pieces are joined. A quote nothing reads is not
//!   read; its text is never taken as the value.
//! - **(a) Base.** A base slot, or a name that opens with a value, is
//!   evaluated, never read as text: text the source writes (followed through
//!   constants) is the origin; an environment read is an env base; a value
//!   nothing reads leaves the base `unresolved` ([`BaseRead`]).
//! - **(b) Method.** A method a slot reads is that text. A method the answer
//!   calls "default, not written" is the sink's own label's `method_default`
//!   when the sink is a labelled call that states one (the platform `fetch`);
//!   any other sink states no method.
//! - **(c) Wire names.** An HTTP name must read as a path or a URL; a
//!   message or socket name as text the source writes. Anything else (an
//!   SDK member, an import line) applies no row: `name_not_wire`.
//! - **(d) Quotes only.** A slot that is none of the forms above (a typed
//!   value, a bare piece of text) refuses its op: `retyped_slot`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::decided_sites::SiteLabel;
use super::{CallIr, FileIr, FnIr, Piece, RequestSummaryInputs, Root, Value};
use crate::claim_queue::{At, Callees, Reached};
use crate::house_claims::{
    BaseRead, ClaimMark, DEFAULT_NOT_WRITTEN, HouseClaim, Op, ParamSlot, Quote, Slot, Status,
};
use crate::site_rows::RowSide;
use crate::swc_scanner::SWC_SPAN_BASE;

/// One row a claim states at a waiting site.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaimRow {
    pub key: crate::operation::OperationKey,
    pub side: RowSide,
    pub name_scope: Option<carrick_match::NameScope>,
    /// An HTTP call's base, read as [`crate::call_base::stated_base`] reads
    /// every other row's.
    pub base: Option<crate::call_base::CallBaseResolution>,
    pub mark: ClaimMark,
}

/// Why an op applied no row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Refused {
    /// Rule (c): the name does not read as a wire name.
    NameNotWire,
    /// Rule (d): a slot is not a parameter, a key, a type argument or a
    /// quote found in source.
    RetypedSlot,
    /// The name needs a parameter no caller fills here.
    ParameterUnfilled,
    /// An RPC or GraphQL op: its name comes from library claims.
    ProtocolNotAsked,
    /// A serving op (a route factory): not applied in this slice.
    ServingHelperLater,
    /// Inside the wrapper, the op's sink is another call than this one.
    OtherSink,
    /// An HTTP op whose method the code does not prove: a slot nothing
    /// reads, a value left out with no default, a word that is no method,
    /// or a parameter read inside the wrapper. No row is stated with no
    /// method.
    MethodUnread,
    /// A quote the answer names is not in its file, or not inside the
    /// function the answer names: the code moved under the answer.
    QuoteMoved,
}

impl Refused {
    /// The check's name, as statuses spell it.
    pub fn as_str(self) -> &'static str {
        match self {
            Refused::NameNotWire => "name_not_wire",
            Refused::RetypedSlot => "retyped_slot",
            Refused::ParameterUnfilled => "parameter_unfilled",
            Refused::ProtocolNotAsked => "protocol_not_asked",
            Refused::ServingHelperLater => "serving_helper_later",
            Refused::OtherSink => "other_sink",
            Refused::MethodUnread => "method_unread",
            Refused::QuoteMoved => "quote_moved",
        }
    }
}

/// What one op of a claim states at one site.
pub type OpOutcome = Result<ClaimRow, Refused>;

/// What the claims state at each waiting site, by site.
pub type SiteClaims = BTreeMap<At, SiteClaim>;

/// What one claim states at one waiting site.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteClaim {
    /// The definition (repo-relative file, key) the site waits on.
    pub definition: (String, String),
    /// The definition (repo-relative file, key) whose body holds the site;
    /// none at module level.
    pub holder: Option<(String, String)>,
    /// The site's 1-based line, where its rows stand.
    pub line: u32,
    /// The site is a call of the definition (its arguments fill the
    /// parameters), not a call inside it.
    pub caller: bool,
    /// One outcome per op of the answer, in its order.
    pub outcomes: Vec<OpOutcome>,
}

/// A site the walk saved with a labelled end: where it is, and the protocol
/// its label says.
pub struct Waiting<'w> {
    pub at: At,
    pub line: u32,
    /// The label's protocol (`http`, `pubsub`, `socket`).
    pub kind: Option<&'w str>,
    /// The labelled export it reached, for a socket's side.
    pub label: Option<&'w SiteLabel>,
}

/// Every labelled call the walk found, by repo-relative file and SWC span
/// start, with its label: the sink a method default is read from (rule (b)).
pub type LabelledCalls<'l> = HashMap<(String, u32), &'l SiteLabel>;

/// A labelled export as the store keys it: package, export and member.
pub type LabelledExport = (String, String, Option<String>);

/// What the answered claims of `claims` state at each of `sites`.
pub fn evaluate<'w>(
    inputs: &RequestSummaryInputs,
    root: &Path,
    claims: &crate::house_claims::ClaimsBy<'_>,
    sites: impl IntoIterator<Item = Waiting<'w>>,
    callees: &Callees,
    labelled: &LabelledCalls<'_>,
) -> SiteClaims {
    let mut out = SiteClaims::new();
    if claims.is_empty() {
        return out;
    }
    let sites: Vec<Waiting<'w>> = sites.into_iter().collect();
    let elsewhere = read_elsewhere(inputs, root, claims, &sites, callees);
    let reader = Reader {
        inputs,
        elsewhere: &elsewhere,
        root,
        labelled,
    };
    for site in sites {
        let Some(call) = callees.get(&site.at) else {
            continue;
        };
        if call.library_named {
            continue;
        }
        let (definition, caller) = match &call.reached {
            Reached::Definition { file, key } => ((file.clone(), key.clone()), true),
            Reached::NoFunction => match &call.holder {
                Some(holder) => ((site.at.0.clone(), holder.clone()), false),
                None => continue,
            },
            Reached::Unknown(_) => continue,
        };
        // The queue names a key's first definition in its file
        // ([`crate::claim_queue`]): occurrence 1.
        let Some(claim) = claims.get(&(definition.0.clone(), definition.1.clone(), 1)) else {
            continue;
        };
        let Some(answer) = claim
            .answer
            .as_ref()
            .filter(|_| claim.status == Status::Answered)
        else {
            continue;
        };
        if !matches!(answer.wire.as_str(), "sends" | "both") {
            continue;
        }
        let Some(fn_ir) = reader.function(&definition.0, &definition.1) else {
            continue;
        };
        let at_call = caller.then(|| reader.call_at(&site.at)).flatten();
        let scope = Scope {
            claim,
            function: fn_ir,
            caller: at_call,
        };
        let outcomes = answer
            .ops
            .iter()
            .map(|op| reader.op(&scope, op, &site))
            .collect();
        out.insert(
            site.at.clone(),
            SiteClaim {
                definition,
                holder: call
                    .holder
                    .as_ref()
                    .map(|holder| (site.at.0.clone(), holder.clone())),
                line: site.line,
                caller,
                outcomes,
            },
        );
    }
    out
}

/// The claim, its definition's body, and the call that fills its
/// parameters (none inside the wrapper).
struct Scope<'s> {
    claim: &'s HouseClaim,
    function: &'s FnIr,
    caller: Option<&'s CallIr>,
}

/// The claimed definitions' files the service's own inputs do not hold (a
/// wrapper of another package of the repository, which `waiting` reached),
/// read where they stand: the same reading the service's own files get. A
/// file outside the root, or one that does not read, is left out, and its
/// claims state nothing ([`crate::claim_queue::read_inside_root`]).
fn read_elsewhere(
    inputs: &RequestSummaryInputs,
    root: &Path,
    claims: &crate::house_claims::ClaimsBy<'_>,
    sites: &[Waiting<'_>],
    callees: &Callees,
) -> HashMap<PathBuf, FileIr> {
    let mut out: HashMap<PathBuf, FileIr> = HashMap::new();
    for site in sites {
        let Some(Reached::Definition { file, key }) =
            callees.get(&site.at).map(|call| &call.reached)
        else {
            continue;
        };
        let path = file
            .split('/')
            .fold(root.to_path_buf(), |path, part| path.join(part));
        if inputs.files.contains_key(&path)
            || out.contains_key(&path)
            || !claims.contains_key(&(file.clone(), key.clone(), 1))
        {
            continue;
        }
        if let Some(text) = crate::claim_queue::read_inside_root(root, file)
            && let Some(ir) = super::file_ir_of(&path, &text)
        {
            out.insert(path, ir);
        }
    }
    out
}

struct Reader<'r> {
    inputs: &'r RequestSummaryInputs,
    /// Files of the repository the service holds none of
    /// ([`read_elsewhere`]).
    elsewhere: &'r HashMap<PathBuf, FileIr>,
    root: &'r Path,
    labelled: &'r LabelledCalls<'r>,
}

/// A slot read: its pieces, or why it is not read.
enum Read {
    Pieces(Vec<Piece>),
    /// The caller writes nothing there: it leaves the argument out, or its
    /// object states the key absent.
    Absent,
    Retyped,
    Unread,
    /// The quote is not where the answer says ([`Refused::QuoteMoved`]).
    Moved,
}

impl<'r> Reader<'r> {
    fn path(&self, file: &str) -> PathBuf {
        file.split('/')
            .fold(self.root.to_path_buf(), |path, part| path.join(part))
    }

    fn file(&self, file: &str) -> Option<&'r FileIr> {
        self.ir_at(&self.path(file))
    }

    /// The reading of the file at `path`: the service's own, else one read
    /// where it stands.
    fn ir_at(&self, path: &Path) -> Option<&'r FileIr> {
        self.inputs
            .files
            .get(path)
            .or_else(|| self.elsewhere.get(path))
    }

    fn function(&self, file: &str, key: &str) -> Option<&'r FnIr> {
        self.file(file)?.functions.get(key)
    }

    /// The call written at `at` (repo-relative file, SWC span).
    fn call_at(&self, at: &At) -> Option<&'r CallIr> {
        let ir = self.file(&at.0)?;
        calls_of(ir)
            .into_iter()
            .find(|call| call.site.span_start == at.1 && call.site.span_end == at.2)
    }

    fn op(&self, scope: &Scope<'_>, op: &Op, site: &Waiting<'_>) -> OpOutcome {
        let kind = match op.protocol.as_str() {
            "http" => "http",
            "socket" => "socket_event",
            "message" => "topic",
            _ => return Err(Refused::ProtocolNotAsked),
        };
        let side = match op.op.as_str() {
            "request" | "send" | "execute" => RowSide::Call,
            _ => return Err(Refused::ServingHelperLater),
        };
        // The sink quote must still be where the answer says, at a caller as
        // inside. Inside the wrapper an op stands only at the call its sink
        // quote is: a wrapper that sends twice states each op once, at its
        // own call.
        match op.sink.as_ref() {
            Some(sink) => match self.find(&self.quote_file(scope, sink), sink) {
                None => return Err(Refused::QuoteMoved),
                Some((start, _)) => {
                    if scope.caller.is_none()
                        && !(self.quote_file(scope, sink) == site.at.0
                            && start + SWC_SPAN_BASE == site.at.1)
                    {
                        return Err(Refused::OtherSink);
                    }
                }
            },
            None if scope.caller.is_none() => return Err(Refused::OtherSink),
            None => {}
        }
        let name = match op.name.as_ref().map(|slot| self.slot(scope, slot)) {
            Some(Read::Pieces(pieces)) => pieces,
            Some(Read::Retyped) => return Err(Refused::RetypedSlot),
            Some(Read::Moved) => return Err(Refused::QuoteMoved),
            Some(Read::Unread | Read::Absent) | None => return Err(Refused::NameNotWire),
        };
        let base = match op.base.as_ref().map(|slot| self.slot(scope, slot)) {
            Some(Read::Pieces(pieces)) => Some(pieces),
            Some(Read::Retyped) => return Err(Refused::RetypedSlot),
            Some(Read::Moved) => return Err(Refused::QuoteMoved),
            // A base slot nothing reads, or one the caller leaves out with
            // no default the wrapper writes, is an unresolved value before
            // the name: stored and shown, never paired, never "no base".
            Some(Read::Unread | Read::Absent) => Some(vec![Piece::Unknown]),
            // No base slot at all: the name is read as it is written.
            None => None,
        };
        let mut pieces = merged(joined(base, name));
        // A piece still a parameter is a value no caller filled. Inside the
        // wrapper that is no row. At a caller it is the caller's own
        // enclosing parameter, an ordinary path parameter where it fills a
        // whole segment: the target is rendered as the walk renders any
        // other, and withheld only when that path holds no literal text.
        let has_parameter = pieces.iter().any(Piece::is_parameter);
        if has_parameter {
            if scope.caller.is_none() || kind != "http" {
                return Err(Refused::ParameterUnfilled);
            }
            // A parameter that opens the name is the base, an injected value.
            if pieces.len() > 1
                && let Some(first) = pieces.first_mut()
                && let Some(name) = first.parameter_name().map(str::to_string)
            {
                *first = Piece::Opaque {
                    text: name,
                    end: Root::Hole(super::HoleReason::UnreadExpression),
                    link: None,
                };
            }
        }
        // A base slot nothing read (the placeholder above) states no origin:
        // it is the one opening `stated_base` is not asked about.
        let unread_first = matches!(pieces.first(), Some(Piece::Unknown));
        if unread_first && let Some(first) = pieces.first_mut() {
            // Written as the one value nothing reads, as a row keyed on an
            // opaque base is.
            *first = Piece::Opaque {
                text: "base".to_string(),
                end: Root::Hole(super::HoleReason::UnreadExpression),
                link: None,
            };
        }
        if kind != "http" {
            let Some(text) = literal_text(&pieces) else {
                return Err(Refused::NameNotWire);
            };
            let (key, name_scope) = crate::site_rows::key_of(
                kind,
                text,
                None,
                None,
                site.label.and_then(|label| label.side.as_deref()),
                side,
                None,
                false,
            )
            .ok_or(Refused::NameNotWire)?;
            // A message or socket name is text the source writes whole: no
            // base, nothing unresolved in it.
            return Ok(ClaimRow {
                key,
                side,
                name_scope,
                base: None,
                mark: ClaimMark {
                    definition: scope.claim.definition.clone(),
                    base: BaseRead::Literal,
                },
            });
        }
        if site.kind.is_some_and(|kind| kind != "http") {
            return Err(Refused::NameNotWire);
        }
        let target = literal_text(&pieces)
            .filter(|text| text.starts_with('/') || text.contains("://"))
            .or_else(|| super::render_target(&pieces))
            .or_else(|| with_literal_origin(&pieces))
            // A URL that is one value nothing reads, written as every other
            // row writes one: it pairs with nothing.
            .or_else(|| match pieces.as_slice() {
                [Piece::Opaque { text, .. }] if !has_parameter => Some(format!("${{{text}}}")),
                _ => None,
            })
            .ok_or(if has_parameter {
                Refused::ParameterUnfilled
            } else {
                Refused::NameNotWire
            })?;
        // Rule (b): a method the code proves, or no row. The sink's default
        // only where the code writes no method: the caller leaves the
        // argument out (and the wrapper writes no default), or its object
        // states the key absent; or the answer names no slot and the sink
        // call itself writes none. A method written as something nothing
        // reads, a word that is no method, or a parameter read inside the
        // wrapper is no method, and the op is withheld.
        let method = match op.method.as_ref() {
            Some(slot @ (Slot::Param(_) | Slot::Quote(_) | Slot::Pieces { .. })) => {
                match self.slot(scope, slot) {
                    Read::Pieces(pieces) => literal_text(&pieces)
                        .filter(|text| crate::type_manifest::is_http_method(text)),
                    Read::Absent if slot.default_text() == Some(DEFAULT_NOT_WRITTEN) => {
                        self.sink_default(scope, op.sink.as_ref(), false)
                    }
                    Read::Retyped => return Err(Refused::RetypedSlot),
                    Read::Moved => return Err(Refused::QuoteMoved),
                    Read::Absent | Read::Unread => None,
                }
            }
            Some(Slot::Other(_)) => return Err(Refused::RetypedSlot),
            Some(slot @ Slot::Default { .. }) => (slot.default_text() == Some(DEFAULT_NOT_WRITTEN))
                .then(|| self.sink_default(scope, op.sink.as_ref(), true))
                .flatten(),
            Some(Slot::TypeArgument { .. }) => None,
            None => self.sink_default(scope, op.sink.as_ref(), true),
        }
        .ok_or(Refused::MethodUnread)?;
        let leading = match pieces.first() {
            Some(Piece::Opaque { end, .. }) => Some(end),
            _ => None,
        };
        let base = crate::call_base::stated_base(
            &target,
            leading,
            &Default::default(),
            &Default::default(),
        );
        // The mark reads what `row.base` reads, so the two cannot disagree.
        let mark = ClaimMark {
            definition: scope.claim.definition.clone(),
            base: base_read(&pieces, base.as_ref().filter(|_| !unread_first)),
        };
        Ok(ClaimRow {
            key: crate::operation::OperationKey::http(&method, target),
            side,
            name_scope: None,
            base,
            mark,
        })
    }

    /// The file a quote is in: its own, else the definition's.
    fn quote_file(&self, scope: &Scope<'_>, quote: &Quote) -> String {
        quote
            .file
            .clone()
            .unwrap_or_else(|| scope.claim.definition.file.clone())
    }

    /// The method the sink's own label states as its default (rule (b)):
    /// only where the sink quote is a labelled call whose label states one,
    /// and, with `unwritten`, where that call itself writes no method at the
    /// label's method slot.
    fn sink_default(
        &self,
        scope: &Scope<'_>,
        sink: Option<&Quote>,
        unwritten: bool,
    ) -> Option<String> {
        let sink = sink?;
        let file = self.quote_file(scope, sink);
        let (start, _) = self.find(&file, sink)?;
        let span_start = start + SWC_SPAN_BASE;
        let label = self.labelled.get(&(file.clone(), span_start))?;
        let method = label.method.as_ref()?;
        if unwritten && let Some(slot) = &method.from {
            let ir = self.file(&file)?;
            let call = calls_of(ir)
                .into_iter()
                .find(|call| call.site.span_start == span_start)?;
            let absent = match (call.args.get(slot.arg), slot.key.as_deref()) {
                (None, _) => true,
                (Some(Value::Obj(object)), Some(key)) => object.key(key) == super::KeyState::Absent,
                _ => false,
            };
            if !absent {
                return None;
            }
        }
        method.default.clone()
    }

    /// Where `quote` is in `file`: its byte offsets, from the occurrence the
    /// answer names (the first when none). With `in_function`, only matches
    /// inside a function of that name (its last segment: `send` for
    /// `DirectTransport.send`) count, so an identical text added elsewhere in
    /// the file never moves the read; with none there, the quote is not
    /// found.
    fn find(&self, file: &str, quote: &Quote) -> Option<(u32, u32)> {
        let text = std::fs::read_to_string(self.path(file)).ok()?;
        let wanted = quote.quote.trim();
        if wanted.is_empty() {
            return None;
        }
        let within: Option<Vec<(usize, usize)>> = match quote.in_function.as_deref() {
            Some(name) => {
                let name = name.rsplit('.').next().unwrap_or(name);
                Some(function_spans(&self.path(file), &text, name))
            }
            None => None,
        };
        let occurrence = quote.occurrence.unwrap_or(1).max(1) as usize;
        // Whitespace-tolerant, by the matcher the type track reads quotes with.
        let pattern = crate::engine::type_compat_v2::type_places::quote_pattern(wanted)?;
        let found = pattern
            .find_iter(&text)
            .filter(|found| {
                within.as_ref().is_none_or(|spans| {
                    spans
                        .iter()
                        .any(|(lo, hi)| *lo <= found.start() && found.end() <= *hi)
                })
            })
            .nth(occurrence - 1)?;
        Some((
            u32::try_from(found.start()).ok()?,
            u32::try_from(found.end()).ok()?,
        ))
    }

    fn slot(&self, scope: &Scope<'_>, slot: &Slot) -> Read {
        match slot {
            Slot::Pieces { pieces } => {
                let mut out = Vec::new();
                for piece in pieces {
                    match self.slot(scope, piece) {
                        Read::Pieces(read) => out.extend(read),
                        other => return other,
                    }
                }
                Read::Pieces(out)
            }
            Slot::Param(param) => self.param(scope, param),
            Slot::Quote(quote) => self.quote(scope, quote),
            // A type argument names a type, never a wire value.
            Slot::TypeArgument { .. } | Slot::Default { .. } => Read::Unread,
            Slot::Other(_) => Read::Retyped,
        }
    }

    /// The caller's argument a parameter slot names; inside the wrapper, the
    /// parameter itself.
    fn param(&self, scope: &Scope<'_>, slot: &ParamSlot) -> Read {
        let Some(name) = scope
            .function
            .param_names
            .iter()
            .find(|name| name.key.0 == slot.param)
        else {
            return Read::Unread;
        };
        let Some(caller) = scope.caller else {
            return Read::Pieces(vec![Piece::Param(name.index, slot.param.clone())]);
        };
        // A spread argument may fill any position after it.
        if caller.spread_from.is_some_and(|from| from <= name.index) {
            return Read::Unread;
        }
        // Left out by the caller: the default the wrapper writes for that
        // key, as the summaries read it, else nothing is written there.
        let keys: Vec<&String> = name.keys.iter().chain(slot.key.iter()).collect();
        let absent = || match keys.as_slice() {
            [key] => scope
                .function
                .key_defaults
                .get(&(name.index, (*key).clone()))
                .map_or(Read::Absent, |pieces| Read::Pieces(pieces.clone())),
            _ => Read::Absent,
        };
        let Some(mut value) = caller.args.get(name.index) else {
            return absent();
        };
        for key in &keys {
            let Value::Obj(object) = value else {
                return Read::Unread;
            };
            match object.key(key) {
                super::KeyState::Known(inner) => value = inner,
                super::KeyState::Absent => return absent(),
                _ => return Read::Unread,
            }
        }
        match value {
            Value::Str(pieces) if !pieces.is_empty() => Read::Pieces(pieces.clone()),
            _ => Read::Unread,
        }
    }

    /// A quote, read as the summaries read the expression it is.
    fn quote(&self, scope: &Scope<'_>, quote: &Quote) -> Read {
        let file = self.quote_file(scope, quote);
        let Some((start, end)) = self.find(&file, quote) else {
            return Read::Moved;
        };
        let text = quote.quote.trim();
        if let Some(literal) = string_literal(text) {
            return Read::Pieces(vec![Piece::Lit(literal)]);
        }
        let Some(ir) = self.file(&file) else {
            return Read::Unread;
        };
        let at = (ir.source_start + start, ir.source_start + end);
        if let Some(pieces) = ir.arg_pieces.get(&at) {
            return Read::Pieces(self.filled(scope, &file, pieces));
        }
        // Text inside a string or template the summaries read: the quote is
        // that text where the narrowest expression around it is a string or
        // template literal, the quote sits in its written text (outside every
        // `${…}`), and the summaries read that text as written.
        if let Some(((lo, hi), pieces)) = ir
            .arg_pieces
            .iter()
            .filter(|((lo, hi), _)| *lo <= at.0 && at.1 <= *hi)
            .min_by_key(|((lo, hi), _)| hi - lo)
            && let Ok(source) = std::fs::read_to_string(self.path(&file))
            && let Some(around) =
                source.get((lo - ir.source_start) as usize..(hi - ir.source_start) as usize)
            && in_written_text(around, (at.0 - lo) as usize, text.len())
            && pieces
                .iter()
                .any(|piece| matches!(piece, Piece::Lit(written) if written.contains(text)))
        {
            return Read::Pieces(vec![Piece::Lit(text.to_string())]);
        }
        if is_identifier(text)
            && let Some(literal) = self.constant(&file, text)
        {
            return Read::Pieces(vec![Piece::Lit(literal)]);
        }
        Read::Unread
    }

    /// `pieces`, read in `file`, with the definition's own parameters filled
    /// from the caller where the pieces are read inside the definition.
    fn filled(&self, scope: &Scope<'_>, file: &str, pieces: &[Piece]) -> Vec<Piece> {
        let inside = file == scope.claim.definition.file;
        let mut out = Vec::new();
        for piece in pieces {
            match piece {
                Piece::Param(index, name)
                    if inside
                        && scope.function.param_names.iter().any(|param| {
                            param.index == *index && param.keys.is_empty() && param.key.0 == *name
                        }) =>
                {
                    match self.param(
                        scope,
                        &ParamSlot {
                            param: name.clone(),
                            key: None,
                            default: None,
                        },
                    ) {
                        Read::Pieces(read) => out.extend(read),
                        _ => out.push(Piece::Unknown),
                    }
                }
                other => out.push(other.clone()),
            }
        }
        out
    }

    /// The text the constant `name`, read in `file`, holds: the file's own,
    /// or the one an import of it names.
    fn constant(&self, file: &str, name: &str) -> Option<String> {
        let importer = self.path(file);
        let (declared_in, declared) = match self.inputs.bindings.declaration(&importer, name) {
            Some((path, declared)) => (path.to_path_buf(), declared.to_string()),
            None => (importer, name.to_string()),
        };
        let ir = self.ir_at(&declared_in)?;
        match ir.names.get(&declared)? {
            super::library_sites::NameValue::Text(pieces) => pieces
                .iter()
                .map(|piece| match piece {
                    super::library_sites::TextPiece::Lit(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect(),
            _ => None,
        }
    }
}

/// The base before the name, unless the name already opens with an origin
/// or a value.
fn joined(base: Option<Vec<Piece>>, name: Vec<Piece>) -> Vec<Piece> {
    let Some(base) = base else {
        return name;
    };
    let opens_with_origin = match name.first() {
        Some(Piece::Lit(text)) => text.contains("://") || text.starts_with("//"),
        Some(Piece::Opaque { .. }) => true,
        _ => false,
    };
    if opens_with_origin || base.is_empty() {
        return name;
    }
    let mut out = base;
    let base_slash = matches!(out.last(), Some(Piece::Lit(text)) if text.ends_with('/'));
    let name_slash = matches!(name.first(), Some(Piece::Lit(text)) if text.starts_with('/'));
    let mut name = name;
    match (base_slash, name_slash) {
        (true, true) => {
            if let Some(Piece::Lit(text)) = name.first_mut() {
                text.remove(0);
            }
        }
        (false, false) => out.push(Piece::Lit("/".to_string())),
        _ => {}
    }
    out.extend(name);
    merged(out)
}

/// A URL that opens with a literal origin (`https://host/path…`) and holds
/// values after it, written as [`super::render_target`] writes the path
/// after that origin.
fn with_literal_origin(pieces: &[Piece]) -> Option<String> {
    let Some(Piece::Lit(first)) = pieces.first() else {
        return None;
    };
    let (scheme, rest) = first.split_once("://")?;
    let slash = rest.find('/')?;
    let origin = format!("{scheme}://{}", &rest[..slash]);
    let mut path = vec![Piece::Lit(rest[slash..].to_string())];
    path.extend(pieces[1..].iter().cloned());
    Some(format!("{origin}{}", super::render_target(&path)?))
}

/// Adjacent literal pieces joined.
fn merged(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for piece in pieces {
        match (out.last_mut(), piece) {
            (Some(Piece::Lit(last)), Piece::Lit(text)) => last.push_str(&text),
            (_, piece) => out.push(piece),
        }
    }
    out
}

/// How the name's base reads (rule (a)): the literal cases from the pieces,
/// and a value the resolver read as an expression from `stated`, the one
/// reading `row.base` carries ([`crate::call_base::stated_base`]): an
/// environment read is `env`, any other is `injected`. `stated` is `None`
/// for a base nothing read.
fn base_read(pieces: &[Piece], stated: Option<&crate::call_base::CallBaseResolution>) -> BaseRead {
    use crate::call_base::CallBaseKind;
    match pieces.first() {
        Some(Piece::Lit(text)) if text.contains("://") || text.starts_with("//") => {
            BaseRead::Literal
        }
        Some(Piece::Lit(text)) if text.starts_with('/') => BaseRead::Relative,
        Some(Piece::Opaque { .. }) => match stated.map(|base| base.kind) {
            Some(CallBaseKind::Env) => BaseRead::Env,
            Some(CallBaseKind::Injected) => BaseRead::Injected,
            Some(CallBaseKind::Relative) | None => BaseRead::Unresolved,
        },
        // Text with no scheme and no host states no origin; nothing read.
        _ => BaseRead::Unresolved,
    }
}

/// The byte spans of every function in `text` (the source of `path`) whose
/// name is `name`: a function declaration, a method of a class or an object,
/// or a binding or class field holding a function. Empty when the file does
/// not parse.
fn function_spans(path: &Path, text: &str, name: &str) -> Vec<(usize, usize)> {
    use swc_common::{FileName, SourceMap, Spanned, sync::Lrc};
    use swc_ecma_ast::*;
    use swc_ecma_visit::{Visit, VisitWith};

    struct Named<'n> {
        name: &'n str,
        spans: Vec<(usize, usize)>,
    }
    impl Named<'_> {
        fn note(&mut self, span: swc_common::Span) {
            let lo = span.lo.0.saturating_sub(SWC_SPAN_BASE) as usize;
            let hi = span.hi.0.saturating_sub(SWC_SPAN_BASE) as usize;
            self.spans.push((lo, hi));
        }
        fn is(&self, key: &PropName) -> bool {
            match key {
                PropName::Ident(ident) => ident.sym == *self.name,
                PropName::Str(text) => text.value == *self.name,
                _ => false,
            }
        }
    }
    impl Visit for Named<'_> {
        fn visit_fn_decl(&mut self, decl: &FnDecl) {
            if decl.ident.sym == *self.name {
                self.note(decl.span());
            }
            decl.visit_children_with(self);
        }
        fn visit_class_method(&mut self, method: &ClassMethod) {
            if self.is(&method.key) {
                self.note(method.span);
            }
            method.visit_children_with(self);
        }
        fn visit_private_method(&mut self, method: &PrivateMethod) {
            if method.key.name == *self.name {
                self.note(method.span);
            }
            method.visit_children_with(self);
        }
        fn visit_constructor(&mut self, constructor: &Constructor) {
            if self.name == "constructor" {
                self.note(constructor.span);
            }
            constructor.visit_children_with(self);
        }
        fn visit_method_prop(&mut self, method: &MethodProp) {
            if self.is(&method.key) {
                self.note(method.span());
            }
            method.visit_children_with(self);
        }
        fn visit_key_value_prop(&mut self, prop: &KeyValueProp) {
            if self.is(&prop.key) && matches!(&*prop.value, Expr::Arrow(_) | Expr::Fn(_)) {
                self.note(prop.span());
            }
            prop.visit_children_with(self);
        }
        fn visit_class_prop(&mut self, prop: &ClassProp) {
            if self.is(&prop.key)
                && prop
                    .value
                    .as_deref()
                    .is_some_and(|value| matches!(value, Expr::Arrow(_) | Expr::Fn(_)))
            {
                self.note(prop.span);
            }
            prop.visit_children_with(self);
        }
        fn visit_var_declarator(&mut self, declarator: &VarDeclarator) {
            if let Pat::Ident(binding) = &declarator.name
                && binding.id.sym == *self.name
                && declarator
                    .init
                    .as_deref()
                    .is_some_and(|init| matches!(init, Expr::Arrow(_) | Expr::Fn(_)))
            {
                self.note(declarator.span);
            }
            declarator.visit_children_with(self);
        }
    }

    let source_map: Lrc<SourceMap> = Default::default();
    let Ok(module) = crate::parser::try_parse_source(
        path,
        FileName::Real(path.to_path_buf()),
        text.to_string(),
        &source_map,
        None,
    ) else {
        return Vec::new();
    };
    let mut named = Named {
        name,
        spans: Vec::new(),
    };
    module.visit_with(&mut named);
    named.spans
}

/// The text, when every piece is text the source writes.
fn literal_text(pieces: &[Piece]) -> Option<String> {
    let text: String = pieces
        .iter()
        .map(|piece| match piece {
            Piece::Lit(text) => Some(text.as_str()),
            _ => None,
        })
        .collect::<Option<String>>()?;
    (!text.is_empty()).then_some(text)
}

/// The text a quoted string literal (`"…"`, `'…'`, or a template with no
/// value in it) writes.
fn string_literal(quote: &str) -> Option<String> {
    let mut chars = quote.chars();
    let open = chars.next()?;
    if !matches!(open, '"' | '\'' | '`') || quote.len() < 2 || !quote.ends_with(open) {
        return None;
    }
    let inner = &quote[1..quote.len() - 1];
    if inner.contains(open) || inner.contains('\\') || (open == '`' && inner.contains("${")) {
        return None;
    }
    Some(inner.to_string())
}

/// Whether the `len` bytes at `at` of `literal`, the source of a string or
/// template literal, are its written text: inside its quotes and outside
/// every `${…}` it holds.
fn in_written_text(literal: &str, at: usize, len: usize) -> bool {
    let bytes = literal.as_bytes();
    let Some(&open) = bytes.first() else {
        return false;
    };
    if !matches!(open, b'"' | b'\'' | b'`') || at == 0 || at + len >= bytes.len() {
        return false;
    }
    let mut depth = 0usize;
    let mut index = 1;
    while index < at + len {
        match bytes[index] {
            b'\\' => index += 1,
            b'$' if open == b'`' && depth == 0 && bytes.get(index + 1) == Some(&b'{') => {
                depth = 1;
                index += 1;
            }
            b'{' if depth > 0 => depth += 1,
            b'}' if depth > 0 => depth -= 1,
            _ => {}
        }
        if index >= at && depth > 0 {
            return false;
        }
        index += 1;
    }
    depth == 0
}

fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_' || first == '$')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// Every call written in `ir`, at any depth.
fn calls_of(ir: &FileIr) -> Vec<&CallIr> {
    fn walk<'f>(body: &'f FnIr, out: &mut Vec<&'f CallIr>) {
        out.extend(body.read_calls().map(|(call, _)| call));
        for inner in body.nested.iter().chain(&body.detached) {
            walk(inner, out);
        }
    }
    let mut out = Vec::new();
    walk(&ir.module_level, &mut out);
    for body in ir.functions.values() {
        walk(body, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rule (a): text inside a string or template is the quote's value only
    /// where it is written text, never inside a `${…}`.
    #[test]
    fn a_quote_is_written_text_only_outside_every_interpolation() {
        let template = "`${region}/region/status`";
        let inside = template.find("region").unwrap();
        let written = template.rfind("region").unwrap();
        assert!(!in_written_text(template, inside, "region".len()));
        assert!(in_written_text(template, written, "region".len()));
        assert!(in_written_text("\"/v1/audit/\"", 1, "/v1/audit/".len()));
        // Not a string or template: no text is written.
        assert!(!in_written_text("base + path", 0, 4));
    }

    /// A literal origin before a path holding a value is written as the
    /// summaries write the path, after that origin.
    #[test]
    fn a_literal_origin_keeps_the_values_after_it() {
        let pieces = vec![
            Piece::Lit("https://a.test/v1/orders/".to_string()),
            Piece::Param(0, "id".to_string()),
        ];
        assert_eq!(
            with_literal_origin(&pieces).as_deref(),
            Some("https://a.test/v1/orders/${id}")
        );
        assert_eq!(with_literal_origin(&[Piece::Lit("/v1".to_string())]), None);
    }

    /// A quoted literal is its text; anything with a value in it is not.
    #[test]
    fn a_quoted_literal_is_its_text() {
        assert_eq!(string_literal("\"POST\"").as_deref(), Some("POST"));
        assert_eq!(string_literal("'/a'").as_deref(), Some("/a"));
        assert_eq!(string_literal("`/a`").as_deref(), Some("/a"));
        assert_eq!(string_literal("`/a/${id}`"), None);
        assert_eq!(string_literal("API_BASE"), None);
    }

    /// Rule (a): a base joins a name that opens with no origin; the base the
    /// name reads as is its first piece's.
    #[test]
    fn a_base_joins_a_path_and_reads_as_its_first_piece() {
        let lit = |text: &str| Piece::Lit(text.to_string());
        let joined_pieces = joined(Some(vec![lit("https://a.test/")]), vec![lit("/v1/x")]);
        assert_eq!(joined_pieces, vec![lit("https://a.test/v1/x")]);
        assert_eq!(base_read(&joined_pieces, None), BaseRead::Literal);
        assert_eq!(base_read(&[lit("/v1/x")], None), BaseRead::Relative);
        let env = Piece::Opaque {
            text: "process.env.API".to_string(),
            end: Root::Env {
                written: "process.env.API".to_string(),
                name: "API".to_string(),
                fallback: None,
            },
            link: None,
        };
        let stated = |piece: &Piece, target: &str| {
            let end = match piece {
                Piece::Opaque { end, .. } => Some(end),
                _ => None,
            };
            crate::call_base::stated_base(target, end, &Default::default(), &Default::default())
        };
        assert_eq!(
            base_read(
                &[env.clone(), lit("/x")],
                stated(&env, "${process.env.API}/x").as_ref()
            ),
            BaseRead::Env
        );
        // A value read as an expression and not as a value is injected;
        // the same pieces with nothing stated read unresolved.
        let field = Piece::Opaque {
            text: "this.baseUrl".to_string(),
            end: Root::Hole(crate::request_summary::HoleReason::UnreadExpression),
            link: None,
        };
        let pieces = [field.clone(), lit("/x")];
        assert_eq!(
            base_read(&pieces, stated(&field, "${this.baseUrl}/x").as_ref()),
            BaseRead::Injected
        );
        assert_eq!(base_read(&pieces, None), BaseRead::Unresolved);
        // A name that already opens with a value keeps it.
        assert_eq!(
            joined(Some(vec![lit("https://b.test")]), vec![env.clone()]),
            vec![env]
        );
        assert_eq!(base_read(&[Piece::Unknown], None), BaseRead::Unresolved);
        // Text with no scheme and no host is no literal origin.
        assert_eq!(base_read(&[lit("orders/1")], None), BaseRead::Unresolved);
        assert_eq!(base_read(&[lit("//cdn.test/a")], None), BaseRead::Literal);
    }

    /// A quote reads any run of whitespace as one, by the type track's
    /// matcher; one that occurs twice under that tolerance is told apart by
    /// its occurrence.
    #[test]
    fn a_quote_is_found_across_whitespace_and_counted_by_occurrence() {
        let source = "f(\n    a,\n  b)\nf(\n a,\n b)\n";
        let pattern =
            crate::engine::type_compat_v2::type_places::quote_pattern("f(\n a,\n  b)").unwrap();
        let found: Vec<_> = pattern.find_iter(source).map(|m| m.start()).collect();
        assert_eq!(found, vec![0, source.rfind("f(").unwrap()]);
    }
}
