//! URL Normalization Module
//!
//! This module handles the critical task of normalizing consumer URLs so they can be
//! matched against endpoint paths. Without this normalization, Carrick cannot match
//! cross-service API calls to endpoints.
//!
//! ## Problem
//!
//! In real microservices deployments:
//! - Service A defines: `GET /users/:id`
//! - Service B calls: `fetch(\`${USER_SERVICE_URL}/users/${id}\`)`
//!
//! The call URL carries a base and a `123` where the route declares `:id`.
//! Without normalization, no calls match any endpoints.
//!
//! ## URL Patterns Handled
//!
//! 1. Env var patterns: `ENV_VAR:SERVICE_URL:/users` → `/users`
//! 2. Template literals: `${API_URL}/users/${id}` → `/users/:id`
//! 3. Query strings: `/users?page=1` → `/users`
//! 4. Trailing slashes: `/users/` → `/users`
//!
//! ## What an ORIGIN does to the key
//!
//! An origin written at the call site is only stripped when it states nothing
//! about who serves the call:
//!
//! - a base declared in `internalEnvVars`/`internalDomains` — the declaration
//!   says it is this system, so the bare path is the comparable key;
//! - a plain relative path — there is no origin to strip;
//! - a LOOPBACK literal (`http://localhost:PORT/...`) — it names this machine,
//!   which is what lets a service's self-call match its own endpoint.
//!
//! Every other literal host stays on the key, host and all, declared or not
//! (carrick-cloud#656). The origin IS the classification there: stripped, a
//! call to `https://api.stripe.com/v1/charges` keys as `/v1/charges`, which
//! reads exactly like an internal call to a producer nobody declares — and the
//! reader reports a working third-party API as a missing endpoint. An
//! undeclared host cannot be told from a third party, and `internalDomains` is
//! the declaration that says otherwise.
//!
//! [`UrlNormalizer::consumer_call_path`] is where that rule lives, with the
//! shapes that keep their strip for want of a host to read.

use crate::call_base::{CallBaseKind, CallBaseResolution};
use crate::config::Config;
use crate::env_alias::is_loopback_origin;
use std::collections::BTreeSet;

/// Result of URL normalization
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedUrl {
    /// The normalized path (e.g., `/users/:id`)
    pub path: String,
    /// Whether the URL was recognized as internal
    pub is_internal: bool,
    /// Whether the URL was recognized as external
    pub is_external: bool,
    /// The original URL before normalization
    pub original: String,
    /// Any host/domain that was stripped
    pub stripped_host: Option<String>,
    /// True when the entire URL was a single opaque variable the scanner could
    /// not resolve (e.g. `fetch(new Request(url))` → `${url}`). Such a "call"
    /// has no comparable path, so callers should skip it rather than report a
    /// bogus missing endpoint like `GET ${url}`.
    pub is_unresolved: bool,
}

/// URL normalizer that uses configuration to identify internal/external domains
#[derive(Debug, Clone)]
pub struct UrlNormalizer {
    internal_domains: BTreeSet<String>,
    external_domains: BTreeSet<String>,
    internal_env_vars: BTreeSet<String>,
    external_env_vars: BTreeSet<String>,
}

impl UrlNormalizer {
    /// Create a new URL normalizer from config
    pub fn new(config: &Config) -> Self {
        Self {
            internal_domains: config.internal_domains.clone(),
            external_domains: config.external_domains.clone(),
            internal_env_vars: config.internal_env_vars.clone(),
            external_env_vars: config.external_env_vars.clone(),
        }
    }

