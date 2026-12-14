//! The request shape one call states: the HTTP method, and whether the
//! request carries a body.
//!
//! The method is a structural fact of the request call, so it is read off the
//! AST rather than asked for. What is read is deliberately narrow:
//!
//! - A call counts as a REQUEST only on a structural signature — an HTTP-verb
//!   callee property (`client.post(...)`), or an object-literal argument
//!   carrying at least one of `method` / `headers` / `body` / `data`, which is
//!   the shape of a request-options bag in any client library. Response
//!   handling on the same module (`response.json()`, `response.text()`) raises
//!   an HTTP candidate too, and must not be mistaken for a second request with
//!   an unreadable method.
//! - A request whose method is not a literal (`fetch(url, { method })` — the
//!   caller parameterizes it, so the SITE's argument is the real method) is
//!   `Unreadable`.
//! - So is a bag whose method a spread or a computed key may write
//!   (`fetch(url, { ...init, headers })`): an entry overwrites the ones before
//!   it, so only a `method` written after every such entry is read, and the
//!   verb a call is spelled with still counts (carrick#1603).
//!
//! No library, framework or package name appears anywhere in here — the rules
//! are the shape of the syntax, not a list of clients.

use swc_ecma_ast::*;

use crate::type_manifest::{is_http_method, normalize_manifest_method};

/// The request a wrapper module issues, as far as it can be read off the AST.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrapperRequestShape {
    /// Normalized (uppercase) HTTP method every request in the module uses.
    pub method: String,
    /// Whether the request carries a body: `Some(true)` / `Some(false)` when
    /// the argument list settles it, `None` when it does not. Only a definite
    /// `Some(false)` is acted on downstream, so an unreadable argument list
    /// never deletes a real payload anchor.
    pub has_body: Option<bool>,
}

/// What one candidate call site says about the module's request shape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RequestShapeSignal {
    /// Not a request at all (no request-options bag, no HTTP-verb callee) —
    /// contributes nothing. Response handling lands here.
    #[default]
    NotARequest,
    /// A request whose method cannot be read as a literal. Poisons the module:
    /// the wrapper parameterizes its method, so only the call site knows it.
    Unreadable,
    /// A request with a literal method.
    Known(WrapperRequestShape),
}

/// The HTTP-verb callee properties a request may be spelled with
/// (`client.post(url, body)`). `is_http_method` is the single definition of
/// what an HTTP method is; `connect`/`trace` are excluded because a bare
/// `.connect(...)` is overwhelmingly a transport/database call, not a request.
pub(crate) fn verb_from_callee_property(prop: Option<&str>) -> Option<String> {
    let prop = prop?;
    let upper = prop.to_uppercase();
    if matches!(
        upper.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
    ) {
        Some(upper)
    } else {
        None
    }
}

/// The literal string an expression evaluates to, or `None` when it is not a
/// literal (an identifier, a member expression, an interpolated template).
pub(crate) fn literal_string(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Lit(Lit::Str(s)) => Some(s.value.to_string_lossy().into_owned()),
        Expr::Tpl(tpl) if tpl.exprs.is_empty() && tpl.quasis.len() == 1 => {
            Some(tpl.quasis[0].raw.to_string())
        }
        Expr::Paren(paren) => literal_string(&paren.expr),
        Expr::TsAs(as_expr) => literal_string(&as_expr.expr),
        Expr::TsConstAssertion(assertion) => literal_string(&assertion.expr),
        _ => None,
    }
}

/// The property name of an object-literal member, when it is a plain key.
pub(crate) fn prop_key_name(prop: &PropOrSpread) -> Option<String> {
    let PropOrSpread::Prop(prop) = prop else {
        return None;
    };
    let key = match &**prop {
        Prop::KeyValue(kv) => &kv.key,
        Prop::Shorthand(ident) => return Some(ident.sym.to_string()),
        Prop::Method(method) => &method.key,
        Prop::Getter(getter) => &getter.key,
        Prop::Setter(setter) => &setter.key,
        Prop::Assign(_) => return None,
    };
    match key {
        PropName::Ident(ident) => Some(ident.sym.to_string()),
        PropName::Str(s) => Some(s.value.to_string_lossy().into_owned()),
        _ => None,
    }
}

