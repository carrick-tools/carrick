use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// Classification + location for a single service.
///
/// In single-service repos a flat `carrick.json` deserializes directly into one
/// of these (with `directory`/`tsconfig`/`include` left empty). In a monorepo,
/// each entry of the top-level `services` array is one of these — see
/// [`Config::load_services`].
#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct Config {
    #[serde(default)]
    #[serde(rename = "serviceName", alias = "name")]
    pub service_name: Option<String>,
    /// Service root directory, relative to the `carrick.json` location.
    /// `None` means the repository root (single-service mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    /// Path to this service's `tsconfig.json`, relative to `directory`.
    /// `None` lets the sidecar fall back to its default discovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tsconfig: Option<String>,
    /// Extra source roots to pull into this service for type/function
    /// resolution (e.g. shared libraries that are copied in at build time).
    /// Relative to the `carrick.json` location.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
    /// Paths this service's scan leaves out (carrick#1990): patterns in
    /// gitignore syntax, relative to the service's `directory`. A file one
    /// matches is not walked, analysed or typed, and states no row. The
    /// scan prints how many files they left out, and the blob's
    /// `config_json` carries the patterns, so a reader can tell an excluded
    /// file from a missing row ([`crate::file_finder::Exclusion`]).
    ///
    /// Skipped when empty so a config without one serializes byte-identically
    /// into the blob's `config_json`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
    /// Printed GraphQL SDL files that define the operations this service
    /// SERVES (carrick#1099), relative to the `carrick.json` location; glob
    /// patterns are allowed. The declaration for a code-first schema, whose
    /// root fields exist only as builder calls: its printed schema usually
    /// sits in a build folder or under another app's directory, which the
    /// service's own SDL walk never reaches. Every root field those files
    /// define becomes a producer row of THIS service. A pattern that matches
    /// no file is reported by the scan (`graphql::resolve_declared_schemas`),
    /// never silently ignored.
    ///
    /// Skipped when empty so a config without one serializes byte-identically
    /// into the blob's `config_json`.
    #[serde(
        default,
        rename = "graphqlSchemas",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub graphql_schemas: Vec<String>,
    /// The four declared lists are sets, sorted so the blob's `config_json`
    /// writes them in one order on every scan (carrick#1806).
    #[serde(default)]
    #[serde(rename = "internalEnvVars")]
    pub internal_env_vars: BTreeSet<String>,
    #[serde(default)]
    #[serde(rename = "internalDomains")]
    pub internal_domains: BTreeSet<String>,
    #[serde(default)]
    #[serde(rename = "externalEnvVars")]
    pub external_env_vars: BTreeSet<String>,
    #[serde(default)]
    #[serde(rename = "externalDomains")]
    pub external_domains: BTreeSet<String>,
    /// Operations this service declares behind a body-dispatching handler
    /// (carrick#831), resolved from the file's top-level `operations` array by
    /// [`Config::load_services`]. Never written in a service entry directly:
    /// the blocks are declared once for the file and carry the service they
    /// belong to, exactly like the `includes` map.
    ///
    /// Skipped when empty so a config without one serializes byte-identically
    /// into the blob's `config_json`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declared_operations: Vec<DeclaredOperations>,
    /// The directories of this repository's other services that sit inside
    /// this one's `directory`, relative to the `carrick.json` location like
    /// `directory` itself (carrick#553). A file under one of them is that
    /// service's source, so this service's walk leaves it out
    /// ([`crate::file_finder::find_service_files`]).
    ///
    /// Resolved from the whole service list by [`Config::resolve_nested`],
    /// never written in a service entry and never serialized: it restates
    /// what the other entries say, and the blob's `config_json` stays what the
    /// repository declared.
    #[serde(skip)]
    pub nested_directories: Vec<String>,
    /// What the scan read of the committed printed GraphQL schemas for this
    /// service (carrick#5307, `engine::find_printed_graphql_schemas`): the
    /// ones its own code defines, read exactly as `graphql_schemas` entries
    /// are ([`Config::served_graphql_schemas`]), and the root fields that
    /// reading served and asked about, which decide whether its stored index
    /// can be carried. Never serialized, so `config_json` keeps what the
    /// repository declared.
    #[serde(skip)]
    pub printed_graphql: crate::graphql::PrintedSchemas,
}

/// A service directory as the path segments it names, so `workers/edge`,
/// `./workers/edge` and `workers/edge/` are one directory and the repository
/// root (`None`, `.`) is the empty path.
pub fn directory_segments(directory: Option<&str>) -> Vec<&str> {
    directory
        .unwrap_or_default()
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect()
}

/// The `source` value that marks a generated `operations` block.
const GENERATED_SOURCE: &str = "generated";

/// One handler's operations, declared rather than inferred (carrick#831).
///
/// The promotion half of body dispatch. Inference can see that a handler
/// switches on `action` and can name the cases, but it is reading code: those
/// rows are candidates. A block here is the repo stating them, so the rows it
/// produces are facts — and it is the ONLY way a routeless handler (a lambda
/// whose route lives in infrastructure) gets operation rows at all, because
/// the scanner may not invent a route the source does not contain.
///
/// Declared operations REPLACE the inferred ones for the handler they name:
/// two sources for one set would leave a reader guessing which is current, and
/// the repo's own statement is the one that wins.
///
/// A block Carrick Cloud generated carries `"source": "generated"` and its
/// rows are candidates; see `docs/reference/generated-operations.md`.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct DeclaredOperations {
    /// The service (`serviceName`) whose handler this is.
    pub service: String,
    /// The route the handler is served at, as `"POST /types/check-or-upload"`.
    ///
    /// Required for a ROUTELESS handler, which is the case this block mainly
    /// exists for: nothing in the source states the route, so the declaration
    /// has to. Omit it when the route IS in the source, and the block then
    /// promotes whichever of the service's inferred dispatching operations
    /// share its field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// Where the dispatch value is read and which field it is.
    pub dispatch: DeclaredDispatch,
    /// The values the handler answers, one operation each.
    pub operations: Vec<DeclaredOperation>,
    /// `"generated"` on a block Carrick Cloud wrote. Optional, and kept as
    /// written so the blob's `config_json` carries the marker; see
    /// [`DeclaredOperations::is_generated`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The `{ location, field }` half of a declaration: the same two fields a