    /// This normaliser with `names` read as internal too, as a declared
    /// `internalEnvVars` entry is: the variables a scan learned are this
    /// repository's own address (`crate::engine`'s served bases).
    pub fn with_internal_env_vars<'n>(
        mut self,
        names: impl IntoIterator<Item = &'n String>,
    ) -> Self {
        self.internal_env_vars.extend(names.into_iter().cloned());
        self
    }

    /// The environment variable a consumer key's leading interpolation reads,
    /// in either env spelling (`${process.env.X}/p`, `${import.meta.env.X}/p`);
    /// `None` for any other key.
    pub fn leading_env_name(path: &str) -> Option<&str> {
        let inner = path.strip_prefix("${")?;
        let end = inner.find('}')?;
        crate::call_base::env_prefixed_name(&inner[..end])
    }

    /// Drop each env-var alias whose own name the config declares internal
    /// while the variable it reads is not (carrick#2519). A base is internal
    /// when either the name the code reads it by or the variable behind it is
    /// declared: `env.API_URL` with `API_URL` declared stays as written, which
    /// [`Self::consumer_call_path`] strips, rather than being rewritten to an
    /// undeclared `${process.env.VITE_API_BASE_URL}` that stays verbatim and
    /// joins nothing. An alias whose variable is declared, or where neither
    /// is, is rewritten as before.
    pub fn keep_declared_alias_names(&self, aliases: &mut crate::env_alias::EnvAliasMap) {
        aliases.retain(|alias, env_var| {
            let written = alias.rsplit('.').next().unwrap_or(alias);
            self.internal_env_vars.contains(env_var.as_str())
                || !self.internal_env_vars.contains(written)
        });
    }

    /// Create a URL normalizer with no configured domains (normalizes all URLs)
    pub fn default_permissive() -> Self {
        Self {
            internal_domains: BTreeSet::new(),
            external_domains: BTreeSet::new(),
            internal_env_vars: BTreeSet::new(),
            external_env_vars: BTreeSet::new(),
        }
    }

    /// Normalize a URL for matching against endpoint paths
    ///
    /// This handles:
    /// - Full URLs with protocol and host
    /// - Environment variable patterns (ENV_VAR:NAME:/path)
    /// - Template literals with interpolation
    /// - Query strings
    /// - Trailing slashes
    pub fn normalize(&self, url: &str) -> NormalizedUrl {
        let original = url.to_string();

        // The LLM sometimes returns URL targets verbatim from source — including
        // the JS template-literal backticks or string-literal quotes. Strip
        // those wrapper chars before pattern dispatch so a target like
        // `${USER_SERVICE_URL}/api/users` (with literal backticks) reaches
        // `normalize_template_literal::starts_with("${")`, which strips the
        // base URL host. Without the trim the dispatch *does* still hit the
        // template-literal branch (the URL contains "${"), but the host strip
        // is skipped and `convert_interpolations_to_params` rewrites every
        // `${VAR}` to `:VAR`; `clean_path` then prefixes a leading "/", and
        // the final path becomes `/:USER_SERVICE_URL/api/users` — never
        // matching a producer's `/api/users`.
        let url = url.trim_matches(|c| c == '`' || c == '"' || c == '\'');

        // Handle ENV_VAR: pattern first
        if url.starts_with("ENV_VAR:") {
            return self.normalize_env_var_pattern(url, original);
        }

        // Handle full URLs with a LITERAL absolute origin (`scheme://host[:port]`)
        // BEFORE the `process.env`/`${` branches. A target like
        // `http://localhost:4002/warehouses/${wid}/stock/${sku}` contains `${`,
        // so the interpolation branch would fire first and never strip the
        // literal origin — the host `localhost:4002` would survive into the key.
        // Dispatching on the concrete scheme prefix first strips the origin and
        // then converts any `${...}` PATH interpolations to `:param`, so the key
        // is a bare comparable path (`/warehouses/:wid/stock/:sku`).
        if url.starts_with("http://") || url.starts_with("https://") {
            return self.normalize_full_url(url, original);
        }

        // Handle protocol-relative URLs (//domain.com/path)
        if url.starts_with("//") {
            return self.normalize_protocol_relative_url(url, original);
        }

        // Handle process.env patterns (e.g., process.env.API_URL + "/users")
        // An env read after a `/` is one segment of the path, not the base
        // (carrick#4514).
        if url
            .find("process.env.")
            .is_some_and(|at| !url[..at].contains('/'))
        {
            return self.normalize_process_env_pattern(url, original);
        }

        // Handle template literal interpolations (e.g., ${API_URL}/users/${id})
        if url.contains("${") {
            return self.normalize_template_literal(url, original);
        }

        // Already a path - just clean it up
        let path = self.clean_path(url);
        NormalizedUrl {
            path,
            is_internal: false,
            is_external: false,
            original,
            stripped_host: None,
            is_unresolved: false,
        }
    }

    /// Normalize an ENV_VAR: pattern
    ///
    /// Format: `ENV_VAR:VARIABLE_NAME:/path/here`
    fn normalize_env_var_pattern(&self, url: &str, original: String) -> NormalizedUrl {
        let parts: Vec<&str> = url.splitn(3, ':').collect();

        if parts.len() >= 2 {
            let env_var_name = parts[1];
            let path = if parts.len() >= 3 {
                let path_with_params = self.convert_interpolations_to_params(parts[2]);
                self.clean_path(&path_with_params)
            } else {
                "/".to_string()
            };

            let is_internal = self.internal_env_vars.contains(env_var_name);
            let is_external = self.external_env_vars.contains(env_var_name);

            NormalizedUrl {
                path,
                is_internal,
                is_external,
                original,
                stripped_host: Some(format!("ENV_VAR:{}", env_var_name)),
                is_unresolved: false,
            }
        } else {
            NormalizedUrl {
                path: self.clean_path(url),
                is_internal: false,
                is_external: false,
                original,
                stripped_host: None,
                is_unresolved: false,
            }
        }
    }

    /// Normalize a process.env pattern
    ///
    /// Examples:
    /// - `process.env.API_URL + "/users"` → `/users`
    /// - `process.env.SERVICE_URL/users` → `/users`
    fn normalize_process_env_pattern(&self, url: &str, original: String) -> NormalizedUrl {
        let env_var_name = self.extract_process_env_var(url);

        let path = self.extract_path_from_process_env(url);
        let path_with_params = self.convert_interpolations_to_params(&path);

        let is_internal = env_var_name
            .as_ref()
            .map(|v| self.internal_env_vars.contains(v))
            .unwrap_or(false);
        let is_external = env_var_name
            .as_ref()
            .map(|v| self.external_env_vars.contains(v))
            .unwrap_or(false);

        NormalizedUrl {
            path: self.clean_path(&path_with_params),
            is_internal,
            is_external,
            original,
            stripped_host: env_var_name.map(|v| format!("process.env.{}", v)),
            is_unresolved: false,
        }
    }

    /// Extract env var name from process.env pattern
    fn extract_process_env_var(&self, url: &str) -> Option<String> {
        if let Some(start) = url.find("process.env.") {
            let after_prefix = &url[start + 12..];
            // Env var name ends at non-alphanumeric/underscore
            let end = after_prefix
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(after_prefix.len());
            if end > 0 {
                return Some(after_prefix[..end].to_string());
            }
        }
        None
    }

    /// Extract path from process.env pattern
    fn extract_path_from_process_env(&self, url: &str) -> String {
        // Pattern: process.env.VAR + "/path" or process.env.VAR + '/path' or backticks
        if let Some(plus_idx) = url.find('+') {
            let after_plus = url[plus_idx + 1..].trim();
            let path = after_plus
                .trim_start_matches(['"', '\'', '`'])
                .trim_end_matches(['"', '\'', '`']);
            return path.to_string();
        }

        if let Some(env_idx) = url.find("process.env.") {
            let after_prefix = &url[env_idx + 12..];
            let var_end = after_prefix
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(after_prefix.len());

            let after_var = &after_prefix[var_end..];
            if let Some(slash_idx) = after_var.find('/') {
                return after_var[slash_idx..].to_string();
            }
        }

        "/".to_string()
    }

    /// Normalize a template literal with ${} interpolations
    ///
    /// Examples:
    /// - `${API_URL}/users/${id}` → `/users/:id`
    /// - `${BASE_URL}/orders/${orderId}/items` → `/orders/:orderId/items`
    fn normalize_template_literal(&self, url: &str, original: String) -> NormalizedUrl {
        let mut result = url.to_string();
        let mut stripped_host = None;
        let mut is_internal = false;
        let mut is_external = false;

        let mut leading_var_stripped = false;

        // Check if starts with a variable that might be a base URL
        if url.starts_with("${")
            && let Some(end) = url.find('}')
        {
            let var_name = &url[2..end];
            // The declared name is the one after an env prefix
            // (`import.meta.env.X`), else the text itself.
            let declared_name = crate::call_base::env_prefixed_name(var_name).unwrap_or(var_name);
            // Check if this is a known env var
            if self.internal_env_vars.contains(declared_name) {
                is_internal = true;
                stripped_host = Some(format!("${{{}}}", var_name));
            } else if self.external_env_vars.contains(declared_name) {
                is_external = true;
                stripped_host = Some(format!("${{{}}}", var_name));
            }
            // Remove the base URL variable
            result = url[end + 1..].to_string();
            leading_var_stripped = true;
        }

        // The whole URL was a single opaque variable (e.g. `${url}` from
        // `fetch(new Request(url))`) when stripping the leading `${...}` left no
        // path behind and the variable wasn't a configured internal/external
        // host. There's nothing to match, so flag it for callers to skip. A
        // query string or fragment alone (`${url}?x=1`, `${url}#h`) is not a
        // path — strip it before the emptiness check, or it would slip through
        // and `clean_path` would reduce it to `/` and falsely match root.
        let result_path = result.split(['?', '#']).next().unwrap_or("");
        let is_unresolved = leading_var_stripped
            && !is_internal
            && !is_external
            && result_path.trim_matches('/').is_empty();

        // Convert remaining ${varName} to :varName for path parameter matching
        let path = self.convert_interpolations_to_params(&result);

        NormalizedUrl {
            path: self.clean_path(&path),
            is_internal,
            is_external,
            original,
            stripped_host,
            is_unresolved,
        }
    }

    /// Convert ${varName} interpolations to :varName path parameters.
    ///
    /// Member/call/complex inner expressions are reduced to their final
    /// identifier, so `${row.pr_number}` yields the valid segment `:pr_number`
    /// rather than the malformed `:row.pr_number`. The param name is cosmetic for
    /// matching (`:x` and `:y` are equivalent param segments; see
    /// `is_param_segment` in mount_graph.rs), so collapsing to one clean token is
    /// safe and keeps each param a single well-formed segment.
    fn convert_interpolations_to_params(&self, path: &str) -> String {
        let mut result = String::new();
        let mut chars = path.chars().peekable();

        while let Some(c) = chars.next() {
            if c == '$' && chars.peek() == Some(&'{') {
                chars.next(); // consume '{'
                let mut var_name = String::new();
                for inner_c in chars.by_ref() {
                    if inner_c == '}' {
                        break;
                    }
                    var_name.push(inner_c);
                }
                // Convert to path parameter format
                result.push(':');
                result.push_str(&Self::clean_param_name(&var_name));
            } else {
                result.push(c);
            }
        }

        result
    }

    /// Reduce an interpolation expression to a single clean param identifier.
    /// `row.pr_number` -> `pr_number`, `userId` -> `userId`; an expression with no
    /// usable leading-alpha identifier (empty, numeric, operators) -> `param`.
    ///
    /// Text inside a string literal is a value, never a name, so it is dropped
    /// first; an expression that holds a choice (`?` that is neither `??` nor
    /// `?.`) names none of its values: `param` (carrick#4514).
    fn clean_param_name(expr: &str) -> String {
        let mut code = String::new();
        let mut quote: Option<char> = None;
        for c in expr.chars() {
            match quote {
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if matches!(c, '"' | '\'' | '`') => quote = Some(c),
                None => code.push(c),
            }
        }
        if code.replace("??", "").replace("?.", "").contains('?') {
            return "param".to_string();
        }
        let expr = code.as_str();
        // Take the final run of identifier characters: for a member/bracket/call
        // expression that is the accessed key, which is the meaningful name.
        let mut last = String::new();
        let mut cur = String::new();
        for c in expr.chars() {
            if c.is_alphanumeric() || c == '_' {
                cur.push(c);
            } else if !cur.is_empty() {
                last = std::mem::take(&mut cur);
            }
        }
        if !cur.is_empty() {
            last = cur;
        }
        if last.is_empty() || last.starts_with(|c: char| c.is_ascii_digit()) {
            "param".to_string()
        } else {
            last
        }
    }

    /// Normalize a full URL with protocol and host
    fn normalize_full_url(&self, url: &str, original: String) -> NormalizedUrl {
        // Parse the URL to extract host and path
        let without_protocol = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .unwrap_or(url);

        // Find the path start (first / after host)
        let (host, path) = if let Some(slash_idx) = without_protocol.find('/') {
            let host = &without_protocol[..slash_idx];
            let path = &without_protocol[slash_idx..];
            (host.to_string(), path.to_string())
        } else {
            (without_protocol.to_string(), "/".to_string())
        };

        // Check if host is internal or external
        let is_internal = self.is_internal_host(&host);
        let is_external = self.is_external_host(&host);

        // Convert any `${...}` PATH interpolations to `:param` so a literal
        // absolute URL with template path segments
        // (`http://host:port/warehouses/${wid}/stock/${sku}`) yields a bare
        // comparable path (`/warehouses/:wid/stock/:sku`), not a key that still
        // carries the raw interpolation. Interpolations are converted first —
        // including any inside a query string — and `clean_path` below then cuts
        // at the first `?`/`#`, so a query-only interpolation
        // (`/orders?user=${id}`) never survives into the final path.
        let path = self.convert_interpolations_to_params(&path);

        NormalizedUrl {
            path: self.clean_path(&path),
            is_internal,
            is_external,
            original,
            stripped_host: Some(host),
            is_unresolved: false,
        }
    }

    /// Normalize a protocol-relative URL (//domain.com/path)
    fn normalize_protocol_relative_url(&self, url: &str, original: String) -> NormalizedUrl {
        let without_slashes = url.strip_prefix("//").unwrap_or(url);
        // Reuse full URL logic
        self.normalize_full_url(&format!("https://{}", without_slashes), original)
    }

    /// Check if a host is configured as internal
    fn is_internal_host(&self, host: &str) -> bool {
        Self::host_matches_domains(host, &self.internal_domains)
    }

    /// Check if a host is configured as external
    pub fn is_external_host(&self, host: &str) -> bool {
        Self::host_matches_domains(host, &self.external_domains)
    }

    /// Whether a consumer call keyed `canonical_path` gets a type anchor: a
    /// bare route, or an origin outside this service ([`Self::outside_origin`])
    /// it does not declare external. Another repo's carrick.json may declare
    /// that host internal, and the join then pairs the call by its path
    /// (carrick#3441); the key keeps the host because this scan cannot know
    /// that. A loopback origin is this machine, never another repo's domain,
    /// and an unread `${HOST}/path` base has no host to place (carrick#5658).
    pub fn anchors_call_type(&self, canonical_path: &str) -> bool {
        canonical_path.starts_with('/')
            || self
                .outside_origin(canonical_path)
                .is_some_and(|host| !self.is_external_host(&host))
    }

    /// The literal hostname a target carries when it is written as an absolute
    /// URL, or `None` when it carries none.
    ///
    /// [`Self::normalize`] already computes this on its way to a comparable
    /// path and drops it with the rest of the `NormalizedUrl`. This exposes it
    /// so a caller can retain the host without re-implementing the parse.
    ///
    /// Only the absolute (`scheme://host`) and protocol-relative (`//host`)
    /// shapes have a literal host. For an `ENV_VAR:`, `process.env`, or
    /// template-literal base, `NormalizedUrl::stripped_host` holds the variable
    /// expression that stood in for the origin (`${API_URL}`,
    /// `process.env.API_URL`) rather than a hostname, so those return `None` —
    /// an interpolated origin (`https://${host}/v1`) does too, for the same
    /// reason.
    pub fn absolute_host(&self, url: &str) -> Option<String> {
        let trimmed = url.trim_matches(|c| c == '`' || c == '"' || c == '\'');
        if !(trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("//"))
        {
            return None;
        }
        self.normalize(url)
            .stripped_host
            .filter(|host| !host.is_empty() && !host.contains('$') && !host.contains('{'))
    }

    /// The host of a call target that names an origin outside this system, or
    /// `None`: a literal `http(s)://` host that is not loopback and not
    /// declared internal.
    ///
    /// This is the one statement of that rule. [`Self::consumer_call_path`]
    /// keeps such a target whole on the key; the analyzer's join and the
    /// wrong-verb lookup read the same answer, with every service's
    /// declarations merged, and skip the call: a third party is neither a
    /// pair, a gap nor a wrong verb (carrick#3468, carrick-cloud#656). A host
    /// any service declares internal is not outside and still pairs by path.
    pub fn outside_origin(&self, url: &str) -> Option<String> {
        let trimmed = url.trim_matches(|c| c == '`' || c == '"' || c == '\'');
        if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
            return None;
        }
        let host = self.absolute_host(trimmed)?;
        if is_loopback_origin(trimmed) || self.is_internal_host(&host) {
            return None;
        }
        Some(host)
    }

    /// True if `host` exactly equals, or is a subdomain of, one of `domains`.
    /// The rule lives in `carrick_match::host_matches_domains` (carrick#3441).
    fn host_matches_domains(host: &str, domains: &BTreeSet<String>) -> bool {
        carrick_match::host_matches_domains(host, domains)
    }

    /// Clean up a path by removing query strings, fragments, and normalizing slashes
    fn clean_path(&self, path: &str) -> String {
        let mut result = path.to_string();

        // Remove query string
        if let Some(query_idx) = result.find('?') {
            result = result[..query_idx].to_string();
        }

        // Remove fragment
        if let Some(fragment_idx) = result.find('#') {
            result = result[..fragment_idx].to_string();
        }

        // Strip any surrounding quotes or backticks (template literal artifacts)
        result = result
            .trim_start_matches(['`', '"', '\''])
            .trim_end_matches(['`', '"', '\''])
            .to_string();

        // Leading slash, no trailing slash, no empty segment: the crate's
        // one canonical form (carrick#3496).
        carrick_match::canonical_path(&result)
    }

    /// Extract just the path from a URL, suitable for endpoint matching
    ///
    /// This is a convenience method that returns just the normalized path string.
    pub fn extract_path(&self, url: &str) -> String {
        self.normalize(url).path
    }

    /// Canonical path to key a CONSUMER data call on.
    ///
    /// The origin is stripped only when it states nothing about who serves the
    /// call: a base declared in `internalEnvVars`/`internalDomains`, a plain
    /// relative path with no origin at all, or a LOOPBACK literal
    /// (`http://localhost:PORT/...`, and its `127.0.0.1`/`0.0.0.0`/`::1`
    /// spellings). The loopback case is what lets a service's self-call over
    /// its own surface canonicalize to the bare path and match its own
    /// endpoint.
    ///
    /// Every OTHER literal host is kept VERBATIM, host and all, whether or not
    /// it was declared in `externalDomains` (carrick-cloud#656). The origin is
    /// the classification there: stripped, the key is a bare path that reads
    /// exactly like an internal call, so a working third-party API is reported
    /// as a missing endpoint. `externalDomains` is empty in every carrick.json
    /// until someone fills it in, which is the state a first scan of any repo
    /// runs in, so this cannot depend on the declaration. `internalDomains`
    /// still wins for a host named in both.
    ///
    /// Two absolute shapes keep their strip for want of a host to read. A
    /// protocol-relative `//host/path` key would fail the bare `http(s)://`
    /// prefix test every reader of this key applies, so keeping it whole would
    /// produce a shape nothing downstream recognises as external. And an origin
    /// whose host is interpolated (`https://${apiHost}/v1`) names no host at
    /// all — [`Self::absolute_host`] returns `None` for it.
    ///
    /// An UNKNOWN/undeclared ENV-VAR base (`${SOME_URL}/charges`,
    /// `${process.env.STRIPE_URL}/charges` — not in `internalEnvVars`) is still
    /// returned VERBATIM: there is no concrete origin to strip, so keeping the
    /// raw `${VAR}` (a) prevents a third-party call from colliding with an
    /// internal producer's path and (b) lets the "unclassified env var"
    /// config-suggestion still see the raw var. A DECLARED-external base
    /// (`externalEnvVars`) is kept verbatim whatever its shape.
    ///
    /// A base the call states is INJECTED (`base.kind` is
    /// [`CallBaseKind::Injected`], #467) is a different animal: a base held on
    /// a class property or a local binding (`${this.apiUrl}/api/v1/widgets`,
    /// `${opts.baseUrl}/catalog`) is dependency-injected, not read from the
    /// environment, so there is no env var for the user to declare and no
    /// `internalEnvVars` entry that could ever rescue the key. That is the
    /// ordinary shape of an internal client in a TS monorepo, so the base is
    /// stripped and the bare route becomes the key. The residual collision
    /// risk is bounded by the base being read from where its value ends, not
    /// from how it is spelled (carrick#3387), and the #307 literal-segment
    /// gate still drops keys with nothing to match on. A row that states no
    /// base keeps its target verbatim: nothing says the base is injected.
    ///
    /// `base` is the base the ROW states ([`crate::call_base`]): a consumer
    /// row's `DataCall.base`, a site row's `SiteRow.base`. Both key an
    /// injected base the same way.
    ///
    /// The raw target is always retained separately on the call (`target_url`)
    /// for per-call classification/display; only the MATCH key is canonicalized.
    pub fn consumer_call_path(&self, url: &str, base: Option<&CallBaseResolution>) -> String {
        let trimmed = url.trim_matches(|c| c == '`' || c == '"' || c == '\'');
        let is_relative_path = trimmed.starts_with('/') && !trimmed.starts_with("//");
        let has_scheme = trimmed.starts_with("http://") || trimmed.starts_with("https://");
        let is_absolute_url = has_scheme || trimmed.starts_with("//");
        let normalized = self.normalize(url);
        if normalized.is_internal {
            return normalized.path;
        }
        // A literal host that is not this machine keeps its origin. The origin
        // IS the classification: stripped, the key is a bare `/user` that
        // reads exactly like an internal call, so every downstream consumer of
        // the key (the analyzer's HTTP pairing, the uploaded call
        // in `mount_graph_to_api_details`) reports a working third-party call
        // as a missing endpoint.
        //
        // Undeclared as well as declared (carrick-cloud#656). `externalDomains`
        // is empty in every carrick.json until someone fills it in, which is
        // the normal first-run case, and an undeclared `https://api.stripe.com`
        // is no more an internal path than a declared one. Keying it as one
        // makes the first thing a new user sees a defect report about an API
        // that works.
        //
        // What is left to strip is exactly what the strip exists for: a
        // service's self-call over its own `http://localhost:PORT/...` surface,
        // whose origin is this machine and carries no classification at all.
        // An undeclared host that IS internal has `internalDomains` to say so,
        // which is checked above and still wins.
        //
        // Trimmed, not raw: `canonical_path_has_literal_segment` and
        // `is_valid_route_shape` gate on a bare `http(s)://` prefix, so a
        // surviving source quote would drop the call as noise instead.
        //
        // Two shapes deliberately keep their strip. A protocol-relative
        // `//host/path` key would fail that same `http(s)://` prefix test, so
        // keeping it whole would produce a shape nothing downstream recognises
        // as external. And an origin whose host is interpolated
        // (`https://${apiHost}/v1`) names no host at all — `absolute_host`
        // returns `None` for it — so there is nothing to classify by.
        // (`Self::outside_origin` states the rule; the join reads it too.)
        if self.outside_origin(trimmed).is_some() {
            return trimmed.to_string();
        }
        if is_relative_path || is_absolute_url {
            return normalized.path;
        }
        // A base the user DECLARED external stays verbatim whatever its shape —
        // `externalEnvVars` is tested against the raw interpolation text, so it
        // can name a property base just as well as an env var.
        if !normalized.is_external
            && base.is_some_and(|base| base.kind == CallBaseKind::Injected)
            && Self::has_route_after_base(trimmed)
        {
            return normalized.path;
        }
        url.to_string()
    }

    /// [`Self::consumer_call_path`] for a test that states only a target: the
    /// base is read off the target's text, as a call site that wrote it would
    /// state it, with no environment bindings in scope.
    #[cfg(test)]
    pub(crate) fn consumer_call_path_read(&self, url: &str) -> String {
        let base = crate::call_base::resolve_call_base(
            url,
            &Default::default(),
            &Default::default(),
            &Default::default(),
        );
        self.consumer_call_path(url, base.as_ref())
    }

    /// Whether `url` opens with an interpolated base and then a route
    /// (`${<base>}/<route…>`). A route remainder (a leading `/` after the
    /// closing brace) is required, which is the same structural test #378
    /// applies: a whole-URL opaque variable (`${url}`, `${base}${path}`) has
    /// no path to key on and stays raw.
    fn has_route_after_base(url: &str) -> bool {
        url.strip_prefix("${")
            .and_then(|rest| rest.find('}').map(|end| &rest[end + 1..]))
            .is_some_and(|remainder| remainder.starts_with('/'))
    }

    /// Whether a canonical consumer path carries at least one LITERAL segment —
    /// text that could ever equal a producer path segment. A call whose
    /// canonical path is nothing but template interpolations and params
    /// (`${baseUrl}${path}`, `${GATEWAY_GQL_URL}`, `/:id`) can never match any
    /// producer key, so it is pure index noise (#307): typically a wrapper's
    /// internal fetch, whose RESOLVED call-site emissions are extracted
    /// separately and do match. Full http(s) URLs count as literal — an
    /// external call kept verbatim is a real reportable operation, host and
    /// all.
    pub fn canonical_path_has_literal_segment(path: &str) -> bool {
        let path = path.split(['?', '#']).next().unwrap_or(path);
        if path.starts_with("http://") || path.starts_with("https://") {
            return true;
        }
        path.split('/').any(|segment| {
            // Placeholder styles are the MATCHER's definition
            // (`MountGraph::is_param_segment`: `:id`, `{id}`, `<id>`, `[id]`),
            // so the gate and the matcher agree on what can never be literal.
            if segment.is_empty()
                || segment == "*"
                || crate::mount_graph::MountGraph::is_param_segment(segment)
            {
                return false;
            }
            // Strip leading `${...}` interpolations; any residue is literal
            // text (`v${n}` counts as literal, `${a}${b}` does not).
            let mut rest = segment;
            while let Some(after) = rest.strip_prefix("${") {
                match after.find('}') {
                    Some(end) => rest = &after[end + 1..],
                    None => return true, // unterminated template: treat as literal
                }
            }
            !rest.is_empty()
        })
    }

    /// Heuristic check for URL-like inputs to avoid matching variable names as paths.
    pub fn is_probable_url(&self, url: &str) -> bool {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return false;
        }

        if trimmed.starts_with("ENV_VAR:") {
            return true;
        }

        if trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("//")
        {
            return true;
        }

        if trimmed.contains("process.env.") || trimmed.contains("${") {
            return true;
        }

        if trimmed.starts_with('/') || trimmed.contains('/') {
            return true;
        }

        false
    }
}