/// The value expression of an object-literal member named `name`, or `None`
/// when the member is absent or a shorthand (`{ method }` — present, but its
/// value is a binding, not a literal).
pub(crate) fn prop_value<'a>(obj: &'a ObjectLit, name: &str) -> Option<Option<&'a Expr>> {
    for prop in &obj.props {
        if prop_key_name(prop).as_deref() != Some(name) {
            continue;
        }
        let PropOrSpread::Prop(prop) = prop else {
            continue;
        };
        return Some(match &**prop {
            Prop::KeyValue(kv) => Some(&*kv.value),
            _ => None,
        });
    }
    None
}

/// What a request-options bag says about one of its keys (`method`, `body`),
/// read the way the runtime builds the object: each entry overwrites the ones
/// before it.
#[derive(Debug, Clone, Copy)]
enum BagEntry<'a> {
    /// No entry in the bag can put the key in it.
    Absent,
    /// The key is the last entry that can: its value, or `None` when the key
    /// is not a plain `key: value` pair (`{ method }`, a getter).
    Written(Option<&'a Expr>),
    /// A spread, or a computed key, comes after every entry of the key, so the
    /// bag may carry a value the source does not state: `{ ...init, headers }`
    /// sends whatever `init` holds (carrick#1603).
    Open,
}

/// Read a bag's `key` as the last entry that can write one.
fn bag_entry<'a>(obj: &'a ObjectLit, key_name: &str) -> BagEntry<'a> {
    let mut stated = BagEntry::Absent;
    for entry in &obj.props {
        let PropOrSpread::Prop(prop) = entry else {
            stated = BagEntry::Open;
            continue;
        };
        if prop_key_name(entry).as_deref() == Some(key_name) {
            stated = BagEntry::Written(match &**prop {
                Prop::KeyValue(kv) => Some(&*kv.value),
                _ => None,
            });
            continue;
        }
        let key = match &**prop {
            Prop::KeyValue(kv) => Some(&kv.key),
            Prop::Method(method) => Some(&method.key),
            Prop::Getter(getter) => Some(&getter.key),
            Prop::Setter(setter) => Some(&setter.key),
            Prop::Shorthand(_) | Prop::Assign(_) => None,
        };
        if matches!(key, Some(PropName::Computed(_))) {
            stated = BagEntry::Open;
        }
    }
    stated
}

/// The method a request states, when a request-options bag was found.
///
/// `absent` answers for a bag with no entry that can write a method; the two
/// readers below differ there and nowhere else. A bag whose method a spread or
/// computed key may write states the verb the call is spelled with, and
/// otherwise nothing: `request_summary` reads an open bag the same way.
fn bag_verb(
    obj: &ObjectLit,
    verb: Option<String>,
    absent: impl FnOnce(Option<String>) -> Option<String>,
) -> Option<String> {
    match bag_entry(obj, "method") {
        // A `method` key whose value is not a string literal is the
        // parameterized wrapper: only the delegating site knows the method.
        BagEntry::Written(value) => {
            let normalized = normalize_manifest_method(&literal_string(value?)?);
            is_http_method(&normalized).then_some(normalized)
        }
        BagEntry::Open => verb,
        BagEntry::Absent => absent(verb),
    }
}