/// [`crate::dispatch::Dispatch`] carries, without the value (each entry in
/// `operations` supplies its own).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct DeclaredDispatch {
    pub location: crate::dispatch::DispatchLocation,
    pub field: String,
}

/// One declared operation: the value it answers, and optionally the symbol
/// that answers it.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct DeclaredOperation {
    pub value: String,
    /// `"file:symbol"` — where the case is handled. Recorded as the row's
    /// location so a reader lands on the handler rather than on `carrick.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
    /// The line of this entry's `value` key in the `carrick.json` it was read
    /// from; `None` when not read from a tracked file. Never serialized, so
    /// `config_json` keeps what the repo declared.
    #[serde(skip)]
    pub line: Option<u32>,
}

impl DeclaredOperations {
    /// Whether Carrick Cloud generated this block, so its rows are candidates
    /// rather than the repo's own facts. Any other `source` is a written block.
    pub fn is_generated(&self) -> bool {
        self.source.as_deref() == Some(GENERATED_SOURCE)
    }

    /// `(METHOD, path)` when the block declares a route, parsed from
    /// `"POST /types/check-or-upload"`. `None` when it declares none, and an
    /// error when what it declares is not a verb and a path.
    pub fn parsed_route(&self) -> Result<Option<(String, String)>, String> {
        let Some(route) = self.route.as_deref() else {
            return Ok(None);
        };
        let (method, path) = route
            .trim()
            .split_once(char::is_whitespace)
            .ok_or_else(|| {
                format!("`route` must be a method and a path, e.g. \"POST /things\"; got '{route}'")
            })?;
        let path = path.trim();
        if method.trim().is_empty() || !path.starts_with('/') {
            return Err(format!(
                "`route` must be a method and an absolute path, e.g. \"POST /things\"; got '{route}'"
            ));
        }
        Ok(Some((method.trim().to_uppercase(), path.to_string())))
    }
}

/// Call-classification declarations attached to a shared source root.
///
/// The same four fields a service carries, minus everything that places a
/// service in the tree: a shared root is not a service, it is a directory
/// several services pull in.
#[derive(Debug, Deserialize, Default, Clone)]
struct IncludeDeclarations {
    #[serde(default)]
    #[serde(rename = "internalEnvVars")]
    internal_env_vars: BTreeSet<String>,
    #[serde(default)]
    #[serde(rename = "internalDomains")]
    internal_domains: BTreeSet<String>,
    #[serde(default)]
    #[serde(rename = "externalEnvVars")]
    external_env_vars: BTreeSet<String>,
    #[serde(default)]
    #[serde(rename = "externalDomains")]
    external_domains: BTreeSet<String>,
}

/// File-level shape of `carrick.json`: either a single flat service (the flat
/// fields, captured via `flatten`) or an explicit `services` array for a
/// monorepo, plus an optional `includes` map declaring classification for
/// shared source roots. Resolved by [`Config::load_services`].
#[derive(Debug, Deserialize)]
struct RootConfig {
    /// Shared source root (the same path a service names in its `include`) ->
    /// declarations every service that includes it inherits. Lives on the file
    /// rather than on `Config` deliberately: a shared root is declared once for
    /// the repo, not once per service that reaches through it.
    #[serde(default)]
    includes: BTreeMap<String, IncludeDeclarations>,
    /// Declared operations behind body-dispatching handlers (carrick#831),
    /// one block per handler, each naming the service it belongs to. On the
    /// file rather than on a service for the same reason `includes` is: a
    /// declaration is written once for the repo.
    #[serde(default)]
    operations: Vec<DeclaredOperations>,
    #[serde(default)]
    services: Vec<Config>,
    #[serde(flatten)]
    flat: Config,
}

/// Fill `line` on every declared operation from the file text it was parsed
/// from. A parse or shape miss leaves `None`; serde has already accepted the
/// file, so this never fails the load.
fn fill_operation_lines(blocks: &mut [DeclaredOperations], content: &str) {
    let lines = operation_value_lines(content);
    for (block, block_lines) in blocks.iter_mut().zip(lines) {
        for (operation, line) in block.operations.iter_mut().zip(block_lines) {
            operation.line = line;
        }
    }
}