impl Default for UrlNormalizer {
    fn default() -> Self {
        Self::default_permissive()
    }
}

#[cfg(test)]
mod tests {
    /// carrick#2519: a base is internal when either the name the code reads
    /// it by or the variable it links to is declared.
    #[test]
    fn a_base_is_internal_when_its_written_name_or_its_variable_is_declared() {
        let canonical = |declared: &[&str], target: &str| {
            let config = Config {
                internal_env_vars: declared.iter().map(|s| s.to_string()).collect(),
                ..Config::default()
            };
            let normalizer = UrlNormalizer::new(&config);
            let mut aliases: crate::env_alias::EnvAliasMap =
                [("env.API_URL".to_string(), "VITE_API_BASE_URL".to_string())].into();
            normalizer.keep_declared_alias_names(&mut aliases);
            let target = crate::env_alias::resolve_target_env_alias(target, &aliases)
                .unwrap_or_else(|| target.to_string());
            normalizer.consumer_call_path_read(&target)
        };
        let target = "${env.API_URL}/v1/register/search";
        // The written name is declared, the linked variable is not.
        assert_eq!(canonical(&["API_URL"], target), "/v1/register/search");
        // Only the linked variable is declared.
        assert_eq!(
            canonical(&["VITE_API_BASE_URL"], target),
            "/v1/register/search"
        );
        // Neither: the linked variable stays verbatim, as before.
        assert_eq!(
            canonical(&["OTHER_URL"], target),
            "${process.env.VITE_API_BASE_URL}/v1/register/search"
        );
    }