/// The body each call's request-options bag writes, by the call's span, in
/// `content` parsed on its own source map: the numbering a call row's span is
/// recorded in (carrick#5495).
///
/// A call that hands a helper its options (`wrapFetch(schema, url, { method:
/// "POST", body: JSON.stringify(task) })`) writes its request body there, as
/// the `body` the Fetch standard's request init names. A call is read when
/// exactly one of its arguments is an object literal shaped as a request
/// options bag ([`is_request_options`]) and that bag's last entry able to
/// write `body` is a plain `body: value` pair; the value's span is the
/// answer. A spread or computed key after it (`{ body, ...init }`), a
/// shorthand `{ body }`, two bags, or no `body` at all state none. `data`
/// (the body key of some clients' configs) is not read here.
pub(crate) fn options_body_spans(
    path: &std::path::Path,
    content: &str,
) -> std::collections::HashMap<(u32, u32), (u32, u32)> {
    use swc_ecma_visit::{Visit, VisitWith};

    struct Bodies(std::collections::HashMap<(u32, u32), (u32, u32)>);
    impl Visit for Bodies {
        fn visit_call_expr(&mut self, call: &CallExpr) {
            let mut bags = call.args.iter().filter_map(|arg| match &*arg.expr {
                Expr::Object(obj) if arg.spread.is_none() && is_request_options(obj) => Some(obj),
                _ => None,
            });
            if let (Some(bag), None) = (bags.next(), bags.next())
                && let BagEntry::Written(Some(value)) = bag_entry(bag, "body")
            {
                use swc_common::Spanned;
                let span = value.span();
                self.0
                    .insert((call.span.lo.0, call.span.hi.0), (span.lo.0, span.hi.0));
            }
            call.visit_children_with(self);
        }
    }

    let Some((_, module)) = crate::swc_scanner::parse_standalone_module(path, content) else {
        return std::collections::HashMap::new();
    };
    let mut bodies = Bodies(std::collections::HashMap::new());
    module.visit_with(&mut bodies);
    bodies.0
}

/// The method a request a function builds and returns states
/// (carrick#3470): the literal at `method`, GET where no entry can write one
/// (as `fetch` defaults), and `None` where a value nothing here reads, a
/// spread or a computed key may write it.
pub(crate) fn built_request_method(obj: &ObjectLit) -> Option<String> {
    bag_verb(obj, None, |_| Some("GET".to_string()))
}

/// Whether an object literal looks like a request-options bag: it carries at
/// least one of the four keys every HTTP client spells the same way.
pub(crate) fn is_request_options(obj: &ObjectLit) -> bool {
    obj.props.iter().any(|prop| {
        matches!(
            prop_key_name(prop).as_deref(),
            Some("method") | Some("headers") | Some("body") | Some("data")
        )
    })
}

/// The keys a response's init takes (`new Response(body, init)` and every
/// helper that builds a response the same way): the Fetch standard's
/// `ResponseInit`. The sidecar reads the same three for a route's response.
const RESPONSE_INIT_KEYS: &[&str] = &["headers", "status", "statusText"];

/// Whether an object literal could equally be a response's init: every entry
/// is a plain key a response's init takes, so nothing in it is a key only a
/// request carries (carrick#1986).
///
/// `{ headers }` passes [`is_request_options`] on `headers` alone, and so does
/// the init of a redirect: `redirect(path, { headers })` builds a response, it
/// sends nothing. A bag that names `method`, `body`, `data` or any other key
/// is not one, and neither is one with a spread or a computed key, which may
/// carry any key.
pub(crate) fn could_be_response_init(obj: &ObjectLit) -> bool {
    !obj.props.is_empty()
        && obj.props.iter().all(|entry| {
            let PropOrSpread::Prop(prop) = entry else {
                return false;
            };
            matches!(&**prop, Prop::KeyValue(_) | Prop::Shorthand(_))
                && prop_key_name(entry).is_some_and(|name| RESPONSE_INIT_KEYS.contains(&&*name))
        })
}

/// The request-options bag among a call's arguments: the one object literal
/// that carries a request-options key, whatever position it sits at and
/// whatever else the call is passed.
///
/// This used to require the bag to be the call's ONLY object literal, which
/// read a paginating helper — `page(Schema, url, { page, limit }, { method,
/// headers }, …)` — as not a request at all, while the same client's plain
/// helper one line below was read (carrick#675). A literal carrying none of
/// the four keys states nothing about the request, so it cannot make the one
/// that does ambiguous.
///
/// Two literals that BOTH carry a request-options key is still nothing this
/// reads: a payload spelled `{ body: … }` beside a bag spelled `{ headers: … }`
/// leaves which one configures the request a guess, and the call is dropped.
pub(crate) fn request_options_argument(call: &CallExpr) -> Option<(usize, &ObjectLit)> {
    let mut found: Option<(usize, &ObjectLit)> = None;
    for (index, arg) in call.args.iter().enumerate() {
        if arg.spread.is_some() {
            continue;
        }
        if let Expr::Object(obj) = &*arg.expr
            && is_request_options(obj)
        {
            if found.is_some() {
                return None;
            }
            found = Some((index, obj));
        }
    }
    found
}