/// The line of each `operations[k].operations[j]` entry's `"value"` key, read
/// with the crate's swc parser on `(` + text + `)`: the wrapper sits on line
/// one, so lines are the file's own.
fn operation_value_lines(content: &str) -> Vec<Vec<Option<u32>>> {
    use swc_common::{FileName, SourceMap, Spanned, sync::Lrc};
    use swc_ecma_ast::{Expr, KeyValueProp, Prop, PropName, PropOrSpread};
    use swc_ecma_parser::{Parser, StringInput, Syntax};

    let map: Lrc<SourceMap> = Default::default();
    let file = map.new_source_file(FileName::Anon.into(), format!("({content})"));
    let Ok(expr) = Parser::new(Syntax::default(), StringInput::from(&*file), None).parse_expr()
    else {
        return Vec::new();
    };

    fn key_value<'a>(object: &'a Expr, name: &str) -> Option<&'a KeyValueProp> {
        let Expr::Object(object) = object else {
            return None;
        };
        object.props.iter().rev().find_map(|prop| {
            let PropOrSpread::Prop(prop) = prop else {
                return None;
            };
            let Prop::KeyValue(pair) = &**prop else {
                return None;
            };
            let key = match &pair.key {
                PropName::Str(text) => text.value.to_string_lossy().into_owned(),
                PropName::Ident(ident) => ident.sym.to_string(),
                _ => return None,
            };
            (key == name).then_some(pair)
        })
    }
    fn elements(array: &Expr) -> Vec<Option<&Expr>> {
        match array {
            Expr::Array(array) => array
                .elems
                .iter()
                .map(|element| element.as_ref().map(|e| &*e.expr))
                .collect(),
            _ => Vec::new(),
        }
    }

    let mut expr: &Expr = &expr;
    while let Expr::Paren(paren) = expr {
        expr = &paren.expr;
    }
    let Some(blocks) = key_value(expr, "operations") else {
        return Vec::new();
    };
    elements(&blocks.value)
        .into_iter()
        .map(|block| {
            let entries = block
                .and_then(|block| key_value(block, "operations"))
                .map(|pair| elements(&pair.value))
                .unwrap_or_default();
            entries
                .into_iter()
                .map(|entry| {
                    let pair = key_value(entry?, "value")?;
                    Some(map.lookup_char_pos(pair.key.span().lo).line as u32)
                })
                .collect()
        })
        .collect()
}

/// Compare include paths by what they name, not by how they were typed:
/// `lambdas/_shared`, `./lambdas/_shared`, and `lambdas/_shared/` are one root.
/// Used only for matching an `includes` key against a service's `include`; the
/// raw strings stay untouched for the engine's path-existence check.
fn normalize_include_path(path: &str) -> String {
    path.trim()
        .trim_start_matches("./")
        .trim_end_matches('/')
        .to_string()
}

impl Config {
    /// The printed schemas this service serves: its `graphqlSchemas` entries
    /// and the committed printed schemas the scan found its code defines
    /// (carrick#5307). The one list every reader of a service's served
    /// schemas resolves ([`crate::graphql::resolve_declared_schemas`]).
    pub fn served_graphql_schemas(&self) -> Vec<String> {
        self.graphql_schemas
            .iter()
            .chain(&self.printed_graphql.files)
            .cloned()
            .collect()
    }

    // Get vec of filepaths and create HashSet from json
    pub fn new(file_paths: Vec<PathBuf>) -> Result<Self, std::io::Error> {
        let mut merged_config = Config::default();
        for path in file_paths.iter() {
            let config_content = std::fs::read_to_string(path)?;
            let config: Config = serde_json::from_str(&config_content)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

            // Use first non-None service_name encountered
            if merged_config.service_name.is_none() {
                merged_config.service_name = config.service_name;
            }

            merged_config
                .internal_env_vars
                .extend(config.internal_env_vars);
            merged_config
                .internal_domains
                .extend(config.internal_domains);
            merged_config
                .external_env_vars
                .extend(config.external_env_vars);
            merged_config
                .external_domains
                .extend(config.external_domains);
        }

        Ok(merged_config)
    }