    /// An env read spelled `import.meta.env.X` strips when `X` is declared
    /// internal, as `process.env.X` does.
    #[test]
    fn a_declared_variable_read_through_import_meta_env_strips() {
        let config = Config {
            internal_env_vars: ["VITE_ORDERS_URL".to_string()].into(),
            ..Config::default()
        };
        let normalizer = UrlNormalizer::new(&config);
        assert_eq!(
            normalizer.consumer_call_path("${import.meta.env.VITE_ORDERS_URL}/v1/orders", None),
            "/v1/orders"
        );
    }

    #[test]
    fn an_undeclared_import_meta_env_base_stays_verbatim() {
        let config = Config::default();
        let normalizer = UrlNormalizer::new(&config);
        assert_eq!(
            normalizer.consumer_call_path("${import.meta.env.VITE_ORDERS_URL}/v1/orders", None),
            "${import.meta.env.VITE_ORDERS_URL}/v1/orders"
        );
    }

    use super::*;

    fn create_test_config() -> Config {
        Config {
            internal_domains: [
                "user-service.internal",
                "api.company.com",
                "core-api.company.com",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            external_domains: ["api.stripe.com", "api.github.com"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            internal_env_vars: ["API_URL", "SERVICE_URL", "CORE_API"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            external_env_vars: ["STRIPE_API", "GITHUB_API"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn test_normalize_full_url_internal() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("https://user-service.internal/users/123");

        assert_eq!(result.path, "/users/123");
        assert!(result.is_internal);
        assert!(!result.is_external);
        assert_eq!(
            result.stripped_host,
            Some("user-service.internal".to_string())
        );
    }

    #[test]
    fn test_normalize_full_url_external() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("https://api.stripe.com/v1/charges");

        assert_eq!(result.path, "/v1/charges");
        assert!(!result.is_internal);
        assert!(result.is_external);
    }

    /// Regression: carrick.json domain lists are often written as full URLs
    /// (`https://api.resend.com`) rather than bare hosts. The incoming call host
    /// is always bare, so config entries must be scheme/path/port-stripped
    /// before comparison — otherwise the external call is misclassified as
    /// internal and reported as a bogus missing endpoint.
    #[test]
    fn test_external_domain_with_scheme_prefix_matches() {
        let config = Config {
            external_domains: ["https://api.resend.com", "https://eu.posthog.com/"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            internal_domains: ["https://api.company.com"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        };
        let normalizer = UrlNormalizer::new(&config);

        let external = normalizer.normalize("https://api.resend.com/contacts");
        assert!(
            external.is_external,
            "scheme-prefixed external domain should match"
        );
        assert!(!external.is_internal);

        let internal = normalizer.normalize("https://api.company.com/v1/users");
        assert!(
            internal.is_internal,
            "scheme-prefixed internal domain should match"
        );
        assert!(!internal.is_external);

        // Schemes are case-insensitive — a mixed-case config entry must still match.
        let mixed = UrlNormalizer::new(&Config {
            external_domains: ["HTTPS://api.resend.com"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        });
        assert!(
            mixed.normalize("https://api.resend.com/emails").is_external,
            "mixed-case scheme in config should still match"
        );
    }

    /// Regression: a call whose URL is a single opaque variable (e.g.
    /// `fetch(new Request(url))` surfacing as `${url}`) has no resolvable path.
    /// It must be flagged unresolved so callers skip it instead of emitting a
    /// bogus `GET ${url}` missing endpoint. A variable that only supplies the
    /// host but is followed by a real path stays resolvable.
    #[test]
    fn test_whole_url_variable_is_unresolved() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        assert!(normalizer.normalize("${url}").is_unresolved);
        assert!(normalizer.normalize("${url}/").is_unresolved);
        // A query string or fragment alone is not a path.
        assert!(normalizer.normalize("${url}?x=1").is_unresolved);
        assert!(normalizer.normalize("${url}#section").is_unresolved);
        // An unknown base var followed by a real path is NOT unresolved — the
        // path segment is still comparable.
        assert!(!normalizer.normalize("${base}/users").is_unresolved);
        // A configured internal base var is resolved, not unresolved.
        assert!(!normalizer.normalize("${API_URL}/users").is_unresolved);
    }

    #[test]
    fn test_normalize_env_var_pattern_internal() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("ENV_VAR:API_URL:/users/123");

        assert_eq!(result.path, "/users/123");
        assert!(result.is_internal);
        assert!(!result.is_external);
        assert_eq!(result.stripped_host, Some("ENV_VAR:API_URL".to_string()));
    }

    #[test]
    fn test_normalize_env_var_pattern_external() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("ENV_VAR:STRIPE_API:/v1/charges");

        assert_eq!(result.path, "/v1/charges");
        assert!(!result.is_internal);
        assert!(result.is_external);
    }

    #[test]
    fn test_normalize_template_literal() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("${API_URL}/users/${userId}");

        assert_eq!(result.path, "/users/:userId");
        assert!(result.is_internal);
        assert_eq!(result.stripped_host, Some("${API_URL}".to_string()));
    }

    #[test]
    fn test_normalize_template_literal_complex() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("${SERVICE_URL}/orders/${orderId}/items/${itemId}");

        assert_eq!(result.path, "/orders/:orderId/items/:itemId");
        assert!(result.is_internal);
    }

    /// Regression (F3c): a dotted/member interpolation must collapse to its final
    /// identifier so the segment is a valid `:pr_number`, not the malformed
    /// `:row.pr_number` that the verbatim copy used to produce.
    #[test]
    fn test_normalize_dotted_interpolation_param() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("${API_URL}/pulls/${row.pr_number}/comments");

        assert_eq!(result.path, "/pulls/:pr_number/comments");
        assert!(result.is_internal);
    }

    /// Regression: the file-analyzer LLM intermittently emits URL targets
    /// wrapped in JS template-literal backticks (e.g. `` `${API_URL}/users` ``),
    /// copying the source verbatim. Pre-trim, the leading backtick made the
    /// inner `starts_with("${")` host-strip check fail, so only the inner
    /// `${VAR}` → `:VAR` conversion ran; with `clean_path`'s leading-slash
    /// guarantee the path came out as `/:API_URL/users` — never matching
    /// a producer's `/users`.
    #[test]
    fn test_normalize_strips_template_literal_backticks() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("`${API_URL}/users/${userId}`");

        assert_eq!(result.path, "/users/:userId");
        assert!(result.is_internal);
        assert_eq!(result.stripped_host, Some("${API_URL}".to_string()));
    }