/// Whether a verb-spelled call provably names no route (carrick#2384).
///
/// `store.delete("k")`, `cache.get(0)` and `map.set()` are spelled like a
/// request, and a store's or a map's `delete` is overwhelmingly one of them.
/// What a request sends to is a route or a URL, so a call whose first argument
/// is a literal with no `/` in it, or that has no first argument at all, is
/// not read as the request its spelling suggests; the caller counts it as a
/// request whose verb it cannot state. An argument the source does not spell
/// out (a binding, a member, a template with an interpolation) is not decided
/// here: a wrapper's `client.get(path)` forwards its caller's route.
///
/// Only [`call_request_verb`] applies it. [`call_request_shape`] feeds the
/// per-file propagation (carrick-cloud#386), which skips a module whose shape
/// is unreadable instead of letting it disagree, so an `Unreadable` there would
/// move rows that module used to hold back.
fn names_no_route(call: &CallExpr) -> bool {
    let Some(first) = call.args.first() else {
        return true;
    };
    if first.spread.is_some() {
        return false;
    }
    match &*first.expr {
        Expr::Lit(Lit::Str(text)) => !text.value.to_string_lossy().contains('/'),
        Expr::Lit(Lit::Num(_) | Lit::Bool(_) | Lit::Null(_)) => true,
        Expr::Tpl(tpl) => {
            tpl.exprs.is_empty() && tpl.quasis.iter().all(|quasi| !quasi.raw.contains('/'))
        }
        _ => false,
    }
}

/// Read what one call site says about its module's request shape.
///
/// `callee_property` is the property the call was made through (`post` in
/// `client.post(...)`), as the candidate scanner already recorded it.
pub fn call_request_shape(call: &CallExpr, callee_property: Option<&str>) -> RequestShapeSignal {
    let verb = verb_from_callee_property(callee_property);
    let options = request_options_argument(call);

    // Not request-shaped: no verb, no options bag. Response handling
    // (`response.json()`), config builders and everything else land here and
    // contribute nothing.
    if verb.is_none() && options.is_none() {
        return RequestShapeSignal::NotARequest;
    }

    // The method: an explicit literal in the options bag wins over the verb the
    // call was spelled with, because a client that accepts both is configured
    // by the bag.
    let method = match options {
        // No entry that can write a `method` at all. The verb the call was
        // spelled with is the method; without one this module's shape stays
        // unknown, even though a bag with no `method` is a GET everywhere it
        // is written.
        //
        // The two readers of that fact want different things. Here the fold
        // propagates a method AND a body-presence to delegating sites that
        // state no URL of their own, so a wrong `GET` also strips their
        // payload anchor, and the sites are only reachable through a module
        // whose other requests may disagree. `imported_request_member` reads
        // one member's own call, which has already stated a URL and a
        // request-options object beside it, so there the same absence is read
        // as the GET it is.
        Some((_, obj)) => bag_verb(obj, verb, |verb| verb),
        None => verb,
    };
    let Some(method) = method else {
        return RequestShapeSignal::Unreadable;
    };

    RequestShapeSignal::Known(WrapperRequestShape {
        method,
        has_body: body_presence(call, options),
    })
}