    /// Resolve a repo's `carrick.json` file(s) into one [`Config`] per service.
    ///
    /// A flat config (no `services` key) yields a single service rooted at the
    /// repository root. A config with a non-empty `services` array yields one
    /// entry per declared service, each carrying its own `directory`,
    /// `tsconfig`, `include`, and call-classification fields. When `services`
    /// is present, any sibling flat fields are ignored. Multiple input files
    /// are concatenated.
    ///
    /// A top-level `includes` map declares call classification for a shared
    /// source root once (`{"lambdas/_shared": {"externalEnvVars": [...]}}`);
    /// every service whose `include` names that root inherits those
    /// declarations, unioned with its own. Inheritance is resolved here, so
    /// nothing downstream sees the map — a service config is complete on its
    /// own. A key no service includes is an error, not a silent no-op.
    ///
    /// This is distinct from [`Config::new`], which merges many repos'
    /// classifiers into one for cross-repo analysis.
    pub fn load_services(file_paths: Vec<PathBuf>) -> Result<Vec<Config>, std::io::Error> {
        let mut services = Vec::new();
        for path in file_paths.iter() {
            let content = std::fs::read_to_string(path)?;
            let mut root: RootConfig = serde_json::from_str(&content)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            fill_operation_lines(&mut root.operations, &content);

            let includes: BTreeMap<String, IncludeDeclarations> = root
                .includes
                .into_iter()
                .map(|(key, decls)| (normalize_include_path(&key), decls))
                .collect();

            let mut file_services = if root.services.is_empty() {
                vec![root.flat]
            } else {
                root.services
            };

            // A pattern the matcher cannot read would leave out nothing, and
            // a reader would take the files it meant as excluded.
            for service in &file_services {
                if let Err(reason) = crate::file_finder::Exclusion::check(&service.exclude) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "{}: `exclude` of service '{}': {reason}",
                            path.display(),
                            service.service_name.as_deref().unwrap_or("(root)")
                        ),
                    ));
                }
            }

            let mut inherited: HashSet<String> = HashSet::new();
            for service in file_services.iter_mut() {
                for raw in service.include.clone() {
                    let key = normalize_include_path(&raw);
                    if let Some(decls) = includes.get(&key) {
                        service.inherit(decls);
                        inherited.insert(key);
                    }
                }
            }

            // Distribute the declared operations to the services they name.
            // Same rule as `includes` below: a block naming a service this
            // file does not declare is dead config that reads as if it
            // applies, so it is an error rather than a silent no-op. The
            // route, when one is declared, is validated here too — a block
            // whose route cannot be parsed would otherwise fail at graph
            // build time, far from the file that is wrong.
            for block in &root.operations {
                if block.operations.is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "{}: `operations` block for service '{}' declares no operations. \
                             List the values the handler answers, or remove the block.",
                            path.display(),
                            block.service
                        ),
                    ));
                }
                if let Err(reason) = block.parsed_route() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "{}: `operations` block for service '{}': {reason}",
                            path.display(),
                            block.service
                        ),
                    ));
                }
                let mut matched = false;
                for service in file_services.iter_mut() {
                    if service.service_name.as_deref() == Some(block.service.as_str()) {
                        service.declared_operations.push(block.clone());
                        matched = true;
                    }
                }
                if !matched {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "{}: `operations` declares a block for service '{}', which this \
                             file does not declare. Name a service from `services`, or remove \
                             the block.",
                            path.display(),
                            block.service
                        ),
                    ));
                }
            }

            // A key no service includes is dead config that reads as if it
            // applies. Same reasoning as the engine's check on a directory that
            // does not exist: silently doing nothing is the failure this
            // feature exists to remove.
            if let Some(unused) = includes.keys().find(|key| !inherited.contains(*key)) {
                // `InvalidInput`, not `InvalidData`: the file parsed fine, its
                // declarations just don't line up. The engine keys off the kind
                // to report this as itself rather than as a parse failure.
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "{}: `includes` declares '{}', which no service lists in its \
                         `include`. Add it to a service's `include`, or remove the entry.",
                        path.display(),
                        unused
                    ),
                ));
            }

            services.extend(file_services);
        }
        Config::resolve_nested(&mut services);
        Ok(services)
    }

    /// Record on each service the directories of the other services that sit
    /// inside its own (carrick#553), so one service's walk does not read
    /// another's source.
    ///
    /// Inside means strictly below: two services that declare the same
    /// directory both read it, because nothing says which of them owns it.
    /// Only the outermost nested directory is kept, since leaving it out
    /// leaves out everything under it.
    ///
    /// Called wherever a service list is produced: [`Config::load_services`]
    /// for a declared list and `service_derivation::resolve` for a derived
    /// one. A list built any other way carries none and walks as it did.
    pub fn resolve_nested(services: &mut [Config]) {
        let segments: Vec<Vec<String>> = services
            .iter()
            .map(|service| {
                directory_segments(service.directory.as_deref())
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            })
            .collect();
        for (index, service) in services.iter_mut().enumerate() {
            let own = &segments[index];
            let mut inside: Vec<&Vec<String>> = segments
                .iter()
                .filter(|other| other.len() > own.len() && other.starts_with(own))
                .collect();
            // Shallowest first, so a directory already covered by one kept
            // before it is dropped.
            inside.sort();
            inside.dedup();
            let mut kept: Vec<&Vec<String>> = Vec::new();
            for candidate in inside {
                if !kept.iter().any(|outer| candidate.starts_with(outer)) {
                    kept.push(candidate);
                }
            }
            service.nested_directories = kept.into_iter().map(|path| path.join("/")).collect();
        }
    }

    /// Union a shared root's declarations into this service's own.
    ///
    /// Union, not override: a service that also declares a name keeps it, and
    /// order of application never changes the result.
    fn inherit(&mut self, decls: &IncludeDeclarations) {
        self.internal_env_vars
            .extend(decls.internal_env_vars.iter().cloned());
        self.internal_domains
            .extend(decls.internal_domains.iter().cloned());
        self.external_env_vars
            .extend(decls.external_env_vars.iter().cloned());
        self.external_domains
            .extend(decls.external_domains.iter().cloned());
    }

    pub fn is_internal_call(&self, route: &str) -> bool {
        // Check if route starts with any internal env var
        if route.starts_with("ENV_VAR:") {
            let parts: Vec<&str> = route.split(':').collect();
            if parts.len() >= 2 {
                let env_var = parts[1];
                return self.internal_env_vars.iter().any(|var| var == env_var);
            }
        }

        // Check if route starts with any internal domain
        self.internal_domains
            .iter()
            .any(|domain| route.starts_with(domain))
    }

    /// True when `env_var` is declared in `externalEnvVars`.
    ///
    /// The same set [`Self::is_external_call`] consults for an
    /// `ENV_VAR:<name>:<path>` route, exposed by name so a caller already
    /// holding the variable name does not rebuild the route to ask. Keeping one
    /// implementation matters: a second copy of the membership test is how the
    /// egress channel would come to name a variable the matcher classifies
    /// differently.
    pub fn is_external_env_var(&self, env_var: &str) -> bool {
        self.external_env_vars.contains(env_var)
    }

    /// The service as
    /// [`crate::workspace_resolver::WorkspaceIndex::build_with_aliases`]
    /// takes it: its directory and the `tsconfig` this entry names, both
    /// relative to the repo root, so its files are read under the config the
    /// one rule picks (carrick#3497, `docs/reference/module-resolution.md`).
    ///
    /// Every service gets one, named or not, except a Deno service: Deno
    /// import maps are read from the tree whether or not they are named, and
    /// its files keep the nearest config.
    pub fn alias_scope(&self, repo_root: &Path) -> Option<crate::module_aliases::ServiceScope> {
        if crate::deno_support::service_manifest(repo_root, self).is_some() {
            return None;
        }
        let dir = crate::workspace_resolver::normalize(Path::new(
            self.directory.as_deref().unwrap_or(""),
        ));
        let named = self
            .tsconfig
            .as_deref()
            .map(|config| crate::workspace_resolver::normalize(&dir.join(config)));
        Some(crate::module_aliases::ServiceScope { dir, named })
    }

    pub fn is_external_call(&self, route: &str) -> bool {
        // Check if route starts with any external env var
        if route.starts_with("ENV_VAR:") {
            let parts: Vec<&str> = route.split(':').collect();
            if parts.len() >= 2 {
                return self.is_external_env_var(parts[1]);
            }
        }

        // Check if route starts with any external domain
        self.external_domains
            .iter()
            .any(|domain| route.starts_with(domain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_with_service_name() {
        let json = r#"{
            "serviceName": "order-service",
            "internalEnvVars": ["USER_SERVICE_URL"],
            "externalEnvVars": ["STRIPE_API"]
        }"#;

        let config: Config = serde_json::from_str(json).unwrap();
        assert_eq!(config.service_name, Some("order-service".to_string()));
        assert!(config.internal_env_vars.contains("USER_SERVICE_URL"));
        assert!(config.external_env_vars.contains("STRIPE_API"));
    }

    #[test]
    fn test_is_internal_call() {
        let config = Config {
            internal_env_vars: ["USER_SERVICE_URL".to_string()].into_iter().collect(),
            internal_domains: ["https://api.internal.com".to_string()]
                .into_iter()
                .collect(),
            ..Default::default()
        };

        // ENV_VAR pattern matching
        assert!(config.is_internal_call("ENV_VAR:USER_SERVICE_URL:/users"));
        assert!(!config.is_internal_call("ENV_VAR:UNKNOWN_URL:/users"));

        // Domain matching (route must start with domain)
        assert!(config.is_internal_call("https://api.internal.com/users"));
        assert!(!config.is_internal_call("https://unknown.com/users"));
    }

    #[test]
    fn test_is_external_call() {
        let config = Config {
            external_env_vars: ["STRIPE_API".to_string()].into_iter().collect(),
            external_domains: ["https://api.stripe.com".to_string()].into_iter().collect(),
            ..Default::default()
        };

        // ENV_VAR pattern matching
        assert!(config.is_external_call("ENV_VAR:STRIPE_API:/charges"));
        assert!(!config.is_external_call("ENV_VAR:UNKNOWN_URL:/users"));

        // Domain matching (route must start with domain)
        assert!(config.is_external_call("https://api.stripe.com/charges"));
        assert!(!config.is_external_call("https://unknown.com/users"));
    }

    #[test]
    fn test_flat_config_has_no_directory() {
        // A flat single-service config leaves the monorepo fields empty.
        let json = r#"{
            "serviceName": "order-service",
            "internalEnvVars": ["USER_SERVICE_URL"]
        }"#;
        let config: Config = serde_json::from_str(json).unwrap();
        assert_eq!(config.directory, None);
        assert_eq!(config.tsconfig, None);
        assert!(config.include.is_empty());
    }

    /// carrick#1411, carrick#3497: the scope a service hands the module
    /// resolver. A service that names no config still gets one, and a Deno
    /// config is not a tsconfig even when `tsconfig` names it.
    #[test]
    fn alias_scope_names_the_service_and_its_config() {
        use crate::module_aliases::ServiceScope;
        let repo = tempfile::tempdir().unwrap();
        let with_config: Config = serde_json::from_str(
            r#"{ "name": "api", "directory": "./apps/api/", "tsconfig": "../../tsconfig.build.json" }"#,
        )
        .unwrap();
        assert_eq!(
            with_config.alias_scope(repo.path()),
            Some(ServiceScope {
                dir: PathBuf::from("apps/api"),
                named: Some(PathBuf::from("tsconfig.build.json")),
            }),
            "both paths are normalized and repo-relative"
        );

        let flat: Config =
            serde_json::from_str(r#"{ "name": "api", "tsconfig": "tsconfig.json" }"#).unwrap();
        assert_eq!(
            flat.alias_scope(repo.path()),
            Some(ServiceScope {
                dir: PathBuf::from(""),
                named: Some(PathBuf::from("tsconfig.json")),
            }),
            "a flat config governs the whole repo"
        );

        let no_config: Config =
            serde_json::from_str(r#"{ "name": "api", "directory": "apps/api" }"#).unwrap();
        assert_eq!(
            no_config.alias_scope(repo.path()),
            Some(ServiceScope {
                dir: PathBuf::from("apps/api"),
                named: None,
            })
        );

        for deno in ["deno.json", "deno.jsonc", "apps/api/deno.jsonc"] {
            let config: Config =
                serde_json::from_str(&format!(r#"{{ "name": "api", "tsconfig": "{deno}" }}"#))
                    .unwrap();
            assert_eq!(config.alias_scope(repo.path()), None, "{deno}");
        }
    }

    #[test]
    fn test_service_entry_uses_name_alias() {
        // Inside `services`, `name` is accepted as an alias for `serviceName`.
        let json = r#"{ "name": "mcp-server", "directory": "lambdas/mcp-server" }"#;
        let config: Config = serde_json::from_str(json).unwrap();
        assert_eq!(config.service_name, Some("mcp-server".to_string()));
        assert_eq!(config.directory, Some("lambdas/mcp-server".to_string()));
    }

    #[test]
    fn test_load_services_flat_yields_single_service() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{ "serviceName": "single", "internalDomains": ["api.internal.com"] }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].service_name, Some("single".to_string()));
        assert_eq!(services[0].directory, None);
        assert!(services[0].internal_domains.contains("api.internal.com"));
    }

    #[test]
    fn test_load_services_array_yields_one_per_service() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "services": [
                    {
                        "name": "check-or-upload",
                        "directory": "lambdas/check-or-upload",
                        "include": ["lambdas/_shared"],
                        "internalEnvVars": ["CARRICK_API_ENDPOINT"]
                    },
                    {
                        "name": "dashboard",
                        "directory": "app",
                        "tsconfig": "tsconfig.json"
                    }
                ]
            }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        assert_eq!(services.len(), 2);

        let first = &services[0];
        assert_eq!(first.service_name, Some("check-or-upload".to_string()));
        assert_eq!(first.directory, Some("lambdas/check-or-upload".to_string()));
        assert_eq!(first.include, vec!["lambdas/_shared".to_string()]);
        assert!(first.internal_env_vars.contains("CARRICK_API_ENDPOINT"));

        let second = &services[1];
        assert_eq!(second.service_name, Some("dashboard".to_string()));
        assert_eq!(second.directory, Some("app".to_string()));
        assert_eq!(second.tsconfig, Some("tsconfig.json".to_string()));
    }

    #[test]
    fn test_includes_declarations_are_inherited_by_including_services() {
        // The carrick#387 shape: one shared root, declared once, inherited by
        // every service that pulls it in — and by nothing else.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "includes": {
                    "lambdas/_shared": {
                        "externalEnvVars": ["GITHUB_API_BASE"],
                        "externalDomains": ["https://api.github.com"],
                        "internalEnvVars": ["CARRICK_API_ENDPOINT"],
                        "internalDomains": ["https://api.carrick.tools"]
                    }
                },
                "services": [
                    {
                        "name": "check-or-upload",
                        "directory": "lambdas/check-or-upload",
                        "include": ["lambdas/_shared"]
                    },
                    {
                        "name": "mcp-server",
                        "directory": "lambdas/mcp-server",
                        "include": ["lambdas/_shared"]
                    },
                    {
                        "name": "dashboard",
                        "directory": "app"
                    }
                ]
            }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        assert_eq!(services.len(), 3);

        // Every service that includes the root inherits, not just the first.
        for service in &services[..2] {
            assert!(service.external_env_vars.contains("GITHUB_API_BASE"));
            assert!(service.external_domains.contains("https://api.github.com"));
            assert!(service.internal_env_vars.contains("CARRICK_API_ENDPOINT"));
            assert!(
                service
                    .internal_domains
                    .contains("https://api.carrick.tools")
            );
            assert!(service.is_external_call("ENV_VAR:GITHUB_API_BASE:/repos"));
        }

        // A service that does not include the root inherits nothing.
        let dashboard = &services[2];
        assert!(dashboard.external_env_vars.is_empty());
        assert!(dashboard.external_domains.is_empty());
        assert!(dashboard.internal_env_vars.is_empty());
        assert!(dashboard.internal_domains.is_empty());
        assert!(!dashboard.is_external_call("ENV_VAR:GITHUB_API_BASE:/repos"));
    }

    #[test]
    fn test_includes_declarations_union_with_the_services_own() {
        // Inherited declarations are added to the service's own, never replace
        // them, and a name declared in both places is still just declared.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "includes": {
                    "lambdas/_shared": {
                        "externalEnvVars": ["GITHUB_API_BASE", "SHARED_AND_OWN"]
                    }
                },
                "services": [
                    {
                        "name": "check-or-upload",
                        "directory": "lambdas/check-or-upload",
                        "include": ["lambdas/_shared"],
                        "externalEnvVars": ["STRIPE_API", "SHARED_AND_OWN"],
                        "internalEnvVars": ["CARRICK_API_ENDPOINT"]
                    }
                ]
            }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        let service = &services[0];
        assert!(service.external_env_vars.contains("GITHUB_API_BASE"));
        assert!(service.external_env_vars.contains("STRIPE_API"));
        assert!(service.external_env_vars.contains("SHARED_AND_OWN"));
        assert_eq!(service.external_env_vars.len(), 3);
        assert!(service.internal_env_vars.contains("CARRICK_API_ENDPOINT"));
    }

    #[test]
    fn test_includes_key_matching_ignores_path_spelling() {
        // `./lambdas/_shared/` and `lambdas/_shared` name one root.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "includes": {
                    "./lambdas/_shared/": { "externalEnvVars": ["GITHUB_API_BASE"] }
                },
                "services": [
                    { "name": "a", "directory": "lambdas/a", "include": ["lambdas/_shared"] }
                ]
            }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        assert!(services[0].external_env_vars.contains("GITHUB_API_BASE"));
    }

    #[test]
    fn test_includes_apply_to_a_flat_single_service_config() {
        // A flat config can carry `include` too, so it inherits the same way.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "serviceName": "single",
                "include": ["packages/shared"],
                "includes": {
                    "packages/shared": { "externalDomains": ["https://api.github.com"] }
                }
            }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].service_name, Some("single".to_string()));
        assert!(services[0].is_external_call("https://api.github.com/repos"));
    }

    #[test]
    fn test_includes_key_no_service_includes_is_an_error() {
        // Dead config reads as if it applies; fail loudly instead.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "includes": {
                    "lambdas/_shard": { "externalEnvVars": ["GITHUB_API_BASE"] }
                },
                "services": [
                    { "name": "a", "directory": "lambdas/a", "include": ["lambdas/_shared"] }
                ]
            }"#,
        )
        .unwrap();

        let err = Config::load_services(vec![path]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        let message = err.to_string();
        assert!(message.contains("lambdas/_shard"), "{message}");
        assert!(message.contains("include"), "{message}");
        assert!(message.contains("carrick.json"), "{message}");
    }

    /// carrick#1990: a flat config and a service entry both take `exclude`,
    /// and a line that is no pattern fails the scan rather than excluding
    /// nothing.
    #[test]
    fn exclude_is_read_from_both_shapes_and_a_bad_pattern_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let flat = dir.path().join("flat.json");
        std::fs::write(&flat, r#"{ "exclude": ["scripts/"] }"#).unwrap();
        let services = Config::load_services(vec![flat]).unwrap();
        assert_eq!(services[0].exclude, ["scripts/"]);

        let nested = dir.path().join("nested.json");
        std::fs::write(
            &nested,
            r#"{ "services": [{ "name": "web", "directory": "web", "exclude": ["scratch/"] }] }"#,
        )
        .unwrap();
        let services = Config::load_services(vec![nested]).unwrap();
        assert_eq!(services[0].exclude, ["scratch/"]);

        let bad = dir.path().join("carrick.json");
        std::fs::write(
            &bad,
            r#"{ "services": [{ "name": "web", "directory": "web", "exclude": ["src/\\"] }] }"#,
        )
        .unwrap();
        let err = Config::load_services(vec![bad]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        let message = err.to_string();
        assert!(message.contains("`src/\\`"), "{message}");
        assert!(message.contains("web"), "{message}");
    }

    /// carrick#831: an `operations` block reaches the service it names, route
    /// and all, and a value list becomes one declared operation each.
    #[test]
    fn operations_block_reaches_the_service_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "operations": [{
                    "service": "check-or-upload",
                    "route": "post /types/check-or-upload",
                    "dispatch": { "location": "body", "field": "action" },
                    "operations": [
                        { "value": "search-by-intent", "handler": "lambdas/check-or-upload/index.ts:handleSearchByIntent" },
                        { "value": "upload-logs" }
                    ]
                }],
                "services": [
                    { "name": "check-or-upload", "directory": "lambdas/check-or-upload" },
                    { "name": "mcp-server", "directory": "lambdas/mcp-server" }
                ]
            }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        let named = |name: &str| {
            services
                .iter()
                .find(|s| s.service_name.as_deref() == Some(name))
                .unwrap()
        };
        let block = &named("check-or-upload").declared_operations[0];
        assert_eq!(block.operations.len(), 2);
        assert_eq!(
            block.parsed_route().unwrap(),
            Some(("POST".to_string(), "/types/check-or-upload".to_string())),
            "the verb is canonicalised, the path is kept verbatim"
        );
        assert!(
            named("mcp-server").declared_operations.is_empty(),
            "a block reaches only the service it names"
        );
    }

    /// C16 T3: the `source` marker survives into the blob's `config_json`
    /// (the struct is what is re-serialised), and a block without it
    /// serialises with no `source` key at all.
    #[test]
    fn the_generated_marker_round_trips_through_config_json() {
        let marked: DeclaredOperations = serde_json::from_str(
            r#"{ "service": "s", "route": "POST /rpc",
                 "dispatch": { "location": "body", "field": "kind" },
                 "operations": [{ "value": "a" }], "source": "generated" }"#,
        )
        .unwrap();
        assert!(marked.is_generated());
        let config = Config {
            declared_operations: vec![marked.clone()],
            ..Default::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains(r#""source":"generated""#), "{json}");
        let back: Config = serde_json::from_str(&json).unwrap();
        assert!(back.declared_operations[0].is_generated());

        let unmarked = DeclaredOperations {
            source: None,
            ..marked
        };
        let json = serde_json::to_string(&unmarked).unwrap();
        assert!(!json.contains("source"), "{json}");
    }

    /// A block naming a service the file does not declare is dead config that
    /// reads as if it applies — the same failure the unused `includes` key is.
    #[test]
    fn operations_block_for_an_unknown_service_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "operations": [{
                    "service": "check-or-uplaod",
                    "dispatch": { "location": "body", "field": "action" },
                    "operations": [{ "value": "upload-logs" }]
                }],
                "services": [{ "name": "check-or-upload", "directory": "lambdas/check-or-upload" }]
            }"#,
        )
        .unwrap();

        let err = Config::load_services(vec![path]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("check-or-uplaod"), "{err}");
    }

    /// A route that is not a verb and an absolute path fails at LOAD, beside
    /// the file that is wrong, rather than at graph-build time.
    #[test]
    fn operations_block_with_an_unreadable_route_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "operations": [{
                    "service": "a",
                    "route": "/types/check-or-upload",
                    "dispatch": { "location": "body", "field": "action" },
                    "operations": [{ "value": "upload-logs" }]
                }],
                "services": [{ "name": "a", "directory": "a" }]
            }"#,
        )
        .unwrap();

        let err = Config::load_services(vec![path]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("method and a"), "{err}");
    }

    #[test]
    fn test_load_services_empty_array_falls_back_to_flat() {
        // An explicit-but-empty `services` array falls back to the flat fields,
        // so the repo is still treated as one service.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(&path, r#"{ "serviceName": "flat", "services": [] }"#).unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].service_name, Some("flat".to_string()));
    }

    /// carrick#1099: `graphqlSchemas` is per service, and a service without
    /// one serializes into `config_json` exactly as it did before the field.
    #[test]
    fn test_graphql_schemas_are_per_service_and_absent_when_unset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{ "services": [
                { "serviceName": "api", "directory": "api",
                  "graphqlSchemas": ["web/dist/**/*.graphql"] },
                { "serviceName": "web", "directory": "web" }
            ] }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        assert_eq!(services[0].graphql_schemas, vec!["web/dist/**/*.graphql"]);
        assert!(services[1].graphql_schemas.is_empty());

        let declaring = serde_json::to_value(&services[0]).unwrap();
        assert_eq!(
            declaring["graphqlSchemas"],
            serde_json::json!(["web/dist/**/*.graphql"])
        );
        let plain = serde_json::to_value(&services[1]).unwrap();
        assert!(plain.get("graphqlSchemas").is_none(), "{plain}");
    }

    /// carrick#1806: the blob's `config_json` is this serialization, so two
    /// scans of one tree must write it byte for byte the same whatever order
    /// the declared lists were read in. Forty entries per list: with a
    /// handful, two hash orders can coincide by chance.
    #[test]
    fn test_config_serializes_identically_whatever_the_insertion_order() {
        let config_inserted_in = |order: &[usize]| -> Config {
            let list = |prefix: &str| order.iter().map(|i| format!("{prefix}_{i:02}")).collect();
            Config {
                service_name: Some("api".to_string()),
                internal_env_vars: list("INTERNAL_URL"),
                internal_domains: list("internal.example"),
                external_env_vars: list("EXTERNAL_URL"),
                external_domains: list("external.example"),
                ..Config::default()
            }
        };
        let forward: Vec<usize> = (0..40).collect();
        let reversed: Vec<usize> = forward.iter().rev().copied().collect();

        let first = serde_json::to_string(&config_inserted_in(&forward)).unwrap();
        let second = serde_json::to_string(&config_inserted_in(&reversed)).unwrap();

        assert_eq!(first, second);
    }

    /// carrick#553. A declared list states which services sit inside which,
    /// and the loader resolves it: the outermost nested directory of each,
    /// whatever the spelling, and nothing for a twin or for a neighbour whose
    /// name only starts the same way. None of it is serialized, so the blob's
    /// `config_json` stays what the file declared.
    #[test]
    fn test_load_services_resolves_the_services_nested_in_each() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
                "services": [
                    { "name": "storefront", "directory": "." },
                    { "name": "edge", "directory": "./workers/edge/" },
                    { "name": "edge-cron", "directory": "workers/edge/cron" },
                    { "name": "edge-tools", "directory": "workers/edge-tools" },
                    { "name": "reports", "directory": "tools/reports" },
                    { "name": "reports-twin", "directory": "tools/reports/" }
                ]
            }"#,
        )
        .unwrap();

        let services = Config::load_services(vec![path]).unwrap();
        let nested = |name: &str| -> Vec<String> {
            services
                .iter()
                .find(|service| service.service_name.as_deref() == Some(name))
                .unwrap()
                .nested_directories
                .clone()
        };
        // Outermost only: leaving `workers/edge` out leaves its cron job out.
        assert_eq!(
            nested("storefront"),
            ["tools/reports", "workers/edge", "workers/edge-tools"]
        );
        assert_eq!(nested("edge"), ["workers/edge/cron"]);
        assert!(nested("edge-cron").is_empty());
        assert!(nested("edge-tools").is_empty());
        assert!(nested("reports").is_empty());
        assert!(nested("reports-twin").is_empty());

        let written = serde_json::to_string(&services).unwrap();
        assert!(!written.contains("nested"), "{written}");
    }

    /// A flat config is one service at the root with nothing inside it.
    #[test]
    fn test_a_single_service_has_nothing_nested() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(&path, r#"{ "name": "single" }"#).unwrap();
        let services = Config::load_services(vec![path]).unwrap();
        assert!(services[0].nested_directories.is_empty());
    }

    /// carrick-cloud#3422 S1: each declared operation records the line of its
    /// `value` key, and the line never reaches `config_json`.
    #[test]
    fn declared_operations_record_the_line_of_their_value_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("carrick.json");
        std::fs::write(
            &path,
            r#"{
  "services": [
    { "name": "rpc", "directory": "." }
  ],
  "operations": [
    {
      "service": "rpc",
      "route": "POST /rpc",
      "dispatch": { "location": "body", "field": "kind" },
      "operations": [
        { "value": "a" },
        {
          "handler": "src/a.ts:b",
          "value": "b"
        }
      ]
    },
    {
      "service": "rpc",
      "route": "POST /other",
      "dispatch": { "location": "body", "field": "kind" },
      "operations": [{ "value": "c" }]
    }
  ]
}
"#,
        )
        .unwrap();
        let services = Config::load_services(vec![path]).unwrap();
        let blocks = &services[0].declared_operations;
        let lines: Vec<Vec<Option<u32>>> = blocks
            .iter()
            .map(|block| block.operations.iter().map(|op| op.line).collect())
            .collect();
        assert_eq!(lines, vec![vec![Some(11), Some(14)], vec![Some(22)]]);
        let json = serde_json::to_string(&services[0]).unwrap();
        assert!(
            !json.contains("\"line\""),
            "config_json keeps no line: {json}"
        );
    }
}