    /// Same defence applies to single- and double-quoted string literals if
    /// the LLM ever emits those — the wrapper chars must not affect dispatch.
    #[test]
    fn test_normalize_strips_string_literal_quotes() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let dq = normalizer.normalize("\"ENV_VAR:API_URL:/users\"");
        assert_eq!(dq.path, "/users");
        assert!(dq.is_internal);

        let sq = normalizer.normalize("'/users/:id'");
        assert_eq!(sq.path, "/users/:id");
    }

    #[test]
    fn test_normalize_query_string_removal() {
        let normalizer = UrlNormalizer::default_permissive();

        let result = normalizer.normalize("/users?page=1&limit=10");

        assert_eq!(result.path, "/users");
    }

    #[test]
    fn test_normalize_trailing_slash() {
        let normalizer = UrlNormalizer::default_permissive();

        let result = normalizer.normalize("/users/");

        assert_eq!(result.path, "/users");
    }

    #[test]
    fn test_normalize_root_path() {
        let normalizer = UrlNormalizer::default_permissive();

        let result = normalizer.normalize("/");

        assert_eq!(result.path, "/");
    }

    #[test]
    fn test_normalize_plain_path() {
        let normalizer = UrlNormalizer::default_permissive();

        let result = normalizer.normalize("/api/v1/users");

        assert_eq!(result.path, "/api/v1/users");
        assert!(!result.is_internal);
        assert!(!result.is_external);
        assert!(result.stripped_host.is_none());
    }

    #[test]
    fn test_normalize_url_with_port() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("http://user-service.internal:3000/users");

        assert_eq!(result.path, "/users");
        assert!(result.is_internal);
    }

    #[test]
    fn test_normalize_protocol_relative() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("//api.stripe.com/v1/charges");

        assert_eq!(result.path, "/v1/charges");
        assert!(result.is_external);
    }

    #[test]
    fn test_normalize_fragment_removal() {
        let normalizer = UrlNormalizer::default_permissive();

        let result = normalizer.normalize("/users#section");

        assert_eq!(result.path, "/users");
    }

    #[test]
    fn test_normalize_multiple_slashes() {
        let normalizer = UrlNormalizer::default_permissive();

        let result = normalizer.normalize("/api//v1///users");

        assert_eq!(result.path, "/api/v1/users");
    }

    #[test]
    fn test_extract_path_convenience() {
        let normalizer = UrlNormalizer::default_permissive();

        let path = normalizer.extract_path("https://example.com/api/users?page=1");

        assert_eq!(path, "/api/users");
    }

    /// #307 (class 1): the noise gate — a canonical path with nothing but
    /// template/param segments can never match a producer key.
    #[test]
    fn canonical_path_literal_segment_detection() {
        let has = UrlNormalizer::canonical_path_has_literal_segment;

        // Pure noise: wrapper-internal templates and bare env-var bases.
        assert!(!has("${baseUrl}${path}"));
        assert!(!has("${NEXT_PUBLIC_GATEWAY_GQL_URL}"));
        assert!(!has("${GATEWAY_GQL_WS_URL}"));
        assert!(!has("/${slug}"));
        assert!(!has("/:param"));
        assert!(!has("/"));

        // Non-colon placeholder styles are params by the MATCHER's own
        // definition (`MountGraph::is_param_segment`), never literals.
        assert!(!has("/{id}"));
        assert!(!has("/<id>"));
        assert!(!has("/[...slug]"));
        assert!(has("/users/{id}"));

        // Any literal segment keeps the call, wherever the template sits.
        assert!(has("${SUPPORT_GQL_URL}/graphql"));
        assert!(has("/orders/:orderId/timeline"));
        assert!(has("/orders/${orderId}/timeline"));
        assert!(has("/track"));
        assert!(has("/v${apiVersion}")); // mixed segment counts as literal

        // Full URLs are substantive as-is (external calls stay reportable),
        // and a query interpolation never counts against the path.
        assert!(has("https://api.stripe.com/v1/charges"));
        assert!(has("https://orders.internal/api/orders?user=${userId}"));
        assert!(!has("/${a}?page=${n}"));
    }

    #[test]
    fn consumer_call_path_strips_internal_base_keeps_external_raw() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        // Declared-internal env-var base: host stripped to the bare path.
        assert_eq!(
            normalizer.consumer_call_path_read("${process.env.API_URL}/users"),
            "/users"
        );
        assert_eq!(
            normalizer.consumer_call_path_read("${API_URL}/users"),
            "/users"
        );

        // Plain relative path: kept as its clean path.
        assert_eq!(normalizer.consumer_call_path_read("/track"), "/track");

        // Unknown/external env-var base (STRIPE_URL is not in internalEnvVars):
        // VERBATIM, so a third-party call can't collide with an internal
        // producer's path and the "unclassified env var" config-suggestion still
        // sees the raw var. There is no concrete origin to strip here.
        assert_eq!(
            normalizer.consumer_call_path_read("${process.env.STRIPE_URL}/charges"),
            "${process.env.STRIPE_URL}/charges"
        );

        // A LOOPBACK origin is stripped for the key even with a query
        // interpolation: it names this machine and classifies nothing, which is
        // what lets a self-call over the service's own `http://localhost:PORT/...`
        // surface canonicalize to its bare path and match its own endpoint. The
        // raw target is retained separately on the call (`target_url`).
        assert_eq!(
            normalizer.consumer_call_path_read("http://localhost:4002/api/orders?user=${userId}"),
            "/api/orders"
        );
        // A loopback origin with `${...}` PATH segments → bare param path.
        assert_eq!(
            normalizer
                .consumer_call_path_read("http://localhost:4002/warehouses/${wid}/stock/${sku}"),
            "/warehouses/:wid/stock/:sku"
        );
        // Any other literal host is kept whole, declared or not
        // (carrick-cloud#656): see
        // `consumer_call_path_keeps_an_undeclared_absolute_host_verbatim`.
        assert_eq!(
            normalizer.consumer_call_path_read("https://orders.internal/api/orders?user=${userId}"),
            "https://orders.internal/api/orders?user=${userId}"
        );

        // A declared-internal base with a param interpolation collapses to a clean
        // `:`-param segment and never leaks the raw `process.env` var.
        let param = normalizer.consumer_call_path_read("${process.env.API_URL}/users/${id}");
        assert!(
            param.starts_with("/users/:"),
            "expected clean param path, got {param}"
        );
        assert!(
            !param.contains("process.env"),
            "internal base var must be stripped, got {param}"
        );
    }

    /// A literal absolute URL whose host the service DECLARED in
    /// `externalDomains` keeps its origin on the match key.
    ///
    /// The origin strip exists so a self-call over `http://localhost:PORT/...`
    /// canonicalizes to a bare path; applying it to a declared-external host
    /// destroys the only evidence downstream has that the call leaves the
    /// system — the key becomes `/user`, indistinguishable from an internal
    /// call to a producer nobody declares, and the call is reported missing.
    /// `outside_origin` names only a literal `http(s)://` host that is not
    /// loopback and not declared internal. The `//host` and `${host}` cases
    /// are today's behaviour kept (`consumer_call_path` strips both, so no such
    /// key reaches the join), not a new decision.
    #[test]
    fn outside_origin_names_only_literal_undeclared_hosts() {
        let config = Config {
            internal_domains: ["https://api.ledger.test".to_string()]
                .into_iter()
                .collect(),
            ..Default::default()
        };
        let normalizer = UrlNormalizer::new(&config);

        assert_eq!(
            normalizer.outside_origin("https://api.vendor.test/x"),
            Some("api.vendor.test".to_string())
        );
        for none in [
            "http://localhost:7100/x",
            "http://127.0.0.1/x",
            "https://api.ledger.test/x",
            "https://eu.api.ledger.test/x",
            "https://${host}/v1",
            "//cdn.vendor.test/x",
            "/rel",
            "${API_URL}/x",
        ] {
            assert_eq!(normalizer.outside_origin(none), None, "{none}");
        }
    }

    #[test]
    fn consumer_call_path_keeps_declared_external_absolute_url_verbatim() {
        // Written as full URLs, exactly as carrick.json allows.
        let config = Config {
            external_domains: [
                "https://api.github.com".to_string(),
                "https://github.com".to_string(),
                "https://api.resend.com".to_string(),
            ]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        let normalizer = UrlNormalizer::new(&config);

        assert_eq!(
            normalizer.consumer_call_path_read("https://api.github.com/user"),
            "https://api.github.com/user"
        );
        assert_eq!(
            normalizer.consumer_call_path_read("https://github.com/login/oauth/access_token"),
            "https://github.com/login/oauth/access_token"
        );
        // A declared-external host with `${...}` PATH segments stays whole too.
        assert_eq!(
            normalizer.consumer_call_path_read(
                "https://api.github.com/user/installations/${installationId}/repositories"
            ),
            "https://api.github.com/user/installations/${installationId}/repositories"
        );

        // A module-level const base (`const RESEND_ENDPOINT = "https://…"`)
        // reaches here already resolved to its literal URL, so it is the same
        // case — no separate const resolution runs in this crate.
        assert_eq!(
            normalizer.consumer_call_path_read("https://api.resend.com/emails"),
            "https://api.resend.com/emails"
        );

        // Source quoting must not survive: `canonical_path_has_literal_segment`
        // and `is_valid_route_shape` both gate on a bare `http(s)://` prefix, so
        // a retained wrapper quote would silently drop the call as noise.
        assert_eq!(
            normalizer.consumer_call_path_read("\"https://api.github.com/user\""),
            "https://api.github.com/user"
        );
        assert_eq!(
            normalizer.consumer_call_path_read("`https://api.github.com/user`"),
            "https://api.github.com/user"
        );

        // A query string rides along on the key. Every reader tolerates it —
        // `canonical_path_has_literal_segment` cuts at `?` before its prefix
        // test, `is_valid_route_shape`'s cleanliness test permits it — and it
        // is part of the verbatim target, so it is retained rather than
        // trimmed to a bare path.
        assert_eq!(
            normalizer.consumer_call_path_read("https://api.github.com/user/emails?per_page=100"),
            "https://api.github.com/user/emails?per_page=100"
        );

        // A protocol-relative origin is NOT kept whole even when declared: the
        // key would fail the `http(s)://` test every reader applies, so it
        // keeps its existing strip rather than gaining an unrecognised shape.
        assert_eq!(
            normalizer.consumer_call_path_read("//api.github.com/user"),
            "/user"
        );

        // A loopback origin is still stripped, which is what lets a self-call
        // match.
        assert_eq!(
            normalizer.consumer_call_path_read("http://localhost:4002/warehouses/${wid}"),
            "/warehouses/:wid"
        );
    }

    /// An UNDECLARED literal host keeps its origin too (carrick-cloud#656).
    ///
    /// `externalDomains` is empty in every carrick.json until someone fills it
    /// in, which is the normal first-run case, and an undeclared third-party
    /// host is no more an internal path than a declared one. Stripping it made
    /// a working `POST https://api.resend.com/emails` key as `POST /emails`,
    /// which matched no producer and was reported to the user as a missing
    /// internal endpoint.
    ///
    /// This is the contract the cloud reads the field under: the base is
    /// stripped only for a declared-internal base or a plain relative path,
    /// and an external or unknown base is kept verbatim, host and all, so a
    /// third-party call can never collide with an internal producer's path.
    #[test]
    fn consumer_call_path_keeps_an_undeclared_absolute_host_verbatim() {
        // Nothing declared, the shape of a carrick.json nobody has edited.
        let normalizer = UrlNormalizer::default_permissive();

        assert_eq!(
            normalizer.consumer_call_path_read("https://api.resend.com/emails"),
            "https://api.resend.com/emails"
        );
        // A host that IS internal but undeclared is kept too. It reads as
        // external and matches nothing, which is visible; the alternative is a
        // bare path that could collide with any producer. `internalDomains` is
        // the declaration that says otherwise, and it still wins.
        assert_eq!(
            normalizer.consumer_call_path_read("https://orders.internal/api/orders"),
            "https://orders.internal/api/orders"
        );
        let declared_internal = UrlNormalizer::new(&Config {
            internal_domains: ["orders.internal".to_string()].into_iter().collect(),
            ..Default::default()
        });
        assert_eq!(
            declared_internal.consumer_call_path_read("https://orders.internal/api/orders"),
            "/api/orders"
        );

        // Loopback, under every spelling, still strips: the origin is this
        // machine and states nothing about who serves the call.
        for loopback in [
            "http://localhost:3000/api/orders",
            "http://127.0.0.1:3000/api/orders",
            "http://0.0.0.0:3000/api/orders",
            "http://[::1]:3000/api/orders",
        ] {
            assert_eq!(
                normalizer.consumer_call_path_read(loopback),
                "/api/orders",
                "loopback origin {loopback}"
            );
        }

        // An origin whose HOST is interpolated names no host, so there is
        // nothing to classify by and the existing strip stands.
        assert_eq!(
            normalizer.consumer_call_path_read("https://${apiHost}/api/orders"),
            "/api/orders"
        );
    }

    /// `internalDomains` still wins over `externalDomains` for a host named in
    /// both, so the fix cannot silently reclassify an internal call.
    #[test]
    fn consumer_call_path_internal_declaration_wins_over_external() {
        let config = Config {
            internal_domains: ["api.company.com".to_string()].into_iter().collect(),
            external_domains: ["api.company.com".to_string()].into_iter().collect(),
            ..Default::default()
        };
        assert_eq!(
            UrlNormalizer::new(&config).consumer_call_path_read("https://api.company.com/users"),
            "/users"
        );
    }

    #[test]
    fn consumer_call_path_strips_non_env_var_base_keeps_env_shaped_base_raw() {
        // #467: a dependency-injected base held on a class property
        // (`this.apiUrl = opts.apiUrl`) is NOT an environment variable, so it
        // can never be classified through `internalEnvVars` — keeping it on the
        // match key made every such call permanently unmatchable.
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        assert_eq!(
            normalizer.consumer_call_path_read("${this.someBase}/api/v1/widgets/${id}"),
            "/api/v1/widgets/:id"
        );
        assert_eq!(
            normalizer.consumer_call_path_read("${this.apiUrl}/engine/v1/worker-actions/heartbeat"),
            "/engine/v1/worker-actions/heartbeat"
        );
        // A plain camelCase local/injected base behaves the same — the rule is
        // about SHAPE, not about the `this.` receiver.
        assert_eq!(
            normalizer.consumer_call_path_read("${opts.baseUrl}/catalog/items"),
            "/catalog/items"
        );
        assert_eq!(
            normalizer.consumer_call_path_read("${clientBase}/catalog/items"),
            "/catalog/items"
        );

        // The env-var carve-out is unchanged: an UNDECLARED env-var base stays
        // VERBATIM so a third-party call can't collide with an internal
        // producer's path and the "unclassified env var" config suggestion
        // still sees the raw var name.
        assert_eq!(
            normalizer.consumer_call_path_read("${process.env.STRIPE_URL}/charges"),
            "${process.env.STRIPE_URL}/charges"
        );
        assert_eq!(
            normalizer.consumer_call_path_read("${PAYMENTS_URL}/charges"),
            "${PAYMENTS_URL}/charges"
        );
        // `${ PAYMENTS_URL }` is valid JS — internal whitespace must not
        // reclassify an env-var-shaped base as injected (Copilot review find).
        assert_eq!(
            normalizer.consumer_call_path_read("${ PAYMENTS_URL }/charges"),
            "${ PAYMENTS_URL }/charges"
        );
        // A DECLARED-external base stays verbatim regardless of its shape.
        let external = Config {
            external_env_vars: ["billing.baseUrl".to_string()].into_iter().collect(),
            ..Default::default()
        };
        let external_normalizer = UrlNormalizer::new(&external);
        assert_eq!(
            external_normalizer.consumer_call_path_read("${billing.baseUrl}/charges"),
            "${billing.baseUrl}/charges"
        );

        // A whole-URL opaque variable has no route remainder to key on and is
        // still returned verbatim (the #307 literal-segment gate drops it).
        assert_eq!(
            normalizer.consumer_call_path_read("${this.someBase}"),
            "${this.someBase}"
        );
        assert_eq!(
            normalizer.consumer_call_path_read("${this.someBase}${path}"),
            "${this.someBase}${path}"
        );
    }

    #[test]
    fn test_is_probable_url() {
        let normalizer = UrlNormalizer::default_permissive();

        assert!(normalizer.is_probable_url("/users/123"));
        assert!(normalizer.is_probable_url("https://example.com/api/users"));
        assert!(normalizer.is_probable_url("ENV_VAR:API_URL:/users"));
        assert!(normalizer.is_probable_url("process.env.API_URL + \"/users\""));
        assert!(normalizer.is_probable_url("${API_URL}/users/${userId}"));
        assert!(normalizer.is_probable_url("api/users"));

        assert!(!normalizer.is_probable_url("ordersResp"));
        assert!(!normalizer.is_probable_url("resp.json()"));
        assert!(!normalizer.is_probable_url(""));
    }

    #[test]
    fn test_is_external_via_normalize() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        assert!(
            normalizer
                .normalize("https://api.stripe.com/v1/charges")
                .is_external
        );
        assert!(
            !normalizer
                .normalize("https://user-service.internal/users")
                .is_external
        );
        assert!(
            normalizer
                .normalize("ENV_VAR:GITHUB_API:/repos")
                .is_external
        );
    }

    #[test]
    fn test_is_internal_via_normalize() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        assert!(
            normalizer
                .normalize("https://user-service.internal/users")
                .is_internal
        );
        assert!(normalizer.normalize("ENV_VAR:API_URL:/users").is_internal);
        assert!(
            !normalizer
                .normalize("https://api.stripe.com/v1/charges")
                .is_internal
        );
    }

    #[test]
    fn env_read_after_a_slash_is_a_segment_not_the_base() {
        let config = create_test_config();
        let n = UrlNormalizer::new(&config);
        assert_eq!(n.normalize("/a/${process.env.V}/b").path, "/a/:V/b");
        assert_eq!(n.normalize("${base}/a/${process.env.V}").path, "/a/:V");
        assert_eq!(
            n.normalize("(process.env.A || 'http://x') + '/users'").path,
            "/users"
        );
        assert_eq!(
            n.normalize("`${process.env.ORDER_SERVICE_URL}/api/orders/101`")
                .path,
            "/api/orders/101"
        );
    }

    #[test]
    fn a_choice_segment_is_param_and_no_name_comes_from_a_literal() {
        let config = create_test_config();
        let n = UrlNormalizer::new(&config);
        assert_eq!(n.normalize("/k/${a ? \"x\" : \"y\"}").path, "/k/:param");
        assert_eq!(n.normalize("/k/${name ?? ''}").path, "/k/:name");
        assert_eq!(n.normalize("/k/${row.pr_number}").path, "/k/:pr_number");
    }

    #[test]
    fn test_process_env_pattern() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("process.env.API_URL + \"/users\"");

        assert_eq!(result.path, "/users");
        assert!(result.is_internal);
    }

    #[test]
    fn test_process_env_pattern_with_multiple_segments_and_template_params() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("${process.env.API_URL}/users/${userId}");

        assert_eq!(result.path, "/users/:userId");
        assert!(result.is_internal);
    }

    #[test]
    fn test_process_env_pattern_with_backticks_and_template_params() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("process.env.API_URL + `/users/${userId}`");

        assert_eq!(result.path, "/users/:userId");
        assert!(result.is_internal);
    }

    #[test]
    fn test_process_env_pattern_without_plus_multiple_segments() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("process.env.API_URL/users/123/orders");

        assert_eq!(result.path, "/users/123/orders");
        assert!(result.is_internal);
    }

    #[test]
    fn test_env_var_pattern_with_template_params() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("ENV_VAR:API_URL:/users/${userId}");

        assert_eq!(result.path, "/users/:userId");
        assert!(result.is_internal);
    }

    #[test]
    fn test_normalize_template_literal_strips_trailing_backtick() {
        let config = Config {
            internal_env_vars: ["ORDER_SERVICE_URL"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        };
        let normalizer = UrlNormalizer::new(&config);

        let result = normalizer.normalize("`${process.env.ORDER_SERVICE_URL}/api/orders/101`");
        assert_eq!(result.path, "/api/orders/101");
        assert!(result.is_internal);
    }

    #[test]
    fn test_unknown_domain_treated_as_potentially_internal() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        // Unknown domain - not explicitly internal or external
        let result = normalizer.normalize("https://unknown-service.local/api/data");

        assert_eq!(result.path, "/api/data");
        assert!(!result.is_internal);
        assert!(!result.is_external);
        // Unknown domains are not marked as internal, but also not external
        // This allows them to be matched against endpoints
        let unknown_result = normalizer.normalize("https://unknown-service.local/api/data");
        assert!(!unknown_result.is_internal);
        assert!(!unknown_result.is_external);
    }

    /// `absolute_host` retains a hostname and nothing else. Every shape whose
    /// `stripped_host` is a variable expression standing in for the origin
    /// returns `None`, so a caller retaining the host never records
    /// `${API_URL}` as a domain.
    #[test]
    fn a_type_anchor_is_kept_for_a_route_or_a_host_another_repo_may_declare() {
        let config = Config {
            external_domains: ["https://registry.example".to_string()]
                .into_iter()
                .collect(),
            ..Config::default()
        };
        let normalizer = UrlNormalizer::new(&config);
        for (key, anchored) in [
            ("/oauth/register", true),
            ("https://app.ledger.example/oauth/register", true),
            ("https://registry.example/-/package/x", false),
            ("http://localhost:4100/${url}", false),
            ("http://127.0.0.1:8080/json", false),
            ("${API_BASE}/types/check", false),
        ] {
            assert_eq!(normalizer.anchors_call_type(key), anchored, "{key}");
        }
    }

    #[test]
    fn absolute_host_retains_only_literal_hosts() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        assert_eq!(
            normalizer.absolute_host("https://api.stripe.com/v1/charges"),
            Some("api.stripe.com".to_string())
        );
        assert_eq!(
            normalizer.absolute_host("http://localhost:4002/orders"),
            Some("localhost:4002".to_string()),
            "the port is part of the host the normalizer strips"
        );
        assert_eq!(
            normalizer.absolute_host("//cdn.example.com/asset.js"),
            Some("cdn.example.com".to_string()),
            "a protocol-relative origin is still a literal host"
        );
        assert_eq!(
            normalizer.absolute_host("`https://api.github.com/repos`"),
            Some("api.github.com".to_string()),
            "extraction can hand back the source quoting"
        );

        for no_host in [
            "/api/orders",
            "ENV_VAR:STRIPE_API:/v1/charges",
            "${process.env.STRIPE_API}/v1/charges",
            "${API_URL}/users",
            "https://${host}/v1/charges",
        ] {
            assert_eq!(
                normalizer.absolute_host(no_host),
                None,
                "{} carries no literal host",
                no_host
            );
        }
    }

    /// Retention is not classification: an undeclared host is retained exactly
    /// like a declared one.
    #[test]
    fn absolute_host_ignores_domain_classification() {
        let config = create_test_config();
        let normalizer = UrlNormalizer::new(&config);

        assert_eq!(
            normalizer.absolute_host("https://unknown-service.local/api/data"),
            Some("unknown-service.local".to_string())
        );
        assert!(!normalizer.is_external_host("unknown-service.local"));
        assert!(normalizer.is_external_host("api.stripe.com"));
    }
}