/// The request shape a call states when a request-options bag carrying no
/// `method` is read as the GET it is (carrick#1384).
///
/// [`call_request_shape`] deliberately answers `Unreadable` for that bag, and
/// the comment there says why: the module fold reading it also strips payload
/// anchors, so a wrong `GET` would delete a real one. This reader corrects only
/// the VERB, and only at a site that states none of its own, so the same
/// absence is read the way [`crate::imported_request_member`] reads it — a
/// request-options bag with no `method` and no payload is a GET.
///
/// A bag carrying a payload (`body`, `data`) and no method states no GET. A
/// body sent with no method is a verb something else supplies, and the same
/// keys are handed to calls that are not requests at all (`decode({ data })`,
/// `logger.info({ body })`), which the key alone cannot tell apart
/// (carrick#1624). Such a call reads as `Unreadable`, so a module holding one
/// states no verb: the pass fails closed rather than read the call as nothing
/// and take a verb from the module's other calls or its imports.
/// `imported_request_member` and `request_summary` read a payload with no
/// method the same way.
///
/// Everything else is identical, including which calls are requests at all: a
/// non-literal `method` is still the parameterized wrapper, and a call with
/// neither a verb nor an options bag is still not a request. So is how a spread
/// is read: a bag a spread may write a `method` into states no GET, because
/// the absence it would be read from is not in the source (carrick#1603).
pub fn call_request_verb(call: &CallExpr, callee_property: Option<&str>) -> RequestShapeSignal {
    let verb = verb_from_callee_property(callee_property);
    let options = request_options_argument(call);
    if verb.is_none() && options.is_none() {
        return RequestShapeSignal::NotARequest;
    }
    if verb.is_some() && options.is_none() && names_no_route(call) {
        return RequestShapeSignal::Unreadable;
    }
    let method = match options {
        // The difference from `call_request_shape`, and the whole reason this
        // exists: a bag that names no method and carries no payload sends a
        // GET.
        Some((_, obj)) => bag_verb(obj, verb, |verb| {
            verb.or_else(|| (!carries_payload(obj)).then(|| "GET".to_string()))
        }),
        None => verb,
    };
    let Some(method) = method else {
        return RequestShapeSignal::Unreadable;
    };
    RequestShapeSignal::Known(WrapperRequestShape {
        method,
        has_body: body_presence(call, options),
    })
}

/// Whether a request-options bag names a payload.
fn carries_payload(obj: &ObjectLit) -> bool {
    prop_value(obj, "body").is_some() || prop_value(obj, "data").is_some()
}

/// Whether the call carries a request body.
///
/// `Some(true)` when an options bag names one, or when a verb-spelled call
/// passes a positional payload after the URL. `Some(false)` when the argument
/// list is exhausted by the URL and an options bag that names no body.
/// `None` when neither is settled.
fn body_presence(call: &CallExpr, options: Option<(usize, &ObjectLit)>) -> Option<bool> {
    let positional = call.args.len();
    if let Some((index, obj)) = options {
        if carries_payload(obj) {
            return Some(true);
        }
        // Another object literal beside the bag is a payload or a parameter
        // record this does not model — `client.post(url, payload, config)` and
        // a paginating helper's page bag are the same argument list from here
        // (carrick#675). Neither is asserted: a wrong `Some(false)` would
        // delete a real payload anchor.
        if call.args.iter().enumerate().any(|(other, arg)| {
            other != index && arg.spread.is_none() && matches!(&*arg.expr, Expr::Object(_))
        }) {
            return None;
        }
        // A third argument beside the URL and the options bag is a payload this
        // does not model; only the plain `(url, options)` shape settles it.
        if positional <= index + 1 {
            return Some(false);
        }
        return None;
    }
    // Verb-spelled with no options bag: `client.get(url)` sends no body,
    // `client.post(url, payload)` does.
    match positional {
        0 | 1 => Some(false),
        _ => Some(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swc_scanner::SwcScanner;
    use std::path::PathBuf;

    /// The shape of the one request a module issues, over the HTTP candidates
    /// the gatekeeper raised for it: `None` when its method cannot be read.
    fn module_shape(content: &str) -> Option<WrapperRequestShape> {
        let scanner = SwcScanner::new();
        let result = scanner.scan_content(&PathBuf::from("client.ts"), content, &[], &[]);
        assert!(!result.parse_failed, "fixture must parse");
        result
            .candidates
            .iter()
            .find_map(|c| match &c.request_shape {
                RequestShapeSignal::NotARequest => None,
                RequestShapeSignal::Unreadable => Some(None),
                RequestShapeSignal::Known(shape) => Some(Some(shape.clone())),
            })
            .flatten()
    }

    /// carrick#5495: the body a call's options bag writes is the value of its
    /// last `body` entry, and only when nothing after it can overwrite it.
    #[test]
    fn the_body_an_options_bag_writes_is_its_last_body_value() {
        let content = "send(s, u, { method: \"POST\", body: JSON.stringify({ id }) });\n\
                       send(s, u, { method: \"POST\", headers: {} });\n\
                       send(s, u, { body: JSON.stringify(a), ...init });\n\
                       send(s, u, { method: \"POST\", body });\n\
                       send(s, { method: \"POST\" }, { body: b });\n\
                       send(s, u, { ...init, body: JSON.stringify(c) });\n";
        let bodies = options_body_spans(&PathBuf::from("client.ts"), content);
        let text = |(start, end): (u32, u32)| {
            content[(start - 1) as usize..(end - 1) as usize].to_string()
        };
        let mut read: Vec<(String, String)> = bodies
            .into_iter()
            .map(|(call, body)| (text(call), text(body)))
            .collect();
        read.sort();
        assert_eq!(
            read,
            vec![
                (
                    "send(s, u, { ...init, body: JSON.stringify(c) })".to_string(),
                    "JSON.stringify(c)".to_string()
                ),
                (
                    "send(s, u, { method: \"POST\", body: JSON.stringify({ id }) })".to_string(),
                    "JSON.stringify({ id })".to_string()
                ),
            ]
        );
    }

    #[test]
    fn a_hardcoded_method_is_read_off_the_options_bag() {
        // The carrick-cloud#386 shape: every request the wrapper issues is a
        // POST, and no delegating site says so.
        let shape = module_shape(
            r#"
export class Client {
  async load(id: string) {
    const response = await fetch(this.url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ id }),
    });
    return response.json();
  }
}
"#,
        );
        assert_eq!(
            shape,
            Some(WrapperRequestShape {
                method: "POST".to_string(),
                has_body: Some(true),
            })
        );
    }

    #[test]
    fn response_handling_does_not_poison_the_module() {
        // `response.json()` / `response.text()` raise HTTP candidates of their
        // own. Reading them as requests with an unreadable method would make
        // every real wrapper unknown — which is the whole population #386 is
        // about.
        let shape = module_shape(
            r#"
export async function load(id: string) {
  const response = await fetch(`${BASE}/things/${id}`, { method: "DELETE" });
  if (!response.ok) {
    const text = await response.text();
    throw new Error(text);
  }
  return response.json();
}
"#,
        );
        assert_eq!(
            shape,
            Some(WrapperRequestShape {
                method: "DELETE".to_string(),
                has_body: Some(false),
            })
        );
    }

    #[test]
    fn a_parameterized_method_leaves_the_module_unknown() {
        // The wrapper takes the method from its caller, so only the delegating
        // site knows it — exactly the case the resolution prompt already
        // handles, and the one this must not overwrite.
        assert_eq!(
            module_shape(
                r#"
export async function request(method: string, path: string) {
  return fetch(`${BASE}${path}`, { method, headers: {} });
}
"#,
            ),
            None
        );
    }

    #[test]
    fn a_module_with_no_request_is_unknown() {
        assert_eq!(
            module_shape("export function label(v: string) { return v.trim(); }"),
            None
        );
    }

    #[test]
    fn a_lowercase_literal_method_is_normalized() {
        let shape = module_shape(
            r#"
export async function send(payload: unknown) {
  return client.request({ method: "put", url: `${BASE}/things`, data: payload });
}
"#,
        );
        assert_eq!(
            shape,
            Some(WrapperRequestShape {
                method: "PUT".to_string(),
                has_body: Some(true),
            })
        );
    }

    #[test]
    fn a_verb_spelled_call_carries_its_method_and_payload() {
        let shape = module_shape(
            r#"
export async function create(payload: unknown) {
  return client.post(`${BASE}/things`, payload);
}
"#,
        );
        assert_eq!(
            shape,
            Some(WrapperRequestShape {
                method: "POST".to_string(),
                has_body: Some(true),
            })
        );
    }

    #[test]
    fn a_verb_spelled_call_with_only_a_url_sends_no_body() {
        let shape = module_shape(
            r#"
export async function list() {
  return client.get(`${BASE}/things`);
}
"#,
        );
        assert_eq!(
            shape,
            Some(WrapperRequestShape {
                method: "GET".to_string(),
                has_body: Some(false),
            })
        );
    }

    /// carrick#1603: a spread written after the wrapper's own `method` may
    /// overwrite it, so the module states no method for its importers. One
    /// written after every spread is the method sent.
    #[test]
    fn a_spread_after_the_method_leaves_the_module_unknown() {
        assert_eq!(
            module_shape(
                r#"
export async function send(path: string, init?: RequestInit) {
  return fetch(`${BASE}${path}`, { method: "POST", ...init });
}
"#,
            ),
            None
        );
        assert_eq!(
            module_shape(
                r#"
export async function send(path: string, init?: RequestInit) {
  return fetch(`${BASE}${path}`, { ...init, method: "POST" });
}
"#,
            )
            .map(|shape| shape.method)
            .as_deref(),
            Some("POST")
        );
    }

    /// A call spelled with its verb keeps it beside a spread in its options:
    /// the verb is what the source states.
    #[test]
    fn a_verb_spelled_call_keeps_its_verb_beside_a_spread() {
        assert_eq!(
            module_shape(
                r#"
export async function create(config?: object) {
  return client.post(`${BASE}/things`, { ...config, headers: {} });
}
"#,
            )
            .map(|shape| shape.method)
            .as_deref(),
            Some("POST")
        );
    }

    #[test]
    fn an_off_enum_literal_method_leaves_the_module_unknown() {
        assert_eq!(
            module_shape(
                r#"export async function go() { return fetch(URL, { method: "SUBSCRIBE" }); }"#,
            ),
            None
        );
    }

    /// A verb-spelled call whose payload and whose config are BOTH object
    /// literals: `client.post(url, payload, config)`.
    ///
    /// The bag used to be found only when it was the call's sole literal, so
    /// this shape reached `body_presence` with no bag at all and was read as
    /// carrying a body from its argument count. Now the config IS the bag,
    /// and the payload beside it is unmodelled — which must read as unknown,
    /// never as `Some(false)`: a definite no-body is the one value downstream
    /// acts on, and it would delete this site's payload anchor.
    #[test]
    fn a_payload_beside_the_options_bag_leaves_the_body_unknown() {
        let shape = module_shape(
            r#"
export async function create(payload: unknown) {
  return client.post(`${BASE}/things`, { name: payload }, { headers: {} });
}
"#,
        );
        assert_eq!(
            shape,
            Some(WrapperRequestShape {
                method: "POST".to_string(),
                has_body: None,
            })
        );
    }

    fn object(source: &str) -> ObjectLit {
        use swc_common::{FileName, SourceMap, sync::Lrc};
        use swc_ecma_parser::{Parser, StringInput, Syntax, TsSyntax, lexer::Lexer};
        let map: Lrc<SourceMap> = Default::default();
        let file = map.new_source_file(Lrc::new(FileName::Anon), format!("({source})"));
        let lexer = Lexer::new(
            Syntax::Typescript(TsSyntax::default()),
            Default::default(),
            StringInput::from(&*file),
            None,
        );
        let expr = Parser::new_from(lexer)
            .parse_expr()
            .expect("fixture parses");
        match crate::graphql_document_sites::unwrap_expression(&expr) {
            Expr::Object(obj) => obj.clone(),
            other => panic!("not an object literal: {other:?}"),
        }
    }

    /// carrick#1986: the bags a response's init could equally be.
    #[test]
    fn a_bag_of_response_init_keys_could_be_a_response_init() {
        for source in [
            "{ headers }",
            "{ headers: { 'Set-Cookie': cookie } }",
            "{ status: 303, headers }",
            "{ \"headers\": h, statusText: 'See Other' }",
        ] {
            assert!(could_be_response_init(&object(source)), "{source}");
        }
    }

    #[test]
    fn a_bag_naming_another_key_is_no_response_init() {
        for source in [
            "{}",
            "{ method: 'GET', headers }",
            "{ headers, body }",
            "{ headers, data }",
            "{ headers, credentials: 'include' }",
            "{ ...init, headers }",
            "{ [key]: value, headers }",
            "{ headers() { return h; } }",
        ] {
            assert!(!could_be_response_init(&object(source)), "{source}");
        }
    }
}
