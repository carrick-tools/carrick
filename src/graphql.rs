//! Deterministic GraphQL contract extraction.
//!
//! Producers are SDL schemas: `.graphql`/`.gql` files and `gql`/`graphql`
//! tagged template literals containing type-system definitions. Consumers are
//! executable documents: tagged template literals and `.graphql` files
//! containing operations. Everything here is parse-based — no LLM. Sources
//! that fail to parse (e.g. documents with interpolations mid-token) are
//! skipped silently: per the brittleness guardrails, drift findings may only
//! come from deterministic evidence, so a miss is a coverage gap, never a
//! false positive.
//!
//! Out of scope by design: Relay compiled artifacts and persisted-query
//! manifests (no document in source). A code-first schema (root fields built
//! by calls, e.g. Pothos/TypeGraphQL/Nexus) states no SDL in source; its
//! printed schema is read when the service names it in `graphqlSchemas`
//! (carrick#1099, [`resolve_declared_schemas`]) or when the scan finds a
//! committed schema file whose root fields the service's code defines
//! ([`printed_schema_server`], carrick#5307), and the scan report
//! hints at that setting when a GraphQL-using server indexes no schema fields
//! ([`service_notices`]).
//!
//! A document is a call only when the schema it is written against is served
//! here: [`SchemaCatalogue`] attributes each document to a schema file, and a
//! document against a committed schema no service serves is a call to someone
//! else's API (carrick#1134). User-facing description: README, "GraphQL
//! documents for another team's API".

use crate::operation::{GraphqlOperationKind, OperationKey};
use crate::parser::parse_file;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use swc_common::errors::{ColorConfig, Handler};
use swc_common::{GLOBALS, Globals, SourceMap, Spanned, sync::Lrc};
use swc_ecma_ast::{
    CallExpr, Callee, Expr, ImportDecl, ImportSpecifier, TaggedTpl, TsEntityName, TsType,
    TsTypeElement, VarDeclarator,
};
use swc_ecma_visit::{Visit, VisitWith};
use tracing::debug;
use walkdir::WalkDir;

/// A producer or consumer GraphQL operation with its source location.
#[derive(Debug, Clone)]
pub struct GraphqlOp {
    pub key: OperationKey,
    pub file_path: PathBuf,
    pub line: u32,
    /// 1-based line in `file_path` where the GraphQL text this operation was
    /// parsed from begins: `1` for a `.graphql`/`.gql` file, the template's
    /// line for a tagged template. `(file_path, document_line)` names one
    /// document, the unit a document is attributed to a schema by
    /// ([`SchemaCatalogue::attribute`], carrick#1134).
    pub document_line: u32,
    /// PRODUCER-only: the byte, in `file_path`, where the field's name token
    /// begins. Two fields on one line differ here, so a site saved for each
    /// stays two sites (carrick#3989). `0` on a consumer. In a tagged template
    /// it counts from the template's first byte in the host file; a template
    /// holding `${}` placeholders is read with the placeholders cut out, so
    /// there it is a stable key, not an exact byte.
    pub name_offset: u32,
    /// Deterministic type anchor (`primary_type_symbol`), mirroring the
    /// HTTP/socket anchors (#248). For SDL producers this is the root field's
    /// SDL type expression rendered to its canonical form (`Order`, `Order!`,
    /// `[Order!]!`) — the only anchor source available without a
    /// framework-specific SDL-field → TS-resolver mapping (that mapping is
    /// follow-up #268). Document consumers carry no SDL type, so this stays `None`.
    pub primary_type_symbol: Option<String>,
    /// Consumer's bound TS result type, captured deterministically at the
    /// `client.request<T>(DOC)` call site (mirrors `SocketOp::payload_type_symbol`,
    /// #245). For a consumer that binds the document to a named result type
    /// (`request<OrderView>`) or a single-property wrapper whose key is the
    /// operation field (`request<{ order: OrderView }>`), this is the inner
    /// symbol (`OrderView`); `None` for producers and for consumers with no
    /// typed call site. This is the consumer anchor the SDL path can't provide.
    pub payload_type_symbol: Option<String>,
    /// Module specifier the consumer's bound type is imported from, paired with
    /// `payload_type_symbol`. `None` when the symbol is declared in the same file
    /// or no call site was matched.
    pub payload_type_source: Option<String>,
    /// PRODUCER-only: the file whose resolver implements this schema field,
    /// joined in from the file-analyzer's `graphql_operations` (Stage B1). The
    /// producer's real response contract is the resolver function's RETURN type
    /// expanded (`Promise<ApiResponse<Order>>` → `{ data: …, errors }`), which
    /// the SDL alone can't give, so this points the `FunctionReturn` infer
    /// request at the resolver. `None` for SDL producers with no matched LLM op,
    /// and always `None` for consumers (they anchor on `payload_type_symbol`).
    pub resolver_file: Option<PathBuf>,
    /// PRODUCER-only: 1-based line where the resolver function is defined,
    /// paired with `resolver_file`. Anchors the `FunctionReturn` infer request.
    /// `None` whenever `resolver_file` is `None`.
    pub resolver_line: Option<u32>,
    /// PRODUCER-only: where the schema-keyed field reader placed this root
    /// field (carrick#1295). It is the one answer to where the resolver is:
    /// it serves the row and, as `resolver_file`/`resolver_line`, anchors the
    /// producer's type. The model's resolver and backing-type claims are
    /// ignored for a field the reader placed. `None` when the reader did not
    /// claim the field.
    pub schema_keyed_place: Option<SchemaKeyedPlace>,
    /// PRODUCER-only fallback (#248): the co-located TS type that declares this
    /// field's response shape when NO resolver function exists (e.g. an SDL
    /// `orders: [Order!]!` field backed by `interface Order`, with no
    /// `resolveOrders`). Located by the file-analyzer (`graphql_operations`
    /// `primary_type_symbol`), it is bundled + structurally expanded + wrapped in
    /// the SDL list depth by the type sidecar — the deterministic half of the
    /// LLM-locate/scanner-expand split. `None` when a resolver was matched (the
    /// `FunctionReturn` path wins) or nothing was located. Paired with
    /// `resolver_file`, which is set to the analyzed file the entry came from.
    pub response_type_symbol: Option<String>,
    /// PRODUCER-only: import specifier the `response_type_symbol` is declared in
    /// (`./types/order`), resolved against `resolver_file`. `None` when the type
    /// is declared in `resolver_file` itself. Null whenever
    /// `response_type_symbol` is null.
    pub response_type_source: Option<String>,
    /// CONSUMER-only fallback (#268): the co-located TS type describing a
    /// document's RESULT shape when the deterministic pass found no explicit
    /// call-site generic (`TaggedTplVisitor::capture_request_call` never
    /// matched, so `payload_type_symbol` is `None`). Located by the
    /// file-analyzer (`graphql_consumer_locates`), it is bundled + structurally
    /// expanded by the type sidecar through the same path
    /// `payload_type_symbol` uses — the deterministic half of the
    /// LLM-locate/scanner-expand split (mirrors the producer `response_type_symbol`
    /// fallback). `None` when the deterministic anchor already exists (that
    /// signal always wins — see the engine merge's isolation guard) or nothing
    /// was located. Always `None` for producers.
    pub consumer_located_type_symbol: Option<String>,
    /// CONSUMER-only: import specifier the `consumer_located_type_symbol` type is
    /// declared in (`./types/order`), resolved against `file_path` (the
    /// consuming file itself — the join is scoped per-file, so there is no
    /// separate "located file" the way producers have a distinct
    /// `resolver_file`). `None` when the type is declared in `file_path` itself.
    /// Null whenever `consumer_located_type_symbol` is null.
    pub consumer_located_type_source: Option<String>,
    /// CONSUMER-only: where the declaration of the document a call executes
    /// states this field's result type (carrick#1761), read from the AST by
    /// [`crate::graphql_document_sites`]. Deterministic, so a model locate
    /// never overrides it (the engine merge's isolation guard). `None` for
    /// producers, for rows not placed at a call, and for a declaration that
    /// states no result type this pass can read.
    pub declared_result_type: Option<crate::graphql_document_sites::DeclaredFieldType>,
    /// CONSUMER-only: the operation this row's field is selected in, as its
    /// document states it: every root field and the key each one's value has
    /// in the result. A located result type is read against it (carrick#1760).
    /// `None` for producers.
    pub operation: Option<crate::graphql_document_sites::DocumentOperation>,
    /// CONSUMER-only: where the result type the model located for this row
    /// (`consumer_located_type_symbol`) states the field's type, when that
    /// type is the result of the row's whole operation rather than the field's
    /// payload (carrick#1760), read from the AST by
    /// [`crate::graphql_document_sites::read_located_result_types`]. When set,
    /// the located symbol is never bundled: the row reads this property's type
    /// instead. `None` otherwise.
    pub located_field_type: Option<crate::graphql_document_sites::DeclaredFieldType>,
    /// CONSUMER-only: the schema identity the document this operation was
    /// parsed from is bound to, set by [`ConsumerAttribution::apply`] on every
    /// consumer it keeps and carried onto the call row
    /// (`calls[].schema_binding`). `None` for producers and before
    /// attribution runs.
    pub schema_binding: Option<SchemaBinding>,
    /// CONSUMER-only: the fields this row's operation selects under its field
    /// that the schema it is sent to does not declare, set by
    /// [`SchemaCatalogue::read_undeclared_selections`] on a row bound to a
    /// served schema and carried onto the call row
    /// (`calls[].undeclared_selection`). `None` when every selected field is
    /// declared, and for producers.
    pub undeclared_selection: Option<crate::graphql_selection::UndeclaredSelection>,
    /// PRODUCER-only: the root field's argument list as the SDL declares it
    /// (carrick#1158), the request half of the operation's contract. `None`
    /// for a field with no arguments and for every consumer.
    pub arguments: Option<SdlArguments>,
    /// PRODUCER-only: the name of the root type that declares this field
    /// (`Query`, or the name a `schema { query: RootQuery }` gives it), the
    /// key of [`GraphqlTypes`] the response is read from (carrick#4403).
    /// `None` for every consumer.
    pub sdl_root_type: Option<String>,
    /// CONSUMER-only, scan-local (never written to the blob): the row sits at
    /// a call whose generated document module is not on the scanned tree
    /// (carrick#4642), so its result type is unread for that reason and no
    /// other. Holds the canonical path of the `.graphql` document file the
    /// operation was read from. The capture states `unresolved_import` where
    /// it would state `not_located`, or the schema-read text below.
    pub absent_module_document: Option<PathBuf>,
    /// CONSUMER-only, scan-local: the result type printed from the served
    /// schema and this row's selection, for a row whose generated module is
    /// absent ([`SchemaCatalogue::read_schema_result_types`]). `None` when
    /// nothing was stated.
    pub schema_result_type: Option<SchemaReadType>,
}

/// A result type read from a served schema and an operation's selection
/// (carrick#5500).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaReadType {
    /// The printed TypeScript type of the root field's payload.
    pub text: String,
    /// The repo-relative schema files that serve the root field, sorted: the
    /// files the text was read from, which a change to any of them changes.
    pub schemas: Vec<PathBuf>,
}

/// A schema root field's arguments, printed from the SDL (carrick#1158).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdlArguments {
    /// The field and its argument list, as SDL:
    /// `createInvoice(input: CreateInvoiceInput!, dryRun: Boolean = false)`.
    pub signature: String,
    /// The named types the arguments reference, list and non-null markers
    /// stripped, in argument order and deduplicated.
    pub named_types: Vec<String>,
}

/// An `input`, `enum` or `scalar` declaration an argument list can reference,
/// printed from the SDL it is declared in (carrick#1158).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdlInputDeclaration {
    /// The declaration as SDL, descriptions included.
    pub text: String,
    /// Whether this is an `input` object, the kind a request type is named by.
    pub input_object: bool,
    /// The named types an `input` object's fields reference, in field order.
    pub references: Vec<String>,
}

/// Where the schema-keyed field reader placed a root field (carrick#1295).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaKeyedPlace {
    /// One place: the file as the scan walked it and the line of the field's
    /// property.
    At { file: PathBuf, line: u32 },
    /// Two or more places: the row stays on its schema line, and the model's
    /// location does not break the tie.
    Ambiguous,
}

#[derive(Debug, Clone, Default)]
pub struct GraphqlExtraction {
    /// Schema root fields this service provides.
    pub producers: Vec<GraphqlOp>,
    /// Top-level fields of executable documents this service sends.
    pub consumers: Vec<GraphqlOp>,
    /// Every `input`, `enum` and `scalar` declaration in the schemas this
    /// service reads, by name, so an argument list declared in one SDL file
    /// can be printed with the input types another file declares. First
    /// declaration wins.
    pub input_declarations: BTreeMap<String, SdlInputDeclaration>,
    /// The field names every type in those schemas declares, and which of
    /// them are root operation types (carrick#1295).
    pub schema_types: SdlTypeFields,
}

impl GraphqlExtraction {
    pub fn is_empty(&self) -> bool {
        self.producers.is_empty() && self.consumers.is_empty()
    }

    fn merge(&mut self, other: GraphqlExtraction) {
        self.producers.extend(other.producers);
        self.consumers.extend(other.consumers);
        for (name, declaration) in other.input_declarations {
            self.input_declarations.entry(name).or_insert(declaration);
        }
        self.schema_types.merge(other.schema_types);
    }
}

/// The field names of every object, interface and input type a service's
/// schemas declare, extensions included and unioned by type name, with the
/// root operation types among them (carrick#1295). It answers one question
/// for the schema-keyed field reader: which single type, if any, holds every
/// key of an object literal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SdlTypeFields {
    /// Type name -> the names of its fields.
    pub fields: BTreeMap<String, BTreeSet<String>>,
    /// Root operation type name -> the operation kind it serves.
    pub roots: BTreeMap<String, GraphqlOperationKind>,
    /// Output types (object, interface, union, enum, scalar) by name, as
    /// declared, from which [`graphql_types`] builds the service's type table
    /// (carrick#4403). A field's named types are classified only there, once
    /// every schema file of the service is merged in.
    pub outputs: BTreeMap<String, SdlOutputType>,
}

/// What an output type declares, before the service's other files are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdlOutputType {
    /// An object or interface: each field's type with its wrappers, every
    /// named type held as [`Leaf::Type`] until [`graphql_types`] classifies it.
    Fields(BTreeMap<String, Leaf>),
    /// A union: its member type names.
    Union(Vec<String>),
    /// An enum.
    Enum,
    /// A custom scalar.
    Scalar,
}

/// One field's type as the SDL declares it (carrick#4403). Wire shape,
/// externally tagged: `{"scalar":"String"}`, `{"enum":"Status"}`,
/// `{"list":<Leaf>}`, `{"non_null":<Leaf>}`, `{"type":"Invoice"}`. The
/// cloud's reader is built against it; changing it is a seam change.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leaf {
    /// A built-in scalar, or a scalar a schema of the service declares.
    Scalar(String),
    /// An enum a schema of the service declares.
    Enum(String),
    /// A list of the inner type.
    List(Box<Leaf>),
    /// The inner type, never null.
    NonNull(Box<Leaf>),
    /// Another type: a key of [`GraphqlTypes`] when a schema of the service
    /// declares it as an object, interface or union. A name no schema of the
    /// service declares stays a `type` with no key, so a reader finds no
    /// fields for it rather than a scalar the schema never stated.
    Type(String),
}

/// One entry of a service's type table (carrick#4403): an object's or an
/// interface's fields, or a union's member types. Wire shape:
/// `{"fields":{"<field>":<Leaf>}}` or `{"members":["<TypeName>"]}`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphqlType {
    Fields(BTreeMap<String, Leaf>),
    Members(Vec<String>),
}

/// A service's GraphQL type table: every object, interface and union its
/// schemas declare, by name. Built once per scan from every schema file of
/// the service; a type reaches another only by [`Leaf::Type`], so a cycle is
/// two references and the table grows with the schema, not with its paths.
pub type GraphqlTypes = BTreeMap<String, GraphqlType>;

/// The root field a GraphQL producer response is read from (carrick#4403):
/// `{"type":"Query","field":"invoice"}`, `type` a key of [`GraphqlTypes`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphqlRoot {
    #[serde(rename = "type")]
    pub type_name: String,
    pub field: String,
}

impl SdlTypeFields {
    fn merge(&mut self, other: SdlTypeFields) {
        for (name, output) in other.outputs {
            self.record_output(name, output);
        }
        for (name, fields) in other.fields {
            self.fields.entry(name).or_default().extend(fields);
        }
        for (name, kind) in other.roots {
            self.roots.entry(name).or_insert(kind);
        }
    }

    /// First declaration wins; an extension (or a second file) adds the
    /// fields or members the first did not declare.
    fn record_output(&mut self, name: String, output: SdlOutputType) {
        match (self.outputs.get_mut(&name), output) {
            (Some(SdlOutputType::Fields(have)), SdlOutputType::Fields(more)) => {
                for (field, leaf) in more {
                    have.entry(field).or_insert(leaf);
                }
            }
            (Some(SdlOutputType::Union(have)), SdlOutputType::Union(more)) => {
                for member in more {
                    if !have.contains(&member) {
                        have.push(member);
                    }
                }
            }
            (Some(_), _) => {}
            (None, output) => {
                self.outputs.insert(name, output);
            }
        }
    }

    fn add(&mut self, type_name: &str, field_names: impl IntoIterator<Item = String>) {
        self.fields
            .entry(type_name.to_string())
            .or_default()
            .extend(field_names);
    }

    /// The root operation kind whose type is the ONLY type declaring every
    /// one of `keys`. `None` when no type does, when two or more do (the keys
    /// are ambiguous between them), or when the one that does is not a root.
    pub fn sole_root_holding<'k>(
        &self,
        keys: impl IntoIterator<Item = &'k str> + Clone,
    ) -> Option<GraphqlOperationKind> {
        let mut holders = self
            .fields
            .iter()
            .filter(|(_, fields)| keys.clone().into_iter().all(|key| fields.contains(key)));
        let (name, _) = holders.next()?;
        if holders.next().is_some() {
            return None;
        }
        self.roots.get(name).copied()
    }

    /// Whether any type declares a field named `key`.
    pub fn declares(&self, key: &str) -> bool {
        self.fields.values().any(|fields| fields.contains(key))
    }

    /// Whether the root type of `kind` declares a field named `key`.
    pub fn root_declares(&self, kind: GraphqlOperationKind, key: &str) -> bool {
        self.roots
            .iter()
            .filter(|(_, root)| **root == kind)
            .any(|(name, _)| self.fields.get(name).is_some_and(|f| f.contains(key)))
    }
}

/// The share of a printed schema's root fields a service's code must define
/// for the service to serve that file (carrick#5307): a print one or two
/// fields behind the code is still the service's, and a vendor copy the code
/// only touches is not.
pub const PRINTED_SCHEMA_SHARE_PERCENT: usize = 90;

/// The fewest root fields a service's code must define for it to serve a
/// printed schema it does not declare (carrick#5307). One or two field names
/// (`health`, `version`) say too little: a vendor copy that small shares
/// them with any server by chance. A smaller schema is served only by
/// declaring it in `graphqlSchemas`.
pub const PRINTED_SCHEMA_MIN_FIELDS: usize = 3;

/// Which service serves a committed printed schema, from how many of its
/// `total` root fields each service's code defines (`placed`, one entry per
/// service) and which services may serve a schema they do not declare
/// (`eligible`, one entry per service: those that declare none). The one
/// eligible service that defines at least [`PRINTED_SCHEMA_SHARE_PERCENT`]
/// of them, and at least [`PRINTED_SCHEMA_MIN_FIELDS`], while no other
/// service, eligible or not, defines any. The one rule for carrick#5307;
/// only the fields that service defines are served.
pub fn printed_schema_server(placed: &[usize], eligible: &[bool], total: usize) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let mut definers = placed.iter().enumerate().filter(|(_, count)| **count > 0);
    let (index, &count) = definers.next()?;
    if definers.next().is_some() || !eligible.get(index).copied().unwrap_or(false) {
        return None;
    }
    (count >= PRINTED_SCHEMA_MIN_FIELDS && count * 100 >= PRINTED_SCHEMA_SHARE_PERCENT * total)
        .then_some(index)
}

/// What one scan read of the committed printed schemas for one service
/// (carrick#5307): `files`, the repository-relative printed schemas it
/// serves; `served`, the canonical operation keys of the root fields its
/// code defines in them, the ones it serves; `asked`, the canonical keys of
/// every root field of every printed schema its code was asked about, less
/// the fields of the schemas it already serves by its own walk or
/// declaration. A stored index whose GraphQL rows among `asked` are not
/// exactly `served` was written under another reading, so it cannot be
/// carried (`change_scope`). `served_elsewhere`, the printed schemas its own
/// walk reads that another service was found to serve (a frontend's codegen
/// copy of its server's schema): it states none of their fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrintedSchemas {
    pub files: Vec<String>,
    pub served_elsewhere: Vec<String>,
    pub served: BTreeSet<String>,
    pub asked: BTreeSet<String>,
}

/// Repo-global GraphQL producer context for the file-analyzer (Stage B2).
///
/// The file-analyzer needs two things to link a resolver function to a schema
/// field and emit a `graphql_operations` entry: (1) the list of SDL producer
/// fields this service exposes (so it knows which functions are resolvers), and
/// (2) the SDL scan roots (so the orchestrator can route an otherwise-skipped,
/// candidate-less resolver file co-located with the schema into analysis). Both
/// are derived deterministically from the SDL — no LLM, no per-file cost.
///
/// `lines` is one formatted string per producer field (`"query order: Order"`),
/// stable across every file in a scan, so it lives in the cacheable front block
/// of the user message. Empty `lines` means the service has no SDL producers and
/// nothing changes.
#[derive(Debug, Clone, Default)]
pub struct GraphqlProducerHints {
    /// One `"{kind} {field}: {sdl_type}"` line per SDL root field.
    pub lines: Vec<String>,
    /// The service's SDL scan roots (its `directory` + `include` roots),
    /// used to gate the don't-skip routing to schema-co-located files.
    pub scan_roots: Vec<PathBuf>,
    /// One line per root field of the schemas the service names in
    /// `graphqlSchemas` that `lines` does not already hold, in the same
    /// format. Given only to the files that build a schema in code
    /// ([`Self::schema_builder_lines`], carrick#1157).
    pub declared_lines: Vec<String>,
}

impl GraphqlProducerHints {
    /// Build the producer hint context for a service: run the (cheap,
    /// deterministic) SDL scan over `scan_roots` + `service_files` and format
    /// each producer field as a hint line. `scan_roots` are retained for the
    /// co-location check in the don't-skip routing. `declared_schemas` are
    /// the files the service's `graphqlSchemas` resolved to.
    pub fn collect(
        walk_roots: &[WalkRoot],
        declared_schemas: &[PathBuf],
        service_files: &[PathBuf],
    ) -> Self {
        let scan_roots: Vec<PathBuf> = walk_roots.iter().map(|root| root.dir.clone()).collect();
        // Declared schemas (`graphqlSchemas`) are deliberately NOT in the hint
        // list: the hints are part of every analysed file's prompt, so adding
        // them would re-ask the model for the whole service the first time the
        // setting appears, and the setting is meant to take effect on a free
        // rescan. Their producer rows come from `scan_repo` in the engine, and
        // their lines reach only the files that build the schema in code.
        let extraction = scan_walk_roots(walk_roots, &[], service_files);
        let lines: Vec<String> = extraction
            .producers
            .iter()
            .filter_map(Self::format_producer)
            .collect();
        let mut seen: HashSet<String> = lines.iter().cloned().collect();
        let declared_lines = scan_repo(&[], declared_schemas, &[])
            .producers
            .iter()
            .filter_map(Self::format_producer)
            .filter(|line| seen.insert(line.clone()))
            .collect();
        Self {
            lines,
            scan_roots,
            declared_lines,
        }
    }

    /// Whether the service has any schema field a resolver could be linked
    /// to, walked or declared.
    pub fn has_schema_fields(&self) -> bool {
        !self.lines.is_empty() || !self.declared_lines.is_empty()
    }

    /// The field list for a file that builds the schema in code: the walked
    /// fields, then the declared ones. A code-first schema's fields are
    /// usually only in a printed schema the service declares.
    pub fn schema_builder_lines(&self) -> Vec<String> {
        self.lines
            .iter()
            .chain(&self.declared_lines)
            .cloned()
            .collect()
    }

    /// Format a single producer op as `"{kind} {field}: {sdl_type}"`
    /// (e.g. `"query order: Order"`). `None` if the op is not a GraphQL
    /// producer key (should never happen for `.producers`) or has no SDL type.
    fn format_producer(op: &GraphqlOp) -> Option<String> {
        let OperationKey::Graphql { kind, field } = &op.key else {
            return None;
        };
        let sdl_type = op.primary_type_symbol.as_deref()?;
        Some(format!("{} {}: {}", kind.as_str(), field, sdl_type))
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Whether `file` lives under one of the SDL scan roots — i.e. it is
    /// co-located with this service's schema. Used to scope the don't-skip
    /// routing tightly: only schema-co-located resolver files are rescued from
    /// the zero-candidate skip, never every exported-function file in the repo.
    pub fn file_within_scan_roots(&self, file: &Path) -> bool {
        self.scan_roots.iter().any(|root| file.starts_with(root))
    }
}

/// Repo-global GraphQL consumer context for the file-analyzer (#268 — the
/// consumer mirror of `GraphqlProducerHints`).
///
/// The deterministic pass (`TaggedTplVisitor::capture_request_call`) anchors a
/// document consumer only when it finds an explicit call-site generic
/// (`client.request<T>(DOC)`). A document consumed with no such generic (e.g. a
/// subscription handed straight to a callback, `graphql-ws`-style) stays
/// unanchored even though its result type is often co-located in the same
/// file. This hint tells the file-analyzer exactly which (kind, field, file)
/// triples are still unanchored, so it only ever tries to locate a type for an
/// operation the deterministic pass genuinely missed.
///
/// `lines` is one formatted string per unanchored consumer op, stable across
/// every file in a scan, so it lives in the cacheable front block of the user
/// message alongside the producer hints. Empty `lines` means every consumer
/// op in this service already has a deterministic anchor (or there are no
/// GraphQL consumers at all) and nothing changes.
#[derive(Debug, Clone, Default)]
pub struct GraphqlConsumerHints {
    /// One `"{kind}|{field} @ {file}"` line per consumer op with no
    /// `payload_type_symbol` anchor.
    pub lines: Vec<String>,
    /// Exact files containing at least one unanchored consumer op, so the
    /// don't-skip routing can rescue a candidate-less file that co-locates
    /// one (#268). Exact path membership only — unlike the producer's
    /// scan-root containment check, a consumer's located type has no fixed
    /// directory to scope to (it can live in any TS/JS file the deterministic
    /// pass already walked).
    pub files: std::collections::HashSet<PathBuf>,
}

impl GraphqlConsumerHints {
    /// Build the consumer hint context for a service: run the same
    /// deterministic scan `GraphqlProducerHints::collect` uses (accepted as a
    /// second walk over the same roots/files — cheap and parse-only, no LLM
    /// cost) and keep every consumer op with no `payload_type_symbol`. An op
    /// the deterministic pass already anchored (`TaggedTplVisitor::capture_request_call`
    /// matched an explicit generic) needs no hint — there is nothing left to
    /// locate.
    pub fn collect(walk_roots: &[WalkRoot], service_files: &[PathBuf], repo_root: &str) -> Self {
        let extraction = scan_walk_roots(walk_roots, &[], service_files);
        let mut lines = Vec::new();
        let mut files = std::collections::HashSet::new();
        for op in &extraction.consumers {
            if op.payload_type_symbol.is_some() {
                continue;
            }
            let Some(line) = Self::format_consumer(op, repo_root) else {
                continue;
            };
            lines.push(line);
            files.insert(op.file_path.clone());
        }
        Self { lines, files }
    }

    /// Format a single unanchored consumer op as `"{kind}|{field} @ {file}"`
    /// (e.g. `"subscription|orderUpdated @ lib/graphql.ts"`). `None` if the op
    /// is not a GraphQL consumer key (should never happen for `.consumers`).
    ///
    /// The file is named repo-relative, as every path that reaches a prompt
    /// is: these lines sit in the repo-global front block of EVERY analysed
    /// file's message, and the cloud hashes those bytes as its analysis-cache
    /// key, so one absolute path here made every entry in the service private
    /// to the checkout that produced it (carrick#1223).
    fn format_consumer(op: &GraphqlOp, repo_root: &str) -> Option<String> {
        let OperationKey::Graphql { kind, field } = &op.key else {
            return None;
        };
        Some(format!(
            "{}|{} @ {}",
            kind.as_str(),
            field,
            crate::utils::repo_relative_source_path(&op.file_path.to_string_lossy(), repo_root)
        ))
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Whether `file` co-locates at least one unanchored consumer op — used to
    /// rescue an otherwise-skipped, candidate-less file into analysis (#268).
    pub fn file_has_hint(&self, file: &Path) -> bool {
        self.files.contains(file)
    }
}

/// Additional directories excluded from GraphQL discovery, alongside the shared
/// dependency and build-artifact exclusions.
const SKIP_DIRS: &[&str] = &[
    ".git",
    "out",
    "coverage",
    "__generated__", // Relay artifacts — out of scope
];

/// Whether `path` names a GraphQL file by its extension.
fn is_graphql_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext == "graphql" || ext == "gql")
}

/// Every `.graphql`/`.gql` file a service's own walk reads under `roots`, in
/// walk order (roots in order, names sorted), skipping dependency, build and
/// generated-artifact folders, the test folders the TypeScript walk does not
/// read either ([`crate::file_finder::is_under_test_dir`], carrick#1626), and
/// the checkouts it does not enter ([`crate::file_finder::git_boundary`],
/// carrick#1902): a schema in a copy of the repository is not one this
/// service serves. A path under two overlapping roots is listed twice;
/// callers dedup.
///
/// [`SchemaCatalogue::build`] reads the repository's other schema files
/// through the same test-folder filter: a schema this walk leaves out must not
/// come back as another API's.
pub(crate) fn graphql_files_under(roots: &[WalkRoot]) -> Vec<PathBuf> {
    graphql_files_under_within(roots, crate::file_finder::untrusted_bound)
}

/// The `.graphql`/`.gql` files a service's own walk reads, for the pass that
/// reads document calls before the extraction runs
/// ([`crate::graphql_document_sites::read_document_sites`]).
pub(crate) fn service_document_files(roots: &[WalkRoot]) -> Vec<PathBuf> {
    graphql_files_under(roots)
}

/// One root of a service's GraphQL walk, with the directories it leaves out.
///
/// A service's own directory leaves out its nested services' directories, as
/// its source walk does (carrick#553): a `.graphql`/`.gql` file there is the
/// nested service's, so the parent neither serves it, votes on it
/// ([`SchemaCatalogue::settle_walked_schemas`]), nor executes it. An
/// `include` root is walked whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WalkRoot {
    /// The directory walked.
    pub dir: PathBuf,
    /// Directories under `dir` the walk does not enter.
    pub left_out: Vec<PathBuf>,
}

impl From<PathBuf> for WalkRoot {
    /// A root walked whole.
    fn from(dir: PathBuf) -> Self {
        Self {
            dir,
            left_out: Vec::new(),
        }
    }
}

/// The directories a service's GraphQL walk reads: its own directory (the
/// repo root for a flat config), leaving out its nested services'
/// directories ([`crate::file_finder::nested_left_out`]), plus its `include`
/// roots, walked whole. The same scoping as the source walk, so a monorepo
/// package's schema is attributed only to the package that holds it (#242).
pub fn service_walk_roots(repo_root: &Path, service: &crate::config::Config) -> Vec<WalkRoot> {
    let own = crate::file_finder::service_root(repo_root, service);
    let left_out = crate::file_finder::nested_left_out(service)
        .into_iter()
        .map(|nested| own.join(nested))
        .collect();
    let mut roots = vec![WalkRoot { dir: own, left_out }];
    roots.extend(
        service
            .include
            .iter()
            .map(|inc| WalkRoot::from(repo_root.join(inc))),
    );
    roots
}

/// [`graphql_files_under`] with `bound_of` naming where a root's walk stops.
/// Untrusted, a schema file linked from outside the checkout is not listed
/// (carrick#2260).
fn graphql_files_under_within(
    roots: &[WalkRoot],
    bound_of: impl Fn(&Path) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for WalkRoot {
        dir: root,
        left_out,
    } in roots
    {
        let bound = bound_of(root);
        for entry in WalkDir::new(root)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| {
                !e.file_name()
                    .to_str()
                    .map(|name| {
                        SKIP_DIRS.contains(&name)
                            || crate::packages::MANIFEST_SKIP_DIRS.contains(&name)
                    })
                    .unwrap_or(false)
                    && crate::file_finder::git_boundary(e).is_none()
                    && !bound
                        .as_deref()
                        .is_some_and(|bound| crate::file_finder::links_outside(e, bound))
                    && !left_out.iter().any(|nested| e.path() == nested)
            })
            .filter_map(Result::ok)
        {
            if is_graphql_file(entry.path())
                && !crate::file_finder::is_under_test_dir(entry.path(), root)
            {
                files.push(entry.path().to_path_buf());
            }
        }
    }
    files
}

/// Extract GraphQL operations for a single service: `.graphql`/`.gql` SDL files
/// under the service's own `scan_roots` plus tagged template literals in the
/// given service files (the same TS/JS set the rest of the pipeline analyzes).
///
/// `scan_roots` are the service's own directories (its `directory` plus any
/// `include` roots), NOT the whole monorepo. Walking the repo root here would
/// attribute a sibling package's schema to every service in the monorepo (#242):
/// `orders-pkg` would be credited with `gateway`'s `query order` producer.
/// Nor does the service's directory root enter a nested service's directory
/// ([`service_walk_roots`], carrick#553).
///
/// `declared_schemas` are the files the service names in `graphqlSchemas`
/// (resolved by [`resolve_declared_schemas`]). They are read wherever they
/// sit, including build folders the walk skips and another service's
/// directory, and only their PRODUCERS are kept: the setting declares what the
/// service serves, so an executable document in one is not a call this service
/// makes. They go first, so a declared file that also sits under a scan root
/// is read once, as a declaration.
///
/// Each of `scan_roots` is walked whole; [`scan_walk_roots`] is the same
/// scan over roots that leave directories out.
pub fn scan_repo(
    scan_roots: &[PathBuf],
    declared_schemas: &[PathBuf],
    service_files: &[PathBuf],
) -> GraphqlExtraction {
    let roots: Vec<WalkRoot> = scan_roots.iter().cloned().map(WalkRoot::from).collect();
    scan_walk_roots(&roots, declared_schemas, service_files)
}

/// A whole `.graphql` file's extraction. Text that is neither a schema nor a
/// document is recorded on the scan's one unread-source list as
/// `does_not_parse`, so the count, the PR delta and MCP name the file
/// (carrick#3758). An empty file is no failure. A tagged template in a source
/// file is a site, not a file, and stays with the unread-sites series (#3688).
fn parse_graphql_file(content: &str, path: &Path) -> Option<GraphqlExtraction> {
    if content.trim().is_empty() {
        return Some(GraphqlExtraction::default());
    }
    let parsed = parse_document_text(content, path, 1, 0);
    if parsed.is_none() {
        crate::scan_health::record_unread_source(
            &path.to_string_lossy(),
            crate::findings::FileNotReadReason::DoesNotParse,
        );
    }
    parsed
}

/// [`scan_repo`] over a service's walk roots ([`service_walk_roots`]).
pub fn scan_walk_roots(
    scan_roots: &[WalkRoot],
    declared_schemas: &[PathBuf],
    service_files: &[PathBuf],
) -> GraphqlExtraction {
    let mut extraction = GraphqlExtraction::default();

    // Overlapping roots (a service `include` that overlaps its `directory`) must
    // not extract the same schema twice, so dedup SDL paths across roots.
    let mut seen_sdl: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for path in declared_schemas {
        if !seen_sdl.insert(path.clone()) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(path) else {
            continue;
        };
        let Some(declared) = parse_graphql_file(&content, path) else {
            continue;
        };
        extraction.producers.extend(declared.producers);
        for (name, declaration) in declared.input_declarations {
            extraction
                .input_declarations
                .entry(name)
                .or_insert(declaration);
        }
        extraction.schema_types.merge(declared.schema_types);
    }
    for path in graphql_files_under(scan_roots) {
        if !seen_sdl.insert(path.clone()) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Some(parsed) = parse_graphql_file(&content, &path) {
            extraction.merge(parsed);
        }
    }

    for file in service_files {
        let is_script = file
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(crate::file_finder::is_source_extension);
        if !is_script {
            continue;
        }
        extraction.merge(extract_from_ts_file(file));
    }

    debug!(
        producers = extraction.producers.len(),
        consumers = extraction.consumers.len(),
        "GraphQL extraction complete"
    );
    extraction
}

/// What a service's `graphqlSchemas` entries resolved to (carrick#1099).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeclaredSchemas {
    /// Every file an entry matched, sorted and deduplicated, joined onto the
    /// repository root.
    pub files: Vec<PathBuf>,
    /// One sentence per entry or file that declares nothing: an entry that is
    /// not a repository path or not a valid glob, an entry that matches no
    /// file, and a matched file that defines no root operation field. The scan
    /// report prints each one, so a declaration that does nothing is never
    /// silent.
    pub problems: Vec<String>,
}

/// Resolve a service's `graphqlSchemas` entries against the repository root.
///
/// Each entry is a path relative to the root (where `carrick.json` sits) or a
/// glob (`apps/api/dist/**/*.graphql`). What an entry names, the part before
/// its first wildcard, is read whole: the setting exists for the printed
/// schema in a build folder or another app's directory, which the service's
/// own SDL walk does not read. Below that part a glob stops where a walk
/// would ([`crate::file_finder::left_out_below`], carrick#1902), so
/// `**/*.graphql` reads no schema in a folder git ignores or in another
/// checkout, and `apps/api/dist/**/*.graphql` still reads an ignored `dist`.
/// A match whose real path is outside the repository, reached through a link,
/// is not read and is reported (carrick#2249). A matched file is parsed here as
/// well, so a file that is not a schema, or defines no Query, Mutation or
/// Subscription field, is reported rather than quietly adding nothing.
pub fn resolve_declared_schemas(repo_root: &Path, patterns: &[String]) -> DeclaredSchemas {
    let mut declared = DeclaredSchemas::default();
    let mut files = std::collections::BTreeSet::new();
    let options = glob::MatchOptions {
        case_sensitive: true,
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    // Canonical, so a link is judged by where it lands and a root reached
    // through a link of its own (a macOS temp dir) still holds itself.
    let canonical_root = repo_root
        .canonicalize()
        .unwrap_or_else(|_| repo_root.to_path_buf());
    for raw in patterns {
        let entry = raw.trim().trim_start_matches("./");
        let relative = Path::new(entry);
        if entry.is_empty()
            || relative.is_absolute()
            || relative
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            declared.problems.push(format!(
                "`graphqlSchemas` entry '{raw}' is not a path inside the repository, so nothing \
                 was read for it"
            ));
            continue;
        }
        // Checked on its own first, so an error position counts from the
        // entry the user wrote rather than from the checkout path.
        if let Err(error) = glob::Pattern::new(entry) {
            declared.problems.push(format!(
                "`graphqlSchemas` entry '{raw}' is not a valid glob ({error}), so nothing was \
                 read for it"
            ));
            continue;
        }
        // The root is escaped so a checkout path containing glob syntax (`[`,
        // `*`) cannot become a pattern that silently matches nothing.
        let pattern = format!(
            "{}/{}",
            glob::Pattern::escape(&repo_root.to_string_lossy()),
            entry
        );
        // What the entry names is the part before its first wildcard, and
        // that is read whole. Below it, the glob reads what a walk of it
        // would (carrick#1902): `**/*.graphql` does not reach into a copy
        // of the repository in an ignored folder or a worktree.
        let named = repo_root.join(
            relative
                .components()
                .take_while(|part| !part.as_os_str().to_string_lossy().contains(['*', '?', '[']))
                .collect::<PathBuf>(),
        );
        // An escaped root joined to an entry that compiled above is a valid
        // pattern, so the error arm cannot be reached.
        let matches: Vec<PathBuf> = glob::glob_with(&pattern, options)
            .map(|paths| {
                paths
                    .filter_map(Result::ok)
                    .filter(|path| {
                        path.is_file() && !crate::file_finder::left_out_below(&named, path)
                    })
                    .collect()
            })
            .unwrap_or_default();
        // A match reached through a link, the file's own or a folder's on
        // the way, is read only where it really sits inside the repository
        // (carrick#2249): the entry's text cannot say where a link lands.
        let (matches, outside): (Vec<PathBuf>, Vec<PathBuf>) = matches
            .into_iter()
            .partition(|path| !crate::file_finder::resolves_outside(&canonical_root, path));
        for path in &outside {
            declared.problems.push(format!(
                "`graphqlSchemas` entry '{raw}' matches '{}', whose real path is outside the \
                 repository, so it was not read",
                path.strip_prefix(repo_root).unwrap_or(path).display()
            ));
        }
        if !outside.is_empty() && matches.is_empty() {
            continue;
        }
        if matches.is_empty() {
            declared.problems.push(format!(
                "`graphqlSchemas` entry '{raw}' matches no file in this repository, so the \
                 operations it declares are not indexed"
            ));
            continue;
        }
        files.extend(matches);
    }
    for file in &files {
        let shown = file.strip_prefix(repo_root).unwrap_or(file).display();
        match std::fs::read_to_string(file) {
            Ok(content) => {
                if extract_from_document_text(&content, file, 1)
                    .producers
                    .is_empty()
                {
                    declared.problems.push(format!(
                        "`graphqlSchemas` file '{shown}' defines no Query, Mutation or \
                         Subscription field, so it adds no operations"
                    ));
                }
            }
            Err(error) => declared.problems.push(format!(
                "`graphqlSchemas` file '{shown}' could not be read ({error}), so it adds no \
                 operations"
            )),
        }
    }
    declared.files = files.into_iter().collect();
    declared
}

/// The schema identity a GraphQL call row is bound to, as the index blob
/// carries it (`calls[].schema_binding`, carrick#1134). Only documents that
/// stay calls have one: an external or unresolved document is not a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchemaBinding {
    /// A schema a service in this repository serves holds the document's
    /// fields. An operation no producer has is a real missing operation.
    Served,
    /// No schema this repository holds has any of the document's fields. Its
    /// server may be a repository the project does not index.
    NoLocalSchema,
}

/// Whether a schema file is one a service in this scan serves (carrick#1134).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaOrigin {
    /// A service names the file in `graphqlSchemas`, or its own SDL walk reads
    /// the file and the service shows it serves a schema
    /// ([`SchemaCatalogue::settle_walked_schemas`], carrick#1189).
    Served,
    /// The repository tracks the file but no service serves it: a copy of a
    /// schema someone else serves, kept so documents can be checked against
    /// it.
    External,
}

/// One schema file the repository holds, reduced to what attribution reads.
#[derive(Debug, Clone)]
pub struct KnownSchema {
    /// Repository-relative path.
    pub file: PathBuf,
    pub origin: SchemaOrigin,
    /// Canonical keys (`graphql|query|order`) of its root operation fields.
    root_keys: HashSet<String>,
}

/// Where one service reads schemas from, for [`SchemaCatalogue::build`].
#[derive(Debug, Clone, Default)]
pub struct ServedSchemaSources {
    /// The service's SDL walk roots (its `directory` and `include` roots),
    /// with what each leaves out: the same roots its extraction walks
    /// ([`service_walk_roots`]), so the catalogue's walked set agrees with it.
    pub roots: Vec<WalkRoot>,
    /// The files its `graphqlSchemas` entries resolved to.
    pub declared: Vec<PathBuf>,
}

/// Every schema file in the repository, each marked served or external: the
/// identities a GraphQL document is attributed to (carrick#1134).
///
/// A document's operations are keyed by field name alone, so a client that
/// talks to someone else's GraphQL API and a client of the project's own
/// server produce the same kind of row, and the only thing that tells them
/// apart without reading a codegen config is the schema the document is
/// written against. SDL is the contract stated outright, so the check is set
/// membership on parsed root fields: no library, file-name or URL convention.
///
/// "Tracked" is git's index, so a printed schema a developer generated locally
/// and never committed is not an identity. When git cannot answer (the tree is
/// not a repository), every schema file on disk outside dependency folders
/// counts instead.
///
/// User-facing description: README, "GraphQL documents for another team's
/// API".
///
/// Built once per scan. The tally records what each service's attribution
/// removed, for the report.
///
/// A file a service's SDL walk finds, and no service declares, is served only
/// when that service shows it serves a schema (carrick#1189). A client app
/// often commits a copy of a third-party API's schema in its own tree for
/// codegen, and location alone would make it that API's server. The evidence
/// is known only once the service's rows are built, and a file is served when
/// ANY service that walks it shows the evidence. So a document is decided
/// against a walked file only once every service that walks it has been heard
/// ([`Self::settle_walked_schemas`]); until then its rows are kept, bound
/// `Served` provisionally, and decided with every service settled
/// ([`Self::settle_held`]). The order the services are scanned in does not
/// change a verdict (carrick#3663).
#[derive(Debug, Default)]
pub struct SchemaCatalogue {
    schemas: Vec<KnownSchema>,
    repo_root: PathBuf,
    /// `repo_root` canonicalized: each service is scanned under this form, so
    /// its rows' paths start with it when the given root is relative or runs
    /// through a symlink.
    canonical_root: PathBuf,
    /// Repository-relative files some service names in `graphqlSchemas`.
    declared: BTreeSet<PathBuf>,
    /// Walked file -> how many services' walks read it, from their walk roots
    /// at build.
    walkers: BTreeMap<PathBuf, usize>,
    /// Walked, undeclared file -> the votes of the services that walk it and
    /// have been settled. Absent until such a service is settled.
    walked_verdicts: std::sync::Mutex<BTreeMap<PathBuf, WalkedVotes>>,
    /// Service -> the consumer rows whose document waits on a walked file's
    /// vote, decided by [`Self::settle_held`].
    held: std::sync::Mutex<BTreeMap<String, Vec<HeldRow>>>,
    /// Service -> what its walk read that it does not serve, for the report.
    unserved: std::sync::Mutex<BTreeMap<String, BTreeMap<PathBuf, usize>>>,
    tally: std::sync::Mutex<BTreeMap<String, AttributionSummary>>,
    /// Every served file that states a schema (repository-relative), with
    /// its types, for reading what a document selects against it
    /// ([`Self::read_undeclared_selections`]). Walked files count as served
    /// here even when a service later shows it does not serve them: more
    /// schemas only make a reading a doubt, never a break.
    served_schemas: Vec<(PathBuf, crate::graphql_selection::SchemaFile)>,
    /// Repository-relative walk roots of every service that builds its
    /// schema in code ([`Self::record_builds_schema_in_code`]).
    code_first_roots: std::sync::Mutex<Vec<PathBuf>>,
    /// Type name -> whether a tracked source file of the repository states
    /// schema text that defines or extends it. Read on demand, only for the
    /// types a document selects an undeclared field on.
    source_schema_types: std::sync::Mutex<HashMap<String, bool>>,
    /// The repository's tracked source files, listed on first demand. `None`
    /// when they could not be listed.
    source_files: std::sync::OnceLock<Option<Vec<PathBuf>>>,
}

/// What a document's file says about where it is sent: its environment reads
/// ([`file_env_reads`]) classified by `internalEnvVars` / `externalEnvVars`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportOrigin {
    Internal,
    External,
    /// No classified read, or reads that disagree.
    Unknown,
}

/// Every environment variable `file_path` reads, in any spelling
/// [`crate::env_alias::env_read_name`] recognizes (`process.env.NAME`,
/// `import.meta.env.NAME`, `Deno.env.get("NAME")`). Empty for a file that does
/// not parse or is not a script, such as a `.graphql` file.
///
/// Used only as the transport tie-break of [`SchemaCatalogue::attribute`], so
/// the file is parsed on demand rather than on every scan of it.
pub fn file_env_reads(file_path: &Path) -> BTreeSet<String> {
    let is_script = file_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(crate::file_finder::is_source_extension);
    if !is_script {
        return BTreeSet::new();
    }
    let cm: Lrc<SourceMap> = Default::default();
    let handler = Handler::with_tty_emitter(ColorConfig::Never, false, false, Some(cm.clone()));
    let globals = Globals::new();
    GLOBALS.set(&globals, || {
        let Some(module) = parse_file(file_path, &cm, &handler) else {
            return BTreeSet::new();
        };
        let mut reads = EnvReads::default();
        module.visit_with(&mut reads);
        reads.names
    })
}

/// Collects the names [`file_env_reads`] returns.
#[derive(Default)]
struct EnvReads {
    names: BTreeSet<String>,
}

impl Visit for EnvReads {
    fn visit_expr(&mut self, node: &Expr) {
        if let Some(name) = crate::env_alias::env_read_name(node) {
            self.names.insert(name);
        }
        node.visit_children_with(self);
    }
}

/// The object and interface type names that schema text written in
/// `file_path`'s source defines or extends: every template literal, tagged or
/// not, and every string literal whose text parses as a schema (the parse
/// decides, not a tag or a function name). Empty for a file that does not
/// parse or is not a script.
///
/// Read only by [`SchemaCatalogue::read_undeclared_selections`], for the few
/// files whose text names a type a document selects an undeclared field on.
pub fn file_schema_text_types(file_path: &Path) -> BTreeSet<String> {
    let is_script = file_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(crate::file_finder::is_source_extension);
    if !is_script {
        return BTreeSet::new();
    }
    let cm: Lrc<SourceMap> = Default::default();
    let handler = Handler::with_tty_emitter(ColorConfig::Never, false, false, Some(cm.clone()));
    let globals = Globals::new();
    GLOBALS.set(&globals, || {
        let Some(module) = parse_file(file_path, &cm, &handler) else {
            return BTreeSet::new();
        };
        let mut texts = SchemaTexts::default();
        module.visit_with(&mut texts);
        texts.names
    })
}

/// Collects the names [`file_schema_text_types`] returns.
#[derive(Default)]
struct SchemaTexts {
    names: BTreeSet<String>,
}

impl Visit for SchemaTexts {
    fn visit_tpl(&mut self, node: &swc_ecma_ast::Tpl) {
        // Interpolations are dropped: an interpolated fragment of schema text
        // leaves the rest parseable.
        let text = node
            .quasis
            .iter()
            .map(|quasi| {
                quasi
                    .cooked
                    .as_ref()
                    .map(|c| c.to_string_lossy().into_owned())
                    .unwrap_or_else(|| quasi.raw.to_string())
            })
            .collect::<Vec<_>>()
            .join("\n");
        self.names
            .extend(crate::graphql_selection::schema_text_types(&text));
        node.visit_children_with(self);
    }

    fn visit_str(&mut self, node: &swc_ecma_ast::Str) {
        self.names
            .extend(crate::graphql_selection::schema_text_types(
                &node.value.to_string_lossy(),
            ));
    }
}

/// The repository's tracked script sources outside dependency and test
/// folders, repository-relative, for [`SchemaCatalogue::read_undeclared_selections`].
/// When git cannot answer (the tree is not a repository) every such file on
/// disk counts instead; `None` when neither can be listed.
fn tracked_source_files(repo_root: &Path) -> Option<Vec<PathBuf>> {
    let patterns: Vec<String> = crate::file_finder::SOURCE_EXTENSIONS
        .iter()
        .map(|extension| format!("*.{extension}"))
        .collect();
    let patterns: Vec<&str> = patterns.iter().map(String::as_str).collect();
    let listed: Vec<PathBuf> = match crate::git_state::tracked_paths(repo_root, &patterns) {
        Ok(paths) => paths.into_iter().map(PathBuf::from).collect(),
        Err(_) => {
            if !repo_root.is_dir() {
                return None;
            }
            files_on_disk(repo_root, crate::file_finder::has_source_extension)
                .iter()
                .map(|path| repo_relative(repo_root, path))
                .collect()
        }
    };
    Some(
        listed
            .into_iter()
            .filter(|file| {
                !file.components().any(|c| c.as_os_str() == "node_modules")
                    && !file.to_string_lossy().ends_with(".d.ts")
                    && crate::file_finder::is_scanned_source(file, Path::new(""))
            })
            .collect(),
    )
}

/// The schema identity one document was attributed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentIdentity {
    /// A served schema covers it: its operations are calls to this project.
    Served,
    /// None of its fields is a root field of any schema this repository
    /// holds. The server may be another repository in the project, so its
    /// operations stay calls and matching decides.
    NoLocalSchema,
    /// Only schemas no service serves cover it (the files, sorted).
    External(Vec<PathBuf>),
    /// No single schema covers the fields it shares with known schemas, or
    /// both a served and an external schema cover them and the transport does
    /// not settle which.
    Unresolved,
}

/// Per-document attribution for one service's consumers, from
/// [`SchemaCatalogue::attribute`].
#[derive(Debug, Clone, Default)]
pub struct ConsumerAttribution {
    documents: HashMap<(PathBuf, u32), DocumentIdentity>,
    /// Documents whose identity waits on a walked file's vote: held `Served`
    /// in `documents` and decided by [`SchemaCatalogue::settle_held`].
    held: HashMap<(PathBuf, u32), HeldDocument>,
}

/// The settled services' votes on one walked file.
#[derive(Debug, Clone, Default)]
struct WalkedVotes {
    /// Whether any of them serves a schema.
    serves: bool,
    /// The services heard.
    heard: BTreeSet<String>,
}

/// What a held document's identity is decided from once every service is
/// settled: the same inputs [`SchemaCatalogue::attribute`] decides from.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HeldDocument {
    /// Whether the service's own producers hold the document's basis.
    own_covers: bool,
    /// The schema files that hold the whole basis.
    covering: Vec<PathBuf>,
    /// The document file's transport, read when the document was attributed.
    transport: TransportOrigin,
}

/// One consumer row of a held document, as the scan's call rows locate it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HeldRow {
    document: HeldDocument,
    key: OperationKey,
    /// The row's file, as the service's scan named it.
    file: PathBuf,
    line: u32,
}

/// What [`ConsumerAttribution::apply`] removed from a service's consumers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttributionSummary {
    /// Operations attributed to external schemas, per sorted schema file set.
    pub external: BTreeMap<Vec<PathBuf>, usize>,
    /// Operations whose document is [`DocumentIdentity::Unresolved`].
    pub unresolved: usize,
}

impl AttributionSummary {
    pub fn is_empty(&self) -> bool {
        self.external.is_empty() && self.unresolved == 0
    }
}

/// Repository-relative form of `path`, with any leading `./` dropped.
fn repo_relative(repo_root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(repo_root)
        .unwrap_or(path)
        .components()
        .skip_while(|c| matches!(c, std::path::Component::CurDir))
        .collect()
}

/// Every GraphQL file on disk under `repo_root` ([`files_on_disk`]).
fn graphql_files_on_disk(repo_root: &Path) -> Vec<PathBuf> {
    files_on_disk(repo_root, is_graphql_file)
}

/// Every file on disk under `repo_root` that `keep` accepts, skipping `.git`,
/// dependency folders and checkouts of their own
/// ([`crate::file_finder::git_boundary`]): the fallback when git cannot say
/// what is tracked. Build folders are walked, because a committed printed
/// schema usually sits in one.
fn files_on_disk(repo_root: &Path, keep: fn(&Path) -> bool) -> Vec<PathBuf> {
    WalkDir::new(repo_root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !e
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name == ".git" || name == "node_modules")
                    && crate::file_finder::git_boundary(e).is_none()
        })
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && keep(entry.path()))
        .map(|entry| entry.path().to_path_buf())
        .collect()
}

/// Every schema file the repository holds, repository-relative: the files
/// git tracks, or every schema file on disk when git cannot answer.
///
/// A schema under a test folder is no schema at all, as it is to every
/// service's own walk (carrick#1626): a fixture copy of a served schema read
/// as another API's would make every document against it unresolved.
pub fn tracked_schema_files(repo_root: &Path) -> BTreeSet<PathBuf> {
    let tracked: BTreeSet<PathBuf> = match crate::git_state::tracked_paths(
        repo_root,
        &["*.graphql", "*.gql"],
    ) {
        Ok(paths) => paths
            .iter()
            .map(|path| repo_relative(repo_root, Path::new(path)))
            .collect(),
        Err(reason) => {
            debug!(
                "GraphQL schema catalogue: git cannot list tracked files ({reason}); reading every schema file on disk"
            );
            graphql_files_on_disk(repo_root)
                .iter()
                .map(|path| repo_relative(repo_root, path))
                .collect()
        }
    };
    tracked
        .into_iter()
        .filter(|file| !crate::file_finder::is_under_test_dir(file, Path::new("")))
        .collect()
}

/// What the schema catalogue ([`SchemaCatalogue::build`]) reads from one
/// schema file's text, and all it reads: its root operation fields, the
/// identities a document in any service is attributed against, and the
/// types it states, which a consumer's selection is read against when the
/// file is served. The change scope reads a changed schema file through it
/// (`change_scope::catalogue_gives`), so both answer "what does a schema file
/// give every service" with one reader.
pub struct CatalogueReading {
    /// Canonical keys (`graphql|query|order`) of its root operation fields.
    pub root_keys: BTreeSet<String>,
    /// The types it states; `None` when it states no type system definition
    /// (an executable document, an empty file, text that is not GraphQL).
    pub types: Option<crate::graphql_selection::SchemaFile>,
}

impl CatalogueReading {
    pub fn of(content: &str, file: &Path) -> Self {
        Self {
            root_keys: extract_from_document_text(content, file, 1)
                .producers
                .iter()
                .map(|op| op.key.canonical())
                .collect(),
            types: crate::graphql_selection::SchemaFile::parse(content),
        }
    }

    /// Whether the catalogue reads nothing from it: the file gives no
    /// service's documents or selections anything.
    pub fn gives_nothing(&self) -> bool {
        self.root_keys.is_empty() && self.types.is_none()
    }
}

impl SchemaCatalogue {
    /// Read every schema file the repository holds and mark each one served
    /// or external. `services` are this scan's services. One the repo
    /// declares is served whatever folder it is in.
    pub fn build(repo_root: &Path, services: &[ServedSchemaSources]) -> Self {
        let mut served: BTreeSet<PathBuf> = BTreeSet::new();
        let mut declared: BTreeSet<PathBuf> = BTreeSet::new();
        let mut walkers: BTreeMap<PathBuf, usize> = BTreeMap::new();
        for service in services {
            let walked: BTreeSet<PathBuf> = graphql_files_under(&service.roots)
                .iter()
                .map(|path| repo_relative(repo_root, path))
                .collect();
            for file in walked {
                *walkers.entry(file.clone()).or_default() += 1;
                served.insert(file);
            }
            for path in &service.declared {
                declared.insert(repo_relative(repo_root, path));
            }
        }
        served.extend(declared.iter().cloned());
        let tracked = tracked_schema_files(repo_root);
        let mut served_schemas = Vec::new();
        let schemas: Vec<KnownSchema> = served
            .iter()
            .chain(tracked.difference(&served))
            .filter_map(|file| {
                let content = std::fs::read_to_string(repo_root.join(file)).ok()?;
                let CatalogueReading {
                    root_keys,
                    types: schema,
                } = CatalogueReading::of(&content, file);
                if served.contains(file)
                    && let Some(schema) = schema
                {
                    served_schemas.push((file.clone(), schema));
                }
                let root_keys: HashSet<String> = root_keys.into_iter().collect();
                if root_keys.is_empty() {
                    return None;
                }
                let origin = if served.contains(file) {
                    SchemaOrigin::Served
                } else {
                    SchemaOrigin::External
                };
                Some(KnownSchema {
                    file: file.clone(),
                    origin,
                    root_keys,
                })
            })
            .collect();
        debug!(
            served = schemas
                .iter()
                .filter(|s| s.origin == SchemaOrigin::Served)
                .count(),
            external = schemas
                .iter()
                .filter(|s| s.origin == SchemaOrigin::External)
                .count(),
            "GraphQL schema catalogue built"
        );
        Self {
            schemas,
            repo_root: repo_root.to_path_buf(),
            canonical_root: repo_root
                .canonicalize()
                .unwrap_or_else(|_| repo_root.to_path_buf()),
            declared,
            walkers,
            walked_verdicts: Default::default(),
            held: Default::default(),
            unserved: Default::default(),
            tally: Default::default(),
            served_schemas,
            code_first_roots: Default::default(),
            source_schema_types: Default::default(),
            source_files: Default::default(),
        }
    }

    /// For each consumer row bound to a served schema, read the fields its
    /// operation selects under its field that the schema does not declare,
    /// and why that schema may not be the whole one served
    /// ([`crate::graphql_selection`]). Returns how many rows it marked.
    ///
    /// The reading is a break only when the scan holds the whole schema the
    /// operation is sent to: the repository serves exactly one schema file,
    /// no service names it in `graphqlSchemas` (the setting for a schema
    /// printed from a code-first server, which can be stale against the code
    /// that builds it), the file defines every type it names or extends and every directive it
    /// applies, the reading service states no schema of its own elsewhere, and
    /// no tracked source file states schema text for a type the reading
    /// involves, as a server that adds to the file when it builds its schema
    /// at runtime does. Anything else is a doubt carried beside the fields.
    pub fn read_undeclared_selections(&self, extraction: &mut GraphqlExtraction) -> usize {
        use crate::graphql_selection::{PartialSchema, UndeclaredSelection};
        if self.served_schemas.is_empty() {
            return 0;
        }
        let relative = |path: &Path| {
            let stripped = path
                .strip_prefix(&self.canonical_root)
                .unwrap_or(path)
                .to_path_buf();
            repo_relative(&self.repo_root, &stripped)
        };
        let own_sources: BTreeSet<PathBuf> = extraction
            .producers
            .iter()
            .map(|op| relative(&op.file_path))
            .collect();
        let mut marked = 0;
        for op in &mut extraction.consumers {
            op.undeclared_selection = None;
            if op.schema_binding != Some(SchemaBinding::Served) {
                continue;
            }
            let (OperationKey::Graphql { kind, field }, Some(operation)) =
                (&op.key, op.operation.as_ref())
            else {
                continue;
            };
            let serving: Vec<&(PathBuf, crate::graphql_selection::SchemaFile)> = self
                .served_schemas
                .iter()
                .filter(|(_, schema)| schema.root_field_type(*kind, field).is_some())
                .collect();
            // A field undeclared in one serving schema and declared in another
            // is not read as undeclared.
            let mut undeclared: Option<BTreeSet<crate::graphql_selection::UndeclaredField>> = None;
            for (_, schema) in &serving {
                let mut fields = BTreeSet::new();
                for selection in operation.selections_of(field) {
                    fields.extend(schema.undeclared(*kind, field, selection));
                }
                undeclared = Some(match undeclared {
                    None => fields,
                    Some(previous) => previous.intersection(&fields).cloned().collect(),
                });
            }
            let Some(fields) = undeclared.filter(|fields| !fields.is_empty()) else {
                continue;
            };
            let (schema_file, schema) = serving[0];
            let partial = if self.served_schemas.len() > 1
                || own_sources.iter().any(|source| source != schema_file)
            {
                Some(PartialSchema::SeveralSchemas)
            } else if self.declared.contains(schema_file) {
                Some(PartialSchema::PrintedFromCode)
            } else if let Some(doubt) = schema.own_doubt() {
                Some(doubt)
            } else {
                let mut names: BTreeSet<String> =
                    fields.iter().map(|f| f.on_type.clone()).collect();
                names.extend(schema.root_type(*kind).map(str::to_string));
                self.source_schema_text_for(&names)
            };
            op.undeclared_selection = Some(UndeclaredSelection {
                fields: fields.into_iter().collect(),
                schema: schema_file.to_string_lossy().into_owned(),
                partial,
                types: Default::default(),
                base_declared: false,
            });
            marked += 1;
        }
        marked
    }

    /// For each consumer row bound to a served schema, the leaf fields its
    /// operation selects and the named type the served schema declares for
    /// each, kept on the row's selection for
    /// [`Self::lift_changes_made_by_pr`]. Read on a PR run only; nothing
    /// here reaches the index. Returns how many rows it read.
    pub fn read_selected_types(&self, extraction: &mut GraphqlExtraction) -> usize {
        use crate::graphql_selection::UndeclaredSelection;
        let relative = |path: &Path| {
            let stripped = path
                .strip_prefix(&self.canonical_root)
                .unwrap_or(path)
                .to_path_buf();
            repo_relative(&self.repo_root, &stripped)
        };
        let own_sources: BTreeSet<PathBuf> = extraction
            .producers
            .iter()
            .map(|op| relative(&op.file_path))
            .collect();
        let mut read = 0;
        for op in &mut extraction.consumers {
            if op.schema_binding != Some(SchemaBinding::Served) {
                continue;
            }
            let (OperationKey::Graphql { kind, field }, Some(operation)) =
                (&op.key, op.operation.as_ref())
            else {
                continue;
            };
            let Some((schema_file, schema)) = self
                .served_schemas
                .iter()
                .find(|(_, schema)| schema.root_field_type(*kind, field).is_some())
            else {
                continue;
            };
            let leaves: BTreeSet<_> = operation
                .selections_of(field)
                .flat_map(|selection| schema.selected_leaves(*kind, field, selection))
                .collect();
            if leaves.is_empty() {
                continue;
            }
            let types = crate::graphql_selection::SelectedTypes {
                leaves: leaves.into_iter().collect(),
                several_schemas: self.served_schemas.len() > 1
                    || own_sources.iter().any(|source| source != schema_file),
                retyped: Vec::new(),
            };
            match op.undeclared_selection.as_mut() {
                Some(selection) => selection.types = types,
                None => {
                    op.undeclared_selection = Some(UndeclaredSelection {
                        fields: Vec::new(),
                        schema: schema_file.to_string_lossy().into_owned(),
                        partial: None,
                        types,
                        base_declared: false,
                    })
                }
            }
            read += 1;
        }
        read
    }

    /// For each consumer row at a call whose generated document module is not
    /// on the tree and whose document is bound to a served schema, the result
    /// type of its root field printed from every served schema file that
    /// declares the field and the row's selection (carrick#5500,
    /// [`crate::graphql_selection::SchemaFile::print_result_type`]). Returns
    /// how many rows it stated a type for.
    ///
    /// Fail closed: a row keeps no text when a serving file abstains, when the
    /// serving files print different texts, or when the operation selects the
    /// root field more than once with different selections. A doubt about
    /// the schema itself does not block: the client's own code generation
    /// reads the same committed file, so a stale copy is stale for a tree
    /// that has the module too.
    pub fn read_schema_result_types(&self, extraction: &mut GraphqlExtraction) -> usize {
        let mut read = 0;
        for op in &mut extraction.consumers {
            op.schema_result_type = None;
            if op.absent_module_document.is_none()
                || op.schema_binding != Some(SchemaBinding::Served)
            {
                continue;
            }
            let (OperationKey::Graphql { kind, field }, Some(operation)) =
                (&op.key, op.operation.as_ref())
            else {
                continue;
            };
            let mut selections = operation.selections_of(field);
            let Some(selection) = selections.next() else {
                continue;
            };
            if selections.any(|other| other != selection) {
                debug!("GraphQL {field}: selected twice with different selections; no type read");
                continue;
            }
            let serving: Vec<&(PathBuf, crate::graphql_selection::SchemaFile)> = self
                .served_schemas
                .iter()
                .filter(|(_, schema)| schema.root_field_type(*kind, field).is_some())
                .collect();
            let mut text: Option<String> = None;
            let mut agreed = !serving.is_empty();
            for (file, schema) in &serving {
                match schema.print_result_type(*kind, field, selection) {
                    Ok(printed) if text.as_ref().is_none_or(|previous| *previous == printed) => {
                        text = Some(printed)
                    }
                    Ok(_) => {
                        debug!(
                            "GraphQL {field}: the served schemas print different types; none read"
                        );
                        agreed = false;
                        break;
                    }
                    Err(abstain) => {
                        debug!(
                            "GraphQL {field}: no type read from {}: {abstain:?}",
                            file.display()
                        );
                        agreed = false;
                        break;
                    }
                }
            }
            let Some(text) = text.filter(|_| agreed) else {
                continue;
            };
            let mut schemas: Vec<PathBuf> = serving.iter().map(|(file, _)| file.clone()).collect();
            schemas.sort();
            op.schema_result_type = Some(SchemaReadType { text, schemas });
            read += 1;
        }
        read
    }

    /// Whether `schema` is a copy printed from a code-first server's schema:
    /// a service names it in `graphqlSchemas`, or it sits under the walk of a
    /// service that builds its schema in code.
    fn is_printed_copy(&self, schema: &str) -> bool {
        let schema = Path::new(schema);
        self.declared.contains(schema)
            || self
                .code_first_roots
                .lock()
                .unwrap()
                .iter()
                .any(|root| schema.starts_with(root))
    }

    /// What a PR's own diff of a printed schema file settles, which the
    /// file alone cannot (it may be stale against the code that prints it).
    /// `base_copy` gives the file as the PR's fork point held it (`None` off a
    /// PR run, or where git cannot read it). One read of that copy serves
    /// both:
    ///
    /// - A reading whose doubt is the printed-copy one, and whose every
    ///   undeclared field the base copy declared, loses its doubt and is a
    ///   break. A printed file the PR leaves alone, and a field the base copy
    ///   also lacked, keep their doubt (carrick#3201). A several-schemas
    ///   doubt stays: another schema may still serve the field.
    /// - A leaf field the operation selects whose named type the base copy
    ///   declared differently is retyped by the PR, and a break. Only a
    ///   named type that differs between two leaf types counts: adding or
    ///   removing `!` or a list is left alone, since whether the client's
    ///   type needs it is not read here. Only a printed copy read as the one
    ///   schema serving the operation counts, as for removals.
    ///
    /// Every reading whose base copy is read records whether that copy
    /// declared each undeclared field (`base_declared`), a hand-written
    /// schema's reading with no doubt included: a break the base copy did not
    /// have is one the PR introduced, which main's side then needs no type
    /// judgement for (carrick#4670, `UndeclaredSelection::decided_by_pr_diff`).
    ///
    /// Returns how many readings it lifted and how many it found retyped.
    pub fn lift_changes_made_by_pr(
        &self,
        calls: &mut [crate::analyzer::ApiEndpointDetails],
        base_copy: impl Fn(&str) -> Option<String>,
    ) -> (usize, usize) {
        use crate::graphql_selection::{PartialSchema, RetypedField, SchemaFile};
        let mut bases: HashMap<String, Option<SchemaFile>> = HashMap::new();
        let (mut lifted, mut retyped) = (0, 0);
        for call in calls {
            let Some(selection) = call.undeclared_selection.as_mut() else {
                continue;
            };
            let removal = matches!(
                selection.partial,
                None | Some(PartialSchema::PrintedFromCode)
            ) && !selection.fields.is_empty();
            let retype = !selection.types.leaves.is_empty()
                && !selection.types.several_schemas
                && self.is_printed_copy(&selection.schema);
            if !removal && !retype {
                continue;
            }
            let base = bases
                .entry(selection.schema.clone())
                .or_insert_with(|| SchemaFile::parse(&base_copy(&selection.schema)?));
            let Some(base) = base.as_ref() else {
                continue;
            };
            selection.base_declared = selection
                .fields
                .iter()
                .all(|f| base.declares(&f.on_type, &f.field));
            if removal
                && selection.partial == Some(PartialSchema::PrintedFromCode)
                && selection.base_declared
            {
                selection.partial = None;
                lifted += 1;
            }
            if retype && base.own_doubt().is_none() {
                selection.types.retyped = selection
                    .types
                    .leaves
                    .iter()
                    .filter_map(|leaf| {
                        let was = base.field_type(&leaf.on_type, &leaf.field)?;
                        (was != leaf.named && base.is_leaf_type(was)).then(|| RetypedField {
                            on_type: leaf.on_type.clone(),
                            field: leaf.field.clone(),
                            was: was.to_string(),
                            now: leaf.named.clone(),
                        })
                    })
                    .collect();
                if !selection.types.retyped.is_empty() {
                    retyped += 1;
                }
            }
        }
        (lifted, retyped)
    }

    /// A service builds its GraphQL schema in code: every schema file under
    /// its walk `roots` may be a copy printed from that code, named in
    /// `graphqlSchemas` or not (carrick#3200).
    pub fn record_builds_schema_in_code(&self, roots: &[PathBuf]) {
        let mut recorded = self.code_first_roots.lock().unwrap();
        for root in roots {
            let root = repo_relative(&self.repo_root, root);
            if !recorded.contains(&root) {
                recorded.push(root);
            }
        }
    }

    /// Once every service is settled, so the order they were scanned in does
    /// not matter: a reading of a schema file under the walk of a service that
    /// builds its schema in code, with no doubt yet, gets
    /// `PartialSchema::PrintedFromCode`. Returns how many rows it marked.
    pub fn mark_printed_from_code(
        &self,
        calls: &mut [crate::analyzer::ApiEndpointDetails],
    ) -> usize {
        use crate::graphql_selection::PartialSchema;
        let roots = self.code_first_roots.lock().unwrap();
        if roots.is_empty() {
            return 0;
        }
        let mut marked = 0;
        for call in calls {
            let Some(selection) = call.undeclared_selection.as_mut() else {
                continue;
            };
            if selection.partial.is_none()
                && !selection.fields.is_empty()
                && roots
                    .iter()
                    .any(|root| Path::new(&selection.schema).starts_with(root))
            {
                selection.partial = Some(PartialSchema::PrintedFromCode);
                marked += 1;
            }
        }
        marked
    }

    /// Whether a tracked source file of the repository states schema text
    /// that defines or extends any of `names`: `SchemaTextInSource` when one
    /// does, `SourcesUnread` when the sources could not be listed, `None`
    /// otherwise. Each file is read only if its text names one of the types
    /// not read before, and the answer is kept per type.
    fn source_schema_text_for(
        &self,
        names: &BTreeSet<String>,
    ) -> Option<crate::graphql_selection::PartialSchema> {
        use crate::graphql_selection::PartialSchema;
        let Some(files) = self
            .source_files
            .get_or_init(|| tracked_source_files(&self.repo_root))
        else {
            return Some(PartialSchema::SourcesUnread);
        };
        let mut known = self
            .source_schema_types
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let unread: Vec<&String> = names.iter().filter(|n| !known.contains_key(*n)).collect();
        if !unread.is_empty() {
            let mut found: HashSet<&String> = HashSet::new();
            for file in files {
                let path = self.repo_root.join(file);
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                if !unread.iter().any(|name| text.contains(name.as_str())) {
                    continue;
                }
                let stated = file_schema_text_types(&path);
                found.extend(unread.iter().filter(|name| stated.contains(name.as_str())));
            }
            for name in unread {
                known.insert(name.clone(), found.contains(name));
            }
        }
        names
            .iter()
            .any(|name| known.get(name).copied().unwrap_or(false))
            .then_some(PartialSchema::SchemaTextInSource)
    }

    /// Decide whether the schema files `service`'s own walk read are schemas it
    /// serves, and drop its producers from the ones it does not (carrick#1189).
    ///
    /// `serves_schema` is the service's evidence: it names a schema in
    /// `graphqlSchemas`, serves HTTP routes, or has a resolver or backing type
    /// joined to one of its fields. Without it, every producer the walk read is
    /// removed. Each file the walk read records the service's vote: the file
    /// is external once every service that walks it has voted and none serves
    /// a schema ([`Self::attribute`] holds a document against it until then).
    /// A file some service declares keeps its origin. Returns how many
    /// producers were removed.
    pub fn settle_walked_schemas(
        &self,
        service: &str,
        extraction: &mut GraphqlExtraction,
        serves_schema: bool,
    ) -> usize {
        let files: BTreeSet<PathBuf> = extraction
            .producers
            .iter()
            .map(|op| self.scanned_relative(&op.file_path))
            .filter(|file| !self.declared.contains(file))
            .collect();
        {
            let mut verdicts = self
                .walked_verdicts
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for file in &files {
                let votes = verdicts.entry(file.clone()).or_default();
                votes.serves |= serves_schema;
                votes.heard.insert(service.to_string());
            }
        }
        let mut removed: BTreeMap<PathBuf, usize> = BTreeMap::new();
        if !serves_schema {
            extraction.producers.retain(|op| {
                let file = self.scanned_relative(&op.file_path);
                if self.declared.contains(&file) {
                    return true;
                }
                *removed.entry(file).or_default() += 1;
                false
            });
        }
        let count = removed.values().sum();
        let mut unserved = self.unserved.lock().unwrap_or_else(|e| e.into_inner());
        if removed.is_empty() {
            unserved.remove(service);
        } else {
            unserved.insert(service.to_string(), removed);
        }
        count
    }

    /// Record the vote of a service `--changed-only` carries, which is never
    /// settled by [`Self::settle_walked_schemas`]: it serves every undeclared
    /// file its walk (`roots`, as the catalogue was built from) reads and it
    /// does not exclude (`excluded`), as a live service votes only on the
    /// files whose producers it keeps. Called only with evidence from its
    /// stored generation; with none, it is left unheard, and what waits on it
    /// stays `Served` ([`Self::settle_held`]).
    pub fn settle_carried(
        &self,
        service: &str,
        roots: &[WalkRoot],
        excluded: impl Fn(&Path) -> bool,
    ) {
        let mut verdicts = self
            .walked_verdicts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for path in graphql_files_under(roots) {
            let file = repo_relative(&self.repo_root, &path);
            if self.declared.contains(&file) || excluded(&path) {
                continue;
            }
            let votes = verdicts.entry(file).or_default();
            votes.serves = true;
            votes.heard.insert(service.to_string());
        }
    }

    /// Repository-relative form of a path from a service's scan, which runs
    /// under the canonical root rather than the root the catalogue was given.
    fn scanned_relative(&self, path: &Path) -> PathBuf {
        if path.starts_with(&self.canonical_root) {
            repo_relative(&self.canonical_root, path)
        } else {
            repo_relative(&self.repo_root, path)
        }
    }

    /// Whether `schema` is served, with the walked files' verdicts applied.
    fn is_served(&self, schema: &KnownSchema) -> bool {
        if schema.origin != SchemaOrigin::Served || self.declared.contains(&schema.file) {
            return schema.origin == SchemaOrigin::Served;
        }
        let verdicts = self
            .walked_verdicts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        verdicts.get(&schema.file).is_none_or(|votes| votes.serves)
    }

    /// Whether `schema` is a walked, undeclared file some service that walks
    /// it has not voted on yet, so whether it is served is not known. A file
    /// whose walkers were miscounted errs toward waiting: the wait ends with
    /// every service settled ([`Self::settle_held`]).
    fn awaits_walker(&self, schema: &KnownSchema) -> bool {
        if schema.origin != SchemaOrigin::Served || self.declared.contains(&schema.file) {
            return false;
        }
        let walkers = self.walkers.get(&schema.file).copied().unwrap_or(0);
        let verdicts = self
            .walked_verdicts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let heard = verdicts
            .get(&schema.file)
            .map_or(0, |votes| votes.heard.len());
        heard < walkers
    }

    /// A document's identity from what holds its basis: the service's own
    /// producers (`own_covers`) and the schema files that hold all of it, read
    /// with the votes heard so far. `transport` is asked only when a served
    /// and an external schema both hold it.
    fn identity_from(
        &self,
        own_covers: bool,
        covering: &[&KnownSchema],
        transport: impl FnOnce() -> TransportOrigin,
    ) -> DocumentIdentity {
        let served = own_covers || covering.iter().any(|s| self.is_served(s));
        let external: Vec<PathBuf> = covering
            .iter()
            .filter(|s| !self.is_served(s))
            .map(|s| s.file.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        match (served, external.is_empty()) {
            (true, true) => DocumentIdentity::Served,
            (false, false) => DocumentIdentity::External(external),
            (false, true) => DocumentIdentity::Unresolved,
            (true, false) => match transport() {
                TransportOrigin::Internal => DocumentIdentity::Served,
                TransportOrigin::External => DocumentIdentity::External(external),
                TransportOrigin::Unknown => DocumentIdentity::Unresolved,
            },
        }
    }

    /// Attribute each of `extraction`'s documents to a schema identity.
    ///
    /// A document's attribution basis is the set of its root fields that are a
    /// root field of SOME known schema. A field no schema has is left out of
    /// the basis rather than failing the document, so a document against the
    /// project's own schema that uses a field the server has since removed is
    /// still attributed to that schema and the removed field still reads as a
    /// missing operation. The candidates are the schemas holding the whole
    /// basis; the service's own producers (including schema text in its source
    /// files) are one more served candidate. Then:
    ///
    /// - empty basis: [`DocumentIdentity::NoLocalSchema`];
    /// - served candidates only: [`DocumentIdentity::Served`];
    /// - external candidates only: [`DocumentIdentity::External`];
    /// - both: `transport(file)` decides, and without an answer the document
    ///   is [`DocumentIdentity::Unresolved`];
    /// - no candidate (the basis spans schemas): [`DocumentIdentity::Unresolved`].
    ///
    /// The transport is a same-file HTTP call, so a `.graphql` file, which has
    /// none, is unresolved whenever the tie-break is needed.
    pub fn attribute(
        &self,
        extraction: &GraphqlExtraction,
        transport: impl Fn(&Path) -> TransportOrigin,
    ) -> ConsumerAttribution {
        let own: HashSet<String> = extraction
            .producers
            .iter()
            .map(|op| op.key.canonical())
            .collect();
        let mut fields_by_document: BTreeMap<(PathBuf, u32), BTreeSet<String>> = BTreeMap::new();
        for op in &extraction.consumers {
            fields_by_document
                .entry((op.file_path.clone(), op.document_line))
                .or_default()
                .insert(op.key.canonical());
        }
        let mut documents = HashMap::new();
        let mut held = HashMap::new();
        for (document, fields) in fields_by_document {
            let basis: Vec<&String> = fields
                .iter()
                .filter(|key| {
                    own.contains(*key) || self.schemas.iter().any(|s| s.root_keys.contains(*key))
                })
                .collect();
            let identity = if basis.is_empty() {
                DocumentIdentity::NoLocalSchema
            } else {
                let covers = |keys: &HashSet<String>| basis.iter().all(|key| keys.contains(*key));
                let own_covers = covers(&own);
                let covering: Vec<&KnownSchema> = self
                    .schemas
                    .iter()
                    .filter(|s| covers(&s.root_keys))
                    .collect();
                if covering.iter().any(|s| self.awaits_walker(s)) {
                    held.insert(
                        document.clone(),
                        HeldDocument {
                            own_covers,
                            covering: covering.iter().map(|s| s.file.clone()).collect(),
                            transport: transport(&document.0),
                        },
                    );
                    DocumentIdentity::Served
                } else {
                    self.identity_from(own_covers, &covering, || transport(&document.0))
                }
            };
            documents.insert(document, identity);
        }
        ConsumerAttribution { documents, held }
    }

    /// Decide the documents `service`'s attribution held, now that every
    /// service is settled ([`Self::attribute`]): each identity is read from
    /// the votes heard, as it would have been had every service that walks
    /// its files voted first. A document against a file some service that
    /// walks it has still not voted on (it was carried with no endpoints,
    /// failed, read no source, or excludes the file) stays `Served`: a pass
    /// that removes rows fails closed (carrick#3888). A held document that is
    /// not served has its rows removed from `calls` (the service's call rows),
    /// each with the one consumer entry `manifest` holds for it, so no type is
    /// compared for a call the index does not hold. Each row removed is
    /// counted in the service's record, so the report reads the same whatever
    /// order the services were scanned in. Returns how many rows were removed.
    pub fn settle_held(
        &self,
        service: &str,
        calls: &mut Vec<crate::analyzer::ApiEndpointDetails>,
        manifest: &mut Option<Vec<crate::cloud_storage::TypeManifestEntry>>,
    ) -> usize {
        let rows = self
            .held
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(service)
            .unwrap_or_default();
        let mut decided = AttributionSummary::default();
        for row in rows {
            let covering: Vec<&KnownSchema> = self
                .schemas
                .iter()
                .filter(|s| row.document.covering.contains(&s.file))
                .collect();
            if covering.iter().any(|s| self.awaits_walker(s)) {
                continue;
            }
            let identity = self.identity_from(row.document.own_covers, &covering, || {
                row.document.transport
            });
            if matches!(
                identity,
                DocumentIdentity::Served | DocumentIdentity::NoLocalSchema
            ) {
                continue;
            }
            let Some(at) = calls.iter().position(|call| self.is_row_of(call, &row)) else {
                continue;
            };
            let call = calls.remove(at);
            let (file, line) =
                crate::type_manifest::parse_file_location(&call.file_path.to_string_lossy());
            if let Some(entries) = manifest.as_mut()
                && let Some(entry) = entries.iter().position(|entry| {
                    entry.role == crate::cloud_storage::ManifestRole::Consumer
                        && entry.key == call.key
                        && entry.file_path == file
                        && entry.line_number == line
                })
            {
                entries.remove(entry);
            }
            match identity {
                DocumentIdentity::External(files) => {
                    *decided.external.entry(files).or_default() += 1;
                }
                _ => decided.unresolved += 1,
            }
        }
        let count = decided.external.values().sum::<usize>() + decided.unresolved;
        if count > 0 {
            let mut tally = self.tally.lock().unwrap_or_else(|e| e.into_inner());
            let summary = tally.entry(service.to_string()).or_default();
            for (files, n) in decided.external {
                *summary.external.entry(files).or_default() += n;
            }
            summary.unresolved += decided.unresolved;
        }
        count
    }

    /// Whether `call` is the consumer row `row` names: a document row at the
    /// same file, line and key, still bound `Served` as it was held.
    fn is_row_of(&self, call: &crate::analyzer::ApiEndpointDetails, row: &HeldRow) -> bool {
        if call.key != row.key
            || call.schema_binding != Some(SchemaBinding::Served)
            || call.resolution_source
                != Some(crate::agents::file_analyzer_agent::ResolutionSource::GraphqlDocument)
        {
            return false;
        }
        let location = call.file_path.to_string_lossy();
        let Some((file, line)) = location.rsplit_once(':') else {
            return false;
        };
        line.parse::<u32>() == Ok(row.line)
            && self.scanned_relative(Path::new(file)) == self.scanned_relative(&row.file)
    }

    /// Keep the rows of the documents `attribution` held among `service`'s
    /// consumers (`extraction`, once applied), for [`Self::settle_held`],
    /// replacing what an earlier attribution of the same service held.
    pub fn hold(
        &self,
        service: &str,
        attribution: &ConsumerAttribution,
        extraction: &GraphqlExtraction,
    ) {
        let rows: Vec<HeldRow> = extraction
            .consumers
            .iter()
            .filter_map(|op| {
                let document = attribution
                    .held
                    .get(&(op.file_path.clone(), op.document_line))?;
                Some(HeldRow {
                    document: document.clone(),
                    key: op.key.clone(),
                    file: op.file_path.clone(),
                    line: op.line,
                })
            })
            .collect();
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if rows.is_empty() {
            held.remove(service);
        } else {
            held.insert(service.to_string(), rows);
        }
    }

    /// Record what `service`'s attribution removed, replacing an earlier
    /// record for the same service (a retried service is analysed twice).
    pub fn record(&self, service: &str, summary: AttributionSummary) {
        let mut tally = self.tally.lock().unwrap_or_else(|e| e.into_inner());
        if summary.is_empty() {
            tally.remove(service);
        } else {
            tally.insert(service.to_string(), summary);
        }
    }

    /// The report lines for every service whose attribution removed an
    /// operation, in service order.
    pub fn notices(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let unserved = self.unserved.lock().unwrap_or_else(|e| e.into_inner());
        for (service, files) in unserved.iter() {
            for (file, count) in files {
                lines.push(format!(
                    "Service '{service}': {count} GraphQL schema field(s) in '{}' are not \
                     indexed as operations it serves. The file sits in its directory, but the \
                     service serves no HTTP route and no resolver was found for its fields, so \
                     it is read as another API's schema. If this service serves it, name the \
                     file in its `graphqlSchemas`.",
                    file.display()
                ));
            }
        }
        drop(unserved);
        let tally = self.tally.lock().unwrap_or_else(|e| e.into_inner());
        for (service, summary) in tally.iter() {
            for (files, count) in &summary.external {
                let files = files
                    .iter()
                    .map(|file| format!("'{}'", file.display()))
                    .collect::<Vec<_>>()
                    .join(" or ");
                lines.push(format!(
                    "Service '{service}': {count} GraphQL document operation(s) are written \
                     against {files}, which no service in this repository serves, so they are \
                     read as calls to an external API and not indexed. If a service here serves \
                     that schema, name the file in its `graphqlSchemas`."
                ));
            }
            if summary.unresolved > 0 {
                lines.push(format!(
                    "Service '{service}': {} GraphQL document operation(s) are not indexed \
                     because no single schema holds all their fields, or both a served and an \
                     external schema do and the call's base URL does not say which.",
                    summary.unresolved
                ));
            }
        }
        lines
    }
}

impl ConsumerAttribution {
    /// The identity of the document `op` was parsed from.
    pub fn identity(&self, op: &GraphqlOp) -> Option<&DocumentIdentity> {
        self.documents
            .get(&(op.file_path.clone(), op.document_line))
    }

    /// Remove every consumer whose document is external or unresolved, bind
    /// every kept consumer to its identity, and say how many were removed.
    pub fn apply(&self, extraction: &mut GraphqlExtraction) -> AttributionSummary {
        let mut summary = AttributionSummary::default();
        extraction.consumers.retain_mut(|op| {
            let binding = match self.identity(op) {
                Some(DocumentIdentity::External(files)) => {
                    *summary.external.entry(files.clone()).or_default() += 1;
                    return false;
                }
                Some(DocumentIdentity::Unresolved) => {
                    summary.unresolved += 1;
                    return false;
                }
                Some(DocumentIdentity::Served) => Some(SchemaBinding::Served),
                Some(DocumentIdentity::NoLocalSchema) => Some(SchemaBinding::NoLocalSchema),
                None => None,
            };
            op.schema_binding = binding;
            true
        });
        summary
    }
}

/// What the scan report says about one service's GraphQL schema coverage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphqlNotices {
    /// A `graphqlSchemas` declaration that did nothing. Printed as a warning.
    pub warnings: Vec<String>,
    /// The code-first hint: a service that uses GraphQL and serves routes but
    /// indexes no schema field and declares no schema file.
    pub hints: Vec<String>,
}

/// The facts [`service_notices`] decides from, gathered by the engine once a
/// service's rows are built.
#[derive(Debug, Clone, Copy)]
pub struct GraphqlServiceFacts<'a> {
    /// The service name as the report prints it.
    pub service: &'a str,
    /// Whether the service's config has any `graphqlSchemas` entry.
    pub declares_schemas: bool,
    /// What those entries resolved to.
    pub declared: &'a DeclaredSchemas,
    /// GraphQL producer rows the service indexed, from any source.
    pub producers: usize,
    /// Whether the service indexed at least one HTTP route. A GraphQL server is
    /// served on one, and a client-only app (whose GraphQL library is just as
    /// present) usually serves none, so this keeps the hint off the clients.
    pub serves_http: bool,
    /// GraphQL libraries the service depends on or was detected using.
    pub graphql_libraries: &'a [String],
}

/// Decide the per-service GraphQL lines for the scan report (carrick#1099).
///
/// The hint is gated on THIS service having no producer row, not on the scan
/// having no GraphQL row at all: a code-first server that also sends documents
/// to someone else's GraphQL API has consumer rows and still indexes none of
/// the operations it serves.
pub fn service_notices(facts: GraphqlServiceFacts<'_>) -> GraphqlNotices {
    let mut notices = GraphqlNotices::default();
    for problem in &facts.declared.problems {
        notices
            .warnings
            .push(format!("Service '{}': {problem}", facts.service));
    }
    if !facts.declares_schemas
        && facts.producers == 0
        && facts.serves_http
        && !facts.graphql_libraries.is_empty()
    {
        let mut libraries: Vec<&str> = facts.graphql_libraries.iter().map(String::as_str).collect();
        libraries.sort_unstable();
        libraries.dedup();
        let libraries = libraries
            .iter()
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(", ");
        notices.hints.push(format!(
            "Service '{}' uses GraphQL ({libraries}) and serves HTTP routes, but indexes no \
             GraphQL schema fields. If its schema is built in code, name the printed SDL file \
             in `graphqlSchemas` for this service in carrick.json.",
            facts.service
        ));
    }
    notices
}

/// Extract operations from raw GraphQL text. Tries SDL first (producers),
/// then executable-document parsing (consumers). `base_line` is the 1-based
/// line of the text's first line in its host file, so tagged-template
/// contents report host-file line numbers.
pub fn extract_from_document_text(
    text: &str,
    file_path: &Path,
    base_line: u32,
) -> GraphqlExtraction {
    extract_from_embedded_text(text, file_path, base_line, 0)
}

/// [`extract_from_document_text`] for text that starts `base_offset` bytes into
/// its host file, so each producer's `name_offset` is a byte of that file.
pub fn extract_from_embedded_text(
    text: &str,
    file_path: &Path,
    base_line: u32,
    base_offset: u32,
) -> GraphqlExtraction {
    parse_document_text(text, file_path, base_line, base_offset).unwrap_or_default()
}

/// The 1-based line and the byte of a field's name token in `text`. graphql-parser places a
/// described field's position at its description, so with one the description
/// string (a `"""` block or a `"` string) is skipped, then whitespace, commas
/// and `#` comments, and the name's line is the answer. A field with no
/// description keeps `line`. A position that points outside `text` answers
/// `(line, 0)`.
fn field_name_place(text: &str, line: usize, column: usize, described: bool) -> (usize, usize) {
    let mut start = 0;
    for _ in 1..line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return (line, 0),
        }
    }
    let Some((offset, _)) = text[start..].char_indices().nth(column.saturating_sub(1)) else {
        return (line, start);
    };
    if !described {
        return (line, start + offset);
    }
    let bytes = text.as_bytes();
    let mut at = start + offset;
    // Bytes only from here: a description may hold multi-byte characters, and
    // `at` must never be sliced as a str.
    let closer: &[u8] = if bytes[at..].starts_with(b"\"\"\"") {
        b"\"\"\""
    } else if bytes[at..].starts_with(b"\"") {
        b"\""
    } else {
        return (line, at);
    };
    at += closer.len();
    while at < bytes.len() {
        if bytes[at] == b'\\' {
            at += 2;
        } else if bytes[at..].starts_with(closer) {
            at += closer.len();
            break;
        } else {
            at += 1;
        }
    }
    let mut at = at.min(bytes.len());
    while at < bytes.len() {
        match bytes[at] {
            b' ' | b'\t' | b'\r' | b'\n' | b',' => at += 1,
            b'#' => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
            }
            _ => break,
        }
    }
    (
        line + bytes[start..at]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count(),
        at,
    )
}

/// [`extract_from_document_text`], with `None` when the text parses as neither
/// a schema nor an executable document, so a caller that reads a whole file
/// can record it as unread (carrick#3758).
fn parse_document_text(
    text: &str,
    file_path: &Path,
    base_line: u32,
    base_offset: u32,
) -> Option<GraphqlExtraction> {
    let mut extraction = GraphqlExtraction::default();
    let mut parsed = false;
    let to_line = |pos_line: usize| base_line.saturating_add(pos_line.saturating_sub(1) as u32);

    if let Ok(schema) = graphql_parser::parse_schema::<String>(text) {
        parsed = true;
        use graphql_parser::schema::{Definition, TypeDefinition, TypeExtension};

        // Root operation type names default to Query/Mutation/Subscription
        // but can be remapped by an explicit `schema { ... }` definition.
        let mut roots: Vec<(String, GraphqlOperationKind)> = vec![
            ("Query".to_string(), GraphqlOperationKind::Query),
            ("Mutation".to_string(), GraphqlOperationKind::Mutation),
            (
                "Subscription".to_string(),
                GraphqlOperationKind::Subscription,
            ),
        ];
        let mut has_type_system_definitions = false;

        for definition in &schema.definitions {
            if let Definition::SchemaDefinition(schema_def) = definition {
                has_type_system_definitions = true;
                roots.clear();
                if let Some(name) = &schema_def.query {
                    roots.push((name.clone(), GraphqlOperationKind::Query));
                }
                if let Some(name) = &schema_def.mutation {
                    roots.push((name.clone(), GraphqlOperationKind::Mutation));
                }
                if let Some(name) = &schema_def.subscription {
                    roots.push((name.clone(), GraphqlOperationKind::Subscription));
                }
            }
        }

        for definition in &schema.definitions {
            if let Some((name, output)) = sdl_output_type(definition) {
                extraction.schema_types.record_output(name, output);
            }
        }

        for definition in &schema.definitions {
            let (name, fields) = match definition {
                Definition::TypeDefinition(TypeDefinition::Object(obj)) => {
                    has_type_system_definitions = true;
                    (&obj.name, &obj.fields)
                }
                Definition::TypeExtension(TypeExtension::Object(ext)) => {
                    has_type_system_definitions = true;
                    (&ext.name, &ext.fields)
                }
                Definition::TypeDefinition(TypeDefinition::Interface(interface)) => {
                    has_type_system_definitions = true;
                    let names = interface.fields.iter().map(|field| field.name.clone());
                    extraction.schema_types.add(&interface.name, names);
                    continue;
                }
                Definition::TypeExtension(TypeExtension::Interface(interface)) => {
                    has_type_system_definitions = true;
                    let names = interface.fields.iter().map(|field| field.name.clone());
                    extraction.schema_types.add(&interface.name, names);
                    continue;
                }
                Definition::TypeExtension(TypeExtension::InputObject(input)) => {
                    has_type_system_definitions = true;
                    let names = input.fields.iter().map(|field| field.name.clone());
                    extraction.schema_types.add(&input.name, names);
                    continue;
                }
                Definition::TypeDefinition(other) => {
                    has_type_system_definitions = true;
                    if let TypeDefinition::InputObject(input) = other {
                        let names = input.fields.iter().map(|field| field.name.clone());
                        extraction.schema_types.add(&input.name, names);
                    }
                    if let Some((name, declaration)) = input_declaration(other) {
                        extraction
                            .input_declarations
                            .entry(name)
                            .or_insert(declaration);
                    }
                    continue;
                }
                Definition::TypeExtension(_) | Definition::DirectiveDefinition(_) => {
                    has_type_system_definitions = true;
                    continue;
                }
                Definition::SchemaDefinition(_) => continue,
            };
            extraction
                .schema_types
                .add(name, fields.iter().map(|field| field.name.clone()));
            let Some((_, kind)) = roots.iter().find(|(root, _)| root == name) else {
                continue;
            };
            extraction.schema_types.roots.insert(name.clone(), *kind);
            for field in fields {
                let (name_line, name_byte) = field_name_place(
                    text,
                    field.position.line,
                    field.position.column,
                    field.description.is_some(),
                );
                extraction.producers.push(GraphqlOp {
                    key: OperationKey::graphql(*kind, field.name.clone()),
                    file_path: file_path.to_path_buf(),
                    line: to_line(name_line),
                    document_line: base_line,
                    name_offset: base_offset.saturating_add(name_byte as u32),
                    // Deterministic anchor: the root field's SDL type
                    // expression (e.g. `Order`, `Order!`, `[Order!]!`).
                    primary_type_symbol: Some(render_sdl_type(&field.field_type)),
                    // Producers carry no consumer-side bound type.
                    payload_type_symbol: None,
                    payload_type_source: None,
                    // SDL alone has no resolver location; the file-analyzer's
                    // graphql_operations fill these in the engine merge (Stage B1).
                    resolver_file: None,
                    resolver_line: None,
                    // Set in the engine merge from the schema-keyed reader.
                    schema_keyed_place: None,
                    // Populated in the engine merge only when the LLM located a
                    // co-located backing type for a resolver-less field (#248).
                    response_type_symbol: None,
                    response_type_source: None,
                    // Producer-only fallback's consumer counterpart; never set
                    // on producers.
                    consumer_located_type_symbol: None,
                    consumer_located_type_source: None,
                    declared_result_type: None,
                    operation: None,
                    located_field_type: None,
                    schema_binding: None,
                    undeclared_selection: None,
                    arguments: sdl_arguments(field),
                    sdl_root_type: Some(name.clone()),
                    absent_module_document: None,
                    schema_result_type: None,
                });
            }
        }

        // SDL parsed and contained type-system definitions: this text is a
        // schema, not an executable document — done, even if no root fields
        // were found (e.g. a file defining only `type User`).
        if has_type_system_definitions {
            return Some(extraction);
        }
    }

    if let Ok(document) = graphql_parser::parse_query::<String>(text) {
        parsed = true;
        use graphql_parser::query::Definition;

        let fragments = crate::graphql_selection::fragments_of(&document);
        for definition in &document.definitions {
            let Definition::Operation(operation) = definition else {
                continue; // standalone fragments carry no operation identity
            };
            // `{ user }` shorthand is an anonymous query. Top-level fragment
            // spreads can't be resolved without the fragment source (often
            // interpolated) and introspection fields are no operation, so
            // neither is a root field here — skip, never guess.
            let (operation, roots) =
                crate::graphql_document_sites::parsed_operation(operation, &fragments);
            for field in roots {
                extraction.consumers.push(GraphqlOp {
                    // alias-aware: match on the real field name, not the alias
                    key: OperationKey::graphql(operation.kind, field.name.clone()),
                    file_path: file_path.to_path_buf(),
                    line: to_line(field.position.line),
                    document_line: base_line,
                    name_offset: 0,
                    // Executable documents carry no SDL type — the SDL-derived
                    // anchor stays unset. The consumer's real TS result type is
                    // captured separately at the `client.request<T>(DOC)` call
                    // site (see `payload_type_symbol`), populated by the TS-file
                    // pass below; SDL-text parsing has no call site, so it stays
                    // `None` here.
                    primary_type_symbol: None,
                    payload_type_symbol: None,
                    payload_type_source: None,
                    // Consumers never carry a resolver location.
                    resolver_file: None,
                    resolver_line: None,
                    schema_keyed_place: None,
                    // Producer-only fallback; never set on consumers.
                    response_type_symbol: None,
                    response_type_source: None,
                    // Populated in the engine merge only when the LLM located a
                    // co-located result type for a document with no explicit
                    // call-site generic (#268). The TS-file pass below still
                    // gets first shot via `payload_type_symbol`.
                    consumer_located_type_symbol: None,
                    consumer_located_type_source: None,
                    // Set only on a row placed at a call that executes a
                    // declared document (`graphql_document_sites`).
                    declared_result_type: None,
                    operation: Some(operation.clone()),
                    // Read once a locate has joined (carrick#1760).
                    located_field_type: None,
                    schema_binding: None,
                    // Read once attribution binds the row to a served schema.
                    undeclared_selection: None,
                    arguments: None,
                    sdl_root_type: None,
                    absent_module_document: None,
                    schema_result_type: None,
                });
            }
        }
    }

    parsed.then_some(extraction)
}

/// The output type a definition declares, for the service's type table.
fn sdl_output_type(
    definition: &graphql_parser::schema::Definition<'_, String>,
) -> Option<(String, SdlOutputType)> {
    use graphql_parser::schema::{Definition, TypeDefinition, TypeExtension};
    let fields = |fields: &[graphql_parser::schema::Field<'_, String>]| {
        SdlOutputType::Fields(
            fields
                .iter()
                .map(|f| (f.name.clone(), sdl_leaf(&f.field_type)))
                .collect(),
        )
    };
    match definition {
        Definition::TypeDefinition(TypeDefinition::Object(o)) => {
            Some((o.name.clone(), fields(&o.fields)))
        }
        Definition::TypeDefinition(TypeDefinition::Interface(i)) => {
            Some((i.name.clone(), fields(&i.fields)))
        }
        Definition::TypeExtension(TypeExtension::Object(o)) => {
            Some((o.name.clone(), fields(&o.fields)))
        }
        Definition::TypeExtension(TypeExtension::Interface(i)) => {
            Some((i.name.clone(), fields(&i.fields)))
        }
        Definition::TypeDefinition(TypeDefinition::Union(u)) => {
            Some((u.name.clone(), SdlOutputType::Union(u.types.clone())))
        }
        Definition::TypeExtension(TypeExtension::Union(u)) => {
            Some((u.name.clone(), SdlOutputType::Union(u.types.clone())))
        }
        Definition::TypeDefinition(TypeDefinition::Enum(e)) => {
            Some((e.name.clone(), SdlOutputType::Enum))
        }
        Definition::TypeDefinition(TypeDefinition::Scalar(s)) => {
            Some((s.name.clone(), SdlOutputType::Scalar))
        }
        _ => None,
    }
}

/// A field's SDL type with its wrappers, every named type a [`Leaf::Type`]
/// until [`graphql_types`] classifies it.
pub(crate) fn sdl_leaf(ty: &graphql_parser::schema::Type<'_, String>) -> Leaf {
    use graphql_parser::schema::Type;
    match ty {
        Type::NamedType(name) => Leaf::Type(name.clone()),
        Type::ListType(inner) => Leaf::List(Box::new(sdl_leaf(inner))),
        Type::NonNullType(inner) => Leaf::NonNull(Box::new(sdl_leaf(inner))),
    }
}

/// The service's type table (carrick#4403): every object, interface and
/// union its schemas declare, each field's named type classified against
/// every schema file of the service. `None` when they declare none.
pub fn graphql_types(declared: &SdlTypeFields) -> Option<GraphqlTypes> {
    let table: GraphqlTypes = declared
        .outputs
        .iter()
        .filter_map(|(name, output)| {
            let entry = match output {
                SdlOutputType::Fields(fields) => GraphqlType::Fields(
                    fields
                        .iter()
                        .map(|(field, leaf)| (field.clone(), classify_leaf(leaf, declared)))
                        .collect(),
                ),
                SdlOutputType::Union(members) => GraphqlType::Members(members.clone()),
                SdlOutputType::Enum | SdlOutputType::Scalar => return None,
            };
            Some((name.clone(), entry))
        })
        .collect();
    (!table.is_empty()).then_some(table)
}

/// `leaf` with each named type classified against the service's
/// declarations: a built-in or declared scalar, a declared enum, or a
/// reference (declared object, interface or union, or a name no schema of
/// the service declares).
fn classify_leaf(leaf: &Leaf, declared: &SdlTypeFields) -> Leaf {
    match leaf {
        Leaf::List(inner) => Leaf::List(Box::new(classify_leaf(inner, declared))),
        Leaf::NonNull(inner) => Leaf::NonNull(Box::new(classify_leaf(inner, declared))),
        Leaf::Type(name) | Leaf::Scalar(name) | Leaf::Enum(name) => {
            match declared.outputs.get(name) {
                Some(SdlOutputType::Enum) => Leaf::Enum(name.clone()),
                Some(SdlOutputType::Scalar) => Leaf::Scalar(name.clone()),
                None if crate::graphql_selection::BUILT_IN_SCALARS.contains(&name.as_str()) => {
                    Leaf::Scalar(name.clone())
                }
                Some(SdlOutputType::Fields(_) | SdlOutputType::Union(_)) | None => {
                    Leaf::Type(name.clone())
                }
            }
        }
    }
}

impl GraphqlOp {
    /// The root field this producer's response is read from (carrick#4403).
    /// `None` for a consumer.
    pub fn graphql_root(&self) -> Option<GraphqlRoot> {
        Some(GraphqlRoot {
            type_name: self.sdl_root_type.clone()?,
            field: self.key.graphql_field()?.to_string(),
        })
    }
}

/// A root field's argument list, or `None` when it declares no argument.
fn sdl_arguments(field: &graphql_parser::schema::Field<'_, String>) -> Option<SdlArguments> {
    if field.arguments.is_empty() {
        return None;
    }
    let arguments: Vec<String> = field
        .arguments
        .iter()
        .map(|argument| {
            let mut text = format!(
                "{}: {}",
                argument.name,
                render_sdl_type(&argument.value_type)
            );
            if let Some(default) = &argument.default_value {
                text.push_str(&format!(" = {default}"));
            }
            text
        })
        .collect();
    let mut named_types: Vec<String> = Vec::new();
    for argument in &field.arguments {
        let name = sdl_named_type(&argument.value_type);
        if !named_types.iter().any(|seen| seen == name) {
            named_types.push(name.to_string());
        }
    }
    Some(SdlArguments {
        signature: format!("{}({})", field.name, arguments.join(", ")),
        named_types,
    })
}

/// The declaration a request can reference, for the three kinds an argument
/// can name: `input`, `enum` and `scalar`. Output types cannot be arguments.
fn input_declaration(
    definition: &graphql_parser::schema::TypeDefinition<'_, String>,
) -> Option<(String, SdlInputDeclaration)> {
    use graphql_parser::schema::TypeDefinition;
    let (name, input_object, references) = match definition {
        TypeDefinition::InputObject(input) => (
            input.name.clone(),
            true,
            input
                .fields
                .iter()
                .map(|field| sdl_named_type(&field.value_type).to_string())
                .collect(),
        ),
        TypeDefinition::Enum(enumeration) => (enumeration.name.clone(), false, Vec::new()),
        TypeDefinition::Scalar(scalar) => (scalar.name.clone(), false, Vec::new()),
        _ => return None,
    };
    Some((
        name,
        SdlInputDeclaration {
            text: definition.to_string().trim().to_string(),
            input_object,
            references,
        },
    ))
}

/// The named type inside a type expression: `[Order!]!` -> `Order`.
fn sdl_named_type<'t>(ty: &'t graphql_parser::schema::Type<'_, String>) -> &'t str {
    use graphql_parser::schema::Type;
    match ty {
        Type::NamedType(name) => name,
        Type::ListType(inner) | Type::NonNullType(inner) => sdl_named_type(inner),
    }
}

/// A producer's request contract, printed from the SDL (carrick#1158): the
/// field's argument list, then every `input`, `enum` and `scalar` declaration
/// it reaches through its arguments and their input fields, in the order they
/// are first reached. Built-in scalars and types no schema this service reads
/// declares are named in the list and not printed.
///
/// The second element is the type an agent names this request by: the one
/// `input` object the arguments reference directly, when there is exactly one
/// (`createInvoice(input: CreateInvoiceInput!)` -> `CreateInvoiceInput`).
pub fn request_definition(
    arguments: &SdlArguments,
    declarations: &BTreeMap<String, SdlInputDeclaration>,
) -> (String, Option<String>) {
    let mut reached: Vec<&str> = Vec::new();
    let mut queue: std::collections::VecDeque<&str> =
        arguments.named_types.iter().map(String::as_str).collect();
    while let Some(name) = queue.pop_front() {
        if reached.contains(&name) {
            continue;
        }
        let Some(declaration) = declarations.get(name) else {
            continue;
        };
        reached.push(name);
        queue.extend(declaration.references.iter().map(String::as_str));
    }

    let mut definition = arguments.signature.clone();
    for name in &reached {
        definition.push_str("\n\n");
        definition.push_str(&declarations[*name].text);
    }

    let direct_inputs: Vec<&String> = arguments
        .named_types
        .iter()
        .filter(|name| declarations.get(*name).is_some_and(|d| d.input_object))
        .collect();
    let symbol = match direct_inputs.as_slice() {
        [only] => Some((*only).clone()),
        _ => None,
    };
    (definition, symbol)
}

/// Render an SDL field type to its canonical GraphQL type expression
/// (`Order`, `Order!`, `[Order!]!`). This is the deterministic producer anchor
/// (#248): it travels straight from the parsed schema with no resolver mapping,
/// so it works for any schema-first SDL regardless of the server framework.
fn render_sdl_type(ty: &graphql_parser::schema::Type<'_, String>) -> String {
    use graphql_parser::schema::Type;
    match ty {
        Type::NamedType(name) => name.clone(),
        Type::ListType(inner) => format!("[{}]", render_sdl_type(inner)),
        Type::NonNullType(inner) => format!("{}!", render_sdl_type(inner)),
    }
}

/// List-nesting depth of a rendered SDL type expression (#248): `[Order!]!` → 1,
/// `[[Order!]!]!` → 2, `Order`/`Order!` → 0. Non-null (`!`) markers do not add
/// depth. Used to wrap a resolver-less field's bundled element type in the right
/// number of TS array levels (`Order` → `Order[]` for `[Order!]!`) so the
/// producer's response contract matches the SDL list shape.
pub fn graphql_list_depth(rendered_sdl_type: &str) -> u32 {
    rendered_sdl_type.chars().take_while(|c| *c == '[').count() as u32
}

/// Join a `gql`/`graphql` tagged template's literal parts, dropping
/// interpolations (interpolated fragments leave unresolved spreads that still
/// parse; an interpolation mid-token breaks the parse and the document is
/// skipped silently downstream).
fn tagged_tpl_text(node: &TaggedTpl) -> String {
    node.tpl
        .quasis
        .iter()
        .map(|quasi| {
            quasi
                .cooked
                .as_ref()
                .map(|c| c.to_string_lossy().into_owned())
                .unwrap_or_else(|| quasi.raw.to_string())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The single operation key of an already-extracted `gql` document, when it has
/// exactly one operation-field consumer (the `const NAME = gql\`...\`` shape the
/// request call site binds by ident). Returns `None` for SDL, multi-field, or
/// empty extractions — those don't map cleanly to one request binding. Operates
/// on the merged extraction the tagged-template handler already produced, so the
/// document text is parsed only once.
fn single_operation_key(extraction: &GraphqlExtraction) -> Option<&OperationKey> {
    if !extraction.producers.is_empty() || extraction.consumers.len() != 1 {
        return None;
    }
    extraction.consumers.first().map(|op| &op.key)
}

/// Extract operations from `gql`/`graphql` tagged template literals in a
/// TypeScript/JavaScript file, and recover the consumer's bound TS result type
/// from `client.request<T>(DOC)` call sites (the consumer anchor the SDL path
/// can't provide).
fn extract_from_ts_file(file_path: &Path) -> GraphqlExtraction {
    let cm: Lrc<SourceMap> = Default::default();
    let handler = Handler::with_tty_emitter(ColorConfig::Never, false, false, Some(cm.clone()));

    let globals = Globals::new();
    GLOBALS.set(&globals, || {
        let Some(module) = parse_file(file_path, &cm, &handler) else {
            return GraphqlExtraction::default();
        };

        let mut visitor = TaggedTplVisitor {
            cm: cm.clone(),
            file_path,
            extraction: GraphqlExtraction::default(),
            type_imports: HashMap::new(),
            gql_const_key: HashMap::new(),
            request_key_types: HashMap::new(),
            pending_gql_binding: None,
        };
        module.visit_with(&mut visitor);

        // Backfill consumer anchors: for each consumer op whose operation key had
        // a typed `request<T>(DOC)` call site, set the captured symbol. Matching on
        // the full canonical key (kind + field) keeps a query and a mutation that
        // share a field name from cross-anchoring.
        let TaggedTplVisitor {
            mut extraction,
            request_key_types,
            ..
        } = visitor;
        for op in &mut extraction.consumers {
            if op.key.graphql_field().is_some()
                && let Some((symbol, source)) = request_key_types.get(&op.key.canonical())
            {
                op.payload_type_symbol = Some(symbol.clone());
                op.payload_type_source = source.clone();
            }
        }
        extraction
    })
}

/// Map every tracked `const NAME = gql\`...\`` document binding in `file_path`
/// to its single operation's canonical key (`TICKET_QUERY → graphql|query|ticket`).
///
/// This is the deterministic document-identity index the file-analyzer
/// post-processor uses to repair a `client.request(DOC)` data call whose target
/// the model reported as the shared transport URL instead of the operation: the
/// call text names the document binding, and this map turns that binding into
/// the exact canonical key the operation matcher joins on. Reuses the same
/// single-parse `gql_const_key` the anchor path already builds, so there is no
/// second document parse and no separate identity notion to drift.
///
/// Returns an empty map when the file has no tracked single-operation documents
/// (a multi-field document or SDL never enters `gql_const_key`, so it is never a
/// rewrite target — we only ever rewrite to an unambiguous operation key).
pub fn document_operation_keys(file_path: &Path) -> HashMap<String, String> {
    let cm: Lrc<SourceMap> = Default::default();
    let handler = Handler::with_tty_emitter(ColorConfig::Never, false, false, Some(cm.clone()));

    let globals = Globals::new();
    GLOBALS.set(&globals, || {
        let Some(module) = parse_file(file_path, &cm, &handler) else {
            return HashMap::new();
        };

        let mut visitor = TaggedTplVisitor {
            cm: cm.clone(),
            file_path,
            extraction: GraphqlExtraction::default(),
            type_imports: HashMap::new(),
            gql_const_key: HashMap::new(),
            request_key_types: HashMap::new(),
            pending_gql_binding: None,
        };
        module.visit_with(&mut visitor);
        visitor.gql_const_key
    })
}

struct TaggedTplVisitor<'a> {
    cm: Lrc<SourceMap>,
    file_path: &'a Path,
    extraction: GraphqlExtraction,
    /// Named-import local name → module specifier, so a consumer's bound result
    /// type imported as a named symbol can be anchored (copy of the socket
    /// `type_imports` pattern).
    type_imports: HashMap<String, String>,
    /// `gql`/`graphql` const binding ident → the document's single operation
    /// key in canonical form (`GET_ORDER` → `graphql|query|order`). Keying by the
    /// canonical key (kind + field), not the bare field, keeps a `query` and a
    /// `mutation` that share one field name in the same file from colliding. The
    /// request call site binds the document by this ident, so this joins the call
    /// site's type to the consumer op.
    gql_const_key: HashMap<String, String>,
    /// Canonical operation key → `(bound type symbol, import source)` recovered
    /// from a `request<T>(DOC)` call site. Filled in `visit_call_expr` once both
    /// the gql-const binding and the call site are known. Keyed by canonical key
    /// (not bare field) so it matches the consumer op's `key.canonical()` exactly.
    request_key_types: HashMap<String, (String, Option<String>)>,
    /// Binding ident of the `const NAME = gql\`...\`` declarator currently being
    /// visited, so the `visit_tagged_tpl` handler — which already parses the
    /// document to build the consumer op — can record `NAME → operation key` from
    /// that single parse instead of parsing the text a second time.
    pending_gql_binding: Option<String>,
}

impl TaggedTplVisitor<'_> {
    /// Capture a `receiver.method<T>(DOC)`-style GraphQL execution call. The
    /// capture is keyed entirely on a structural triad, with NO method-name
    /// allowlist and NO client-identifier allowlist, so it is framework-agnostic:
    ///   (a) it is a member call (`obj.method(...)`);
    ///   (b) it carries an explicit TS type generic (`method<OrderView>(...)`);
    ///   (c) its first positional argument is an ident bound to a tracked `gql`
    ///       document const (looked up in `gql_const_key`).
    /// Those three together identify a GraphQL execution by construction — the
    /// method name (`request`/`query`/`exec`/…) adds nothing over "first arg is a
    /// known gql document", so it is not inspected. The generic + known-gql-const
    /// requirements keep precision: a plain `foo.map<T>(x)` is never captured
    /// because `x` is not a tracked gql document.
    fn capture_request_call(&mut self, node: &CallExpr) {
        let Callee::Expr(callee) = &node.callee else {
            return;
        };
        let Expr::Member(member) = &**callee else {
            return;
        };
        // The call must be a member call (`obj.method(...)`) — but the method
        // name itself is intentionally NOT inspected (no allowlist).
        if member.prop.as_ident().is_none() {
            return;
        }
        // Must carry an explicit TS type argument (`request<OrderView>(...)`).
        let Some(type_args) = node.type_args.as_ref() else {
            return;
        };
        let Some(type_arg) = type_args.params.first() else {
            return;
        };
        // First argument must be a bare ident bound to a recorded gql document.
        let Some(first) = node.args.first() else {
            return;
        };
        let Expr::Ident(doc_ident) = &*first.expr else {
            return;
        };
        let Some(canonical_key) = self.gql_const_key.get(doc_ident.sym.as_ref()) else {
            return;
        };
        let canonical_key = canonical_key.clone();
        // The canonical key is `graphql|<kind>|<field>`; the wrapper-unwrap rule
        // matches the single property name against the operation field, so pull
        // the field back out of the key (last `|`-segment).
        let field = canonical_key.rsplit('|').next().unwrap_or("").to_string();

        // Unwrap `{ <field>: T }` to T when the single property name matches the
        // operation field (`{ order: OrderView }` for the `order` op); otherwise
        // the result is `None` (see `resolve_request_type_arg`). Keyed on the
        // parsed gql field name, never a hardcoded list.
        let resolved = resolve_request_type_arg(type_arg, &field);
        if let Some(symbol) = resolved {
            let source = self.type_imports.get(&symbol).cloned();
            self.request_key_types
                .insert(canonical_key, (symbol, source));
        }
    }
}

/// Whether a template's tag is named for GraphQL (`gql`, `graphql`). The one
/// reader of a tag's name: any other tag is read by its text
/// ([`is_graphql_document_text`]). The `{ ... }` shorthand parses as a
/// document from plenty of text that is not GraphQL, so the name still decides
/// it; the shorthand can read the store's labels instead once this module can
/// (N17).
fn is_graphql_tag_name(tag: &Expr) -> bool {
    matches!(tag, Expr::Ident(ident) if matches!(ident.sym.as_ref(), "gql" | "graphql"))
}

/// Whether the text of a template under any tag is a GraphQL document: an
/// executable one with a named operation or a fragment, or SDL with at least
/// one definition.
fn is_graphql_document_text(text: &str) -> bool {
    crate::graphql_document_sites::is_executable_document(text)
        || graphql_parser::parse_schema::<String>(text)
            .is_ok_and(|schema| !schema.definitions.is_empty())
}

impl Visit for TaggedTplVisitor<'_> {
    fn visit_import_decl(&mut self, node: &ImportDecl) {
        // Record every named import's local name → module specifier (copy of the
        // socket pattern) so an imported result type can carry its source.
        let source = node.src.value.to_string_lossy();
        for specifier in &node.specifiers {
            if let ImportSpecifier::Named(named) = specifier {
                self.type_imports
                    .insert(named.local.sym.to_string(), source.to_string());
            }
        }
    }

    fn visit_var_declarator(&mut self, node: &VarDeclarator) {
        // `const NAME = gql\`...\`` — stash the binding ident so the child
        // `TaggedTpl` (which parses the document anyway) records `NAME → key`
        // from that one parse, rather than parsing the text a second time here.
        let mut stashed = false;
        if let (swc_ecma_ast::Pat::Ident(binding), Some(init)) = (&node.name, node.init.as_deref())
            && matches!(init, Expr::TaggedTpl(_))
        {
            self.pending_gql_binding = Some(binding.id.sym.to_string());
            stashed = true;
        }
        node.visit_children_with(self);
        if stashed {
            // Clear in case the document had no single operation key (multi-field
            // or SDL): the binding must not leak onto a later tagged template.
            self.pending_gql_binding = None;
        }
    }

    fn visit_tagged_tpl(&mut self, node: &TaggedTpl) {
        // The binding stashed for this template (the declarator's init is the
        // first tagged template under it); taken now so a rejected template
        // cannot leave it for one nested inside.
        let binding = self.pending_gql_binding.take();
        let text = tagged_tpl_text(node);
        if is_graphql_tag_name(&node.tag) || is_graphql_document_text(&text) {
            let base_line = self.cm.lookup_char_pos(node.span().lo).line as u32;
            // The template's first byte in the file, past its backtick.
            let base_offset = self
                .cm
                .lookup_byte_offset(node.tpl.span.lo)
                .pos
                .0
                .saturating_add(1);
            let parsed = extract_from_embedded_text(&text, self.file_path, base_line, base_offset);
            // Reuse this single parse to record the const→key association for the
            // enclosing `const NAME = <tag>\`...\`` declarator (set in
            // `visit_var_declarator`), so the document is parsed only once.
            if let Some(binding) = binding
                && let Some(key) = single_operation_key(&parsed)
            {
                self.gql_const_key.insert(binding, key.canonical());
            }
            self.extraction.merge(parsed);
        }
        node.visit_children_with(self);
    }

    fn visit_call_expr(&mut self, node: &CallExpr) {
        self.capture_request_call(node);
        node.visit_children_with(self);
    }
}

/// Resolve the TS type argument of a `request<T>(DOC)` call to a single anchor
/// symbol. `request<OrderView>` → `OrderView`; `request<{ order: OrderView }>`
/// with `field == "order"` unwraps to `OrderView`. Anything we can't anchor to a
/// single named symbol returns `None` and the consumer stays unanchored — we do
/// not guess. That includes: a single-property wrapper whose key does NOT match
/// the operation field (the whole literal would be the bound type, but a literal
/// has no single symbol name); type args that aren't a bare named reference or a
/// matching single-field envelope; and built-in/primitive references. Precision
/// over recall.
fn resolve_request_type_arg(type_arg: &TsType, field: &str) -> Option<String> {
    match type_arg {
        // `request<OrderView>` — a bare named reference.
        TsType::TsTypeRef(_) => named_type_symbol_of(type_arg),
        // `request<{ order: OrderView }>` — single-property object literal.
        TsType::TsTypeLit(lit) => {
            let mut props = lit.members.iter().filter_map(|member| match member {
                TsTypeElement::TsPropertySignature(prop) => Some(prop),
                _ => None,
            });
            let prop = props.next()?;
            // Exactly one property, or we can't tell which is the envelope.
            if props.next().is_some() {
                return None;
            }
            let prop_name = match &*prop.key {
                Expr::Ident(ident) => ident.sym.to_string(),
                Expr::Lit(swc_ecma_ast::Lit::Str(s)) => s.value.to_string_lossy().into_owned(),
                _ => return None,
            };
            let inner = prop.type_ann.as_ref()?;
            if prop_name == field {
                // The single property IS the operation envelope — unwrap to T.
                named_type_symbol_of(&inner.type_ann)
            } else {
                // The single property is NOT the operation field — the whole
                // literal is the bound type, but a literal has no single symbol
                // name to anchor on, so leave it unanchored (precision).
                None
            }
        }
        _ => None,
    }
}

/// Bare symbol name of a simple named type reference (`OrderView` from a
/// `TsTypeRef`), reusing the socket precision rules: only an unqualified,
/// non-generic, non-builtin reference yields a symbol.
fn named_type_symbol_of(ty: &TsType) -> Option<String> {
    match ty {
        TsType::TsTypeRef(type_ref) if type_ref.type_params.is_none() => {
            match &type_ref.type_name {
                TsEntityName::Ident(ident) => {
                    let name = ident.sym.to_string();
                    if is_builtin_type(&name) {
                        None
                    } else {
                        Some(name)
                    }
                }
                TsEntityName::TsQualifiedName(_) => None,
            }
        }
        _ => None,
    }
}

/// Lowercase/well-known TS types that must never be treated as a resolvable
/// payload anchor (mirror of `socket_io::is_builtin_type`).
fn is_builtin_type(name: &str) -> bool {
    matches!(
        name,
        "any"
            | "unknown"
            | "never"
            | "void"
            | "object"
            | "string"
            | "number"
            | "boolean"
            | "bigint"
            | "symbol"
            | "undefined"
            | "null"
            | "Array"
            | "Promise"
            | "Record"
            | "Map"
            | "Set"
            | "Date"
            | "Object"
            | "String"
            | "Number"
            | "Boolean"
            | "Symbol"
            | "BigInt"
            | "Function"
            | "RegExp"
            | "Error"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    /// carrick#5307: the share edge, a second definer, a declaring definer,
    /// and the floor for a small schema.
    #[test]
    fn a_printed_schema_is_served_from_ninety_percent_by_one_service() {
        let all = [true; 3];
        assert_eq!(printed_schema_server(&[0, 90, 0], &all, 100), Some(1));
        assert_eq!(printed_schema_server(&[0, 89, 0], &all, 100), None);
        assert_eq!(
            printed_schema_server(&[5, 5], &all, 5),
            None,
            "two definers"
        );
        assert_eq!(
            printed_schema_server(&[100, 1], &all, 100),
            None,
            "another holds one"
        );
        assert_eq!(
            printed_schema_server(&[100, 1], &[true, false], 100),
            None,
            "a declaring service that defines one blocks too"
        );
        assert_eq!(
            printed_schema_server(&[0, 100], &[true, false], 100),
            None,
            "a declaring service never serves a schema it does not declare"
        );
        assert_eq!(printed_schema_server(&[0, 0], &all, 4), None);
        assert_eq!(printed_schema_server(&[], &[], 0), None);
        assert_eq!(printed_schema_server(&[3], &all, 3), Some(0), "the floor");
        assert_eq!(
            printed_schema_server(&[2], &all, 2),
            None,
            "under the floor"
        );
        assert_eq!(printed_schema_server(&[1], &all, 1), None, "one field");
    }

    fn producer_lines(sdl: &str, base_line: u32) -> Vec<u32> {
        extract_from_document_text(sdl, Path::new("schema.graphql"), base_line)
            .producers
            .iter()
            .map(|op| op.line)
            .collect()
    }

    /// A producer sits on its field's name line, not on the description above
    /// it (carrick#1295): one-line and multi-line block strings, a `"` string,
    /// no description, a description that reads like a field, an escaped
    /// triple quote, a comment between description and name, and an embedded
    /// document with a base line.
    #[test]
    fn a_described_field_is_on_its_name_line() {
        let sdl = r#"type Query {
  """Doc"""
  one: Int
  """
  Many
  lines
  """
  two: Int
  "plain"
  three: Int
  plain: Int
  """approve(id: ID!): Bill \""" x"""
  # note
  four: Int
}
"#;
        assert_eq!(producer_lines(sdl, 1), vec![3, 8, 10, 11, 14]);
        assert_eq!(producer_lines(sdl, 10), vec![12, 17, 19, 20, 23]);
    }

    /// The byte of a producer's name token (carrick#3989): distinct for
    /// neighbours that share a prefix, past a description, and on one line, and
    /// shifted by a template's own first byte.
    #[test]
    fn a_field_name_offset_points_at_its_name() {
        let offsets = |text: &str, base: u32| -> Vec<(String, u32)> {
            extract_from_embedded_text(text, Path::new("schema.graphql"), 1, base)
                .producers
                .iter()
                .map(|op| (op.key.canonical(), op.name_offset))
                .collect()
        };
        let check = |text: &str, base: u32| {
            for (key, offset) in offsets(text, base) {
                let name = key.rsplit('|').next().unwrap();
                assert!(
                    text[(offset - base) as usize..].starts_with(name),
                    "{key} at {offset}"
                );
            }
            let mut all: Vec<u32> = offsets(text, base).into_iter().map(|o| o.1).collect();
            let seen = all.len();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), seen, "offsets are distinct in {text:?}");
        };
        check("type Query {\n  crate: Int\n  crates: Int\n}\n", 0);
        check(
            "type Query {\n  \"\"\"Described.\n  crate: here\"\"\"\n  crate: Int\n  crates: Int\n}\n",
            0,
        );
        check("type Query { a: Int b: Int }", 0);
        check("type Query { a: Int b: Int }", 40);
        assert_eq!(offsets("type Query { a: Int b: Int }", 40)[0].1, 53);
    }

    /// Multi-byte characters in a description must not panic the scan, and an
    /// unterminated description must not either.
    #[test]
    fn a_description_with_multibyte_text_is_skipped_safely() {
        let sdl = "type Query {\n  \"\"\"Café \u{1F600}\n  日本語\"\"\"\n  one: Int\n  \"say \\\"é\\\" \u{1F600}\"\n  two: Int\n  \"\"\"é\\\"\u{1F600}\"\"\"\n  three: Int\n}\n";
        assert_eq!(producer_lines(sdl, 1), vec![4, 6, 8]);
        // Unterminated at end of file: the parser rejects it, no panic.
        let open = "type Query {\n  \"\"\"é\u{1F600} never closed\n  one: Int\n}\n";
        let _ = producer_lines(open, 1);
        assert_eq!(field_name_place(open, 2, 3, true).0, 5);
    }

    /// A repo with a `.graphql` file inside and a link to one outside it.
    /// Returns the temp dir and the repo root (canonical).
    #[cfg(unix)]
    fn repo_with_linked_schemas() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("repo");
        std::fs::create_dir_all(root.join("schema")).unwrap();
        std::fs::create_dir_all(dir.path().join("outside")).unwrap();
        std::fs::write(root.join(".git"), "gitdir: x").unwrap();
        std::fs::write(root.join("schema/own.graphql"), "type Query { a: Int }").unwrap();
        std::fs::write(
            dir.path().join("outside/theirs.graphql"),
            "type Query { b: Int }",
        )
        .unwrap();
        std::os::unix::fs::symlink(
            dir.path().join("outside/theirs.graphql"),
            root.join("schema/linked.graphql"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            root.join("schema/own.graphql"),
            root.join("schema/inner.graphql"),
        )
        .unwrap();
        (dir, root)
    }

    /// Each of `roots`, walked whole.
    fn whole(roots: Vec<PathBuf>) -> Vec<WalkRoot> {
        roots.into_iter().map(WalkRoot::from).collect()
    }

    fn names(root: &Path, files: Vec<PathBuf>) -> Vec<String> {
        files
            .iter()
            .map(|p| p.strip_prefix(root).unwrap_or(p).display().to_string())
            .collect()
    }

    /// carrick#2260: untrusted, a linked `.graphql` file whose real path is
    /// outside the checkout is not listed; one that lands inside still is.
    #[cfg(unix)]
    #[test]
    fn untrusted_service_schema_walk_skips_a_link_out_of_the_checkout() {
        let (_dir, root) = repo_with_linked_schemas();
        let roots = vec![WalkRoot::from(root.clone())];
        let open = names(&root, graphql_files_under_within(&roots, |_| None));
        assert!(
            open.contains(&"schema/linked.graphql".to_string()),
            "{open:?}"
        );
        let bounded = names(
            &root,
            graphql_files_under_within(&roots, |r| Some(r.to_path_buf())),
        );
        assert!(
            !bounded.contains(&"schema/linked.graphql".to_string()),
            "{bounded:?}"
        );
        assert!(
            bounded.contains(&"schema/own.graphql".to_string()),
            "{bounded:?}"
        );
        assert!(
            bounded.contains(&"schema/inner.graphql".to_string()),
            "{bounded:?}"
        );
    }

    fn keys(ops: &[GraphqlOp]) -> Vec<String> {
        let mut keys: Vec<String> = ops.iter().map(|op| op.key.canonical()).collect();
        keys.sort();
        keys
    }

    #[test]
    fn a_graphql_file_that_does_not_parse_is_on_the_unread_list() {
        let repo = tempfile::tempdir().unwrap();
        let src = repo.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("good.graphql"), "type Query { item: String }").unwrap();
        std::fs::write(src.join("broken_schema.graphql"), "type Query { item: ").unwrap();
        std::fs::write(src.join("broken_document.graphql"), "query Q { item ").unwrap();
        std::fs::write(src.join("empty.graphql"), "  \n").unwrap();
        let service = "graphql-unread-3758".to_string();
        crate::scan_health::forget_service_losses(Some(&service));
        let extraction = crate::current_service::sync_scope(Some(service.clone()), || {
            scan_repo(std::slice::from_ref(&src), &[], &[])
        });
        let unread = crate::scan_health::unread_sources_for(Some(&service));
        crate::scan_health::forget_service_losses(Some(&service));
        let mut named: Vec<String> = unread
            .iter()
            .map(|(path, reason)| {
                assert_eq!(*reason, crate::findings::FileNotReadReason::DoesNotParse);
                Path::new(path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into()
            })
            .collect();
        named.sort();
        assert_eq!(named, ["broken_document.graphql", "broken_schema.graphql"]);
        assert_eq!(keys(&extraction.producers), ["graphql|query|item"]);
    }

    #[test]
    fn vite_artifacts_are_excluded_from_schema_discovery() {
        let repo = tempfile::tempdir().unwrap();
        for directory in ["src", ".vite/deps", "src/.vite/deps"] {
            let dir = repo.path().join(directory);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("schema.graphql"), "type Query { item: String }").unwrap();
        }
        let extraction = scan_repo(&[repo.path().to_path_buf()], &[], &[]);
        assert_eq!(extraction.producers.len(), 1);
        assert_eq!(
            extraction.producers[0].file_path,
            repo.path().join("src/schema.graphql")
        );
    }

    /// `(canonical_key, primary_type_symbol)` pairs, sorted, for asserting the
    /// deterministic anchor derived for each producer.
    fn anchors(ops: &[GraphqlOp]) -> Vec<(String, Option<String>)> {
        let mut pairs: Vec<(String, Option<String>)> = ops
            .iter()
            .map(|op| (op.key.canonical(), op.primary_type_symbol.clone()))
            .collect();
        pairs.sort();
        pairs
    }

    /// #248: an SDL producer's deterministic anchor is the root field's SDL type
    /// expression — bare (`Order`), non-null (`Order!`), and list
    /// (`[Order!]!`) forms all render canonically, with no resolver mapping.
    #[test]
    fn sdl_producers_anchor_on_their_field_type_expression() {
        let sdl = r#"
            type Order { id: ID! }
            type Query {
                order(id: ID!): Order
                orders: [Order!]!
            }
            type Mutation {
                refundOrder(id: ID!): Order!
            }
            type Subscription {
                orderUpdated: Order!
            }
        "#;
        let result = extract_from_document_text(sdl, Path::new("schema.graphql"), 1);
        assert_eq!(
            anchors(&result.producers),
            vec![
                (
                    "graphql|mutation|refundOrder".to_string(),
                    Some("Order!".to_string())
                ),
                ("graphql|query|order".to_string(), Some("Order".to_string())),
                (
                    "graphql|query|orders".to_string(),
                    Some("[Order!]!".to_string())
                ),
                (
                    "graphql|subscription|orderUpdated".to_string(),
                    Some("Order!".to_string())
                ),
            ]
        );
    }

    fn table_of(sdl: &str) -> GraphqlTypes {
        let result = extract_from_document_text(sdl, Path::new("schema.graphql"), 1);
        graphql_types(&result.schema_types).expect("table")
    }

    fn json_of<T: serde::Serialize>(value: &T) -> serde_json::Value {
        serde_json::to_value(value).expect("serialises")
    }

    /// carrick#4403: the wire shape the cloud's reader is built against, one
    /// example of each `Leaf` variant, each table entry and the root.
    #[test]
    fn graphql_types_wire_shape_is_pinned() {
        let ty = |name: &str| Box::new(Leaf::Type(name.to_string()));
        assert_eq!(
            json_of(&Leaf::Scalar("String".into())),
            serde_json::json!({ "scalar": "String" })
        );
        assert_eq!(
            json_of(&Leaf::Enum("Status".into())),
            serde_json::json!({ "enum": "Status" })
        );
        assert_eq!(
            json_of(&Leaf::List(ty("Line"))),
            serde_json::json!({ "list": { "type": "Line" } })
        );
        assert_eq!(
            json_of(&Leaf::NonNull(ty("Line"))),
            serde_json::json!({ "non_null": { "type": "Line" } })
        );
        assert_eq!(
            json_of(&Leaf::Type("Invoice".into())),
            serde_json::json!({ "type": "Invoice" })
        );
        assert_eq!(
            json_of(&GraphqlType::Fields(BTreeMap::from([(
                "id".to_string(),
                Leaf::Scalar("ID".into())
            )]))),
            serde_json::json!({ "fields": { "id": { "scalar": "ID" } } })
        );
        assert_eq!(
            json_of(&GraphqlType::Members(vec!["Card".into(), "Bank".into()])),
            serde_json::json!({ "members": ["Card", "Bank"] })
        );
        assert_eq!(
            json_of(&GraphqlRoot {
                type_name: "Query".into(),
                field: "invoice".into()
            }),
            serde_json::json!({ "type": "Query", "field": "invoice" })
        );
    }

    /// Each field keeps its list and non-null wrappers; a named type is a
    /// built-in or declared scalar, a declared enum, or a reference.
    #[test]
    fn graphql_types_state_each_field_with_its_wrappers() {
        let table = table_of(
            r#"
            scalar DateTime
            enum Status { A B }
            type Line { unitPriceMinor: String! }
            type Invoice {
                id: ID!
                totalMinor: String
                issuedOn: DateTime!
                lines: [Line!]!
                status: Status
            }
            type Query { invoice(id: ID!): Invoice }
        "#,
        );
        assert_eq!(
            json_of(&table),
            serde_json::json!({
                "Invoice": { "fields": {
                    "id": { "non_null": { "scalar": "ID" } },
                    "totalMinor": { "scalar": "String" },
                    "issuedOn": { "non_null": { "scalar": "DateTime" } },
                    "lines": { "non_null": { "list": { "non_null": { "type": "Line" } } } },
                    "status": { "enum": "Status" },
                } },
                "Line": { "fields": {
                    "unitPriceMinor": { "non_null": { "scalar": "String" } },
                } },
                "Query": { "fields": { "invoice": { "type": "Invoice" } } },
            })
        );
    }

    /// A type that reaches itself is two references, not a walk.
    #[test]
    fn graphql_types_hold_a_cycle_as_references() {
        let table = table_of(
            r#"
            type Node { id: ID!, parent: Node, kids: [Node!]! }
            type Query { node: Node }
        "#,
        );
        assert_eq!(
            json_of(&table["Node"]),
            serde_json::json!({ "fields": {
                "id": { "non_null": { "scalar": "ID" } },
                "parent": { "type": "Node" },
                "kids": { "non_null": { "list": { "non_null": { "type": "Node" } } } },
            } })
        );
    }

    /// A union records its members; an interface records its fields.
    #[test]
    fn graphql_types_record_union_members_and_interface_fields() {
        let table = table_of(
            r#"
            interface Named { name: String }
            type Card implements Named { name: String, last4: String }
            type Bank implements Named { name: String, iban: String }
            union Method = Card | Bank
            type Query { method: Method, named: [Named!]! }
        "#,
        );
        assert_eq!(
            table["Method"],
            GraphqlType::Members(vec!["Card".to_string(), "Bank".to_string()])
        );
        assert_eq!(
            json_of(&table["Named"]),
            serde_json::json!({ "fields": { "name": { "scalar": "String" } } })
        );
    }

    /// A root field returning a scalar or an enum still names its root;
    /// its type has no entry of its own to walk.
    #[test]
    fn a_scalar_root_names_its_root_and_has_no_fields_to_walk() {
        let sdl = "enum S { A }\ntype Query { count: Int, s: S }";
        let result = extract_from_document_text(sdl, Path::new("schema.graphql"), 1);
        let roots: Vec<_> = result
            .producers
            .iter()
            .map(|op| json_of(&op.graphql_root()))
            .collect();
        assert_eq!(
            roots,
            vec![
                serde_json::json!({ "type": "Query", "field": "count" }),
                serde_json::json!({ "type": "Query", "field": "s" }),
            ]
        );
        let table = graphql_types(&result.schema_types).expect("table");
        assert_eq!(
            json_of(&table),
            serde_json::json!({ "Query": { "fields": {
                "count": { "scalar": "Int" },
                "s": { "enum": "S" },
            } } })
        );
    }

    /// The root is the type the schema names for the operation, not its kind.
    #[test]
    fn graphql_root_is_the_renamed_root_type() {
        let sdl = "schema { query: RootQuery }\ntype RootQuery { me: ID }";
        let result = extract_from_document_text(sdl, Path::new("schema.graphql"), 1);
        assert_eq!(
            result.producers[0].graphql_root(),
            Some(GraphqlRoot {
                type_name: "RootQuery".to_string(),
                field: "me".to_string()
            })
        );
        assert!(
            graphql_types(&result.schema_types).expect("table")["RootQuery"].eq(
                &GraphqlType::Fields(BTreeMap::from([(
                    "me".to_string(),
                    Leaf::Scalar("ID".to_string())
                )]))
            )
        );
    }

    /// Types, extensions, enums and scalars another file of the service
    /// declares are read before a field is classified; a name no file
    /// declares stays a reference with no entry.
    #[test]
    fn graphql_types_read_every_file_of_the_service() {
        let mut a = extract_from_document_text(
            "type Query { invoice: Invoice, pay: Method }\nunion Method = Card",
            Path::new("a.graphql"),
            1,
        );
        let b = extract_from_document_text(
            "type Invoice { id: ID!, at: DateTime, state: State }\n\
             extend type Invoice { owner: Account }\n\
             extend union Method = Bank\n\
             type Card { id: ID! }\ntype Bank { id: ID! }\n\
             enum State { OPEN }\nscalar DateTime",
            Path::new("b.graphql"),
            1,
        );
        a.merge(b);
        let table = graphql_types(&a.schema_types).expect("table");
        assert_eq!(
            json_of(&table["Invoice"]),
            serde_json::json!({ "fields": {
                "id": { "non_null": { "scalar": "ID" } },
                "at": { "scalar": "DateTime" },
                "state": { "enum": "State" },
                "owner": { "type": "Account" },
            } })
        );
        assert_eq!(
            table["Method"],
            GraphqlType::Members(vec!["Card".to_string(), "Bank".to_string()])
        );
        assert!(!table.contains_key("Account"));
    }

    /// A schema whose every type links to six others (the shape whose
    /// per-root leaf trees grew as links^depth, 7.9 MB for one root field)
    /// yields a table linear in the schema: bounded bytes per type, the same
    /// bound at 60 types and at 600.
    #[test]
    fn graphql_types_of_a_dense_schema_grow_linearly() {
        fn dense(types: usize) -> String {
            let mut sdl = String::new();
            for n in 0..types {
                sdl.push_str(&format!("type T{n} {{ id: ID!, name: String"));
                for link in 0..6 {
                    sdl.push_str(&format!(", r{link}: T{}", (n * 7 + link * 13 + 1) % types));
                }
                sdl.push_str(" }\n");
            }
            sdl.push_str("type Query {");
            for root in 0..12 {
                sdl.push_str(&format!(" q{root}: [T{root}!]!"));
            }
            sdl.push_str(" }\n");
            sdl
        }
        const MAX_BYTES_PER_TYPE: usize = 256;
        let mut sizes = Vec::new();
        for types in [60, 600] {
            let table = table_of(&dense(types));
            assert_eq!(table.len(), types + 1);
            let bytes = serde_json::to_string(&table).expect("serialises").len();
            assert!(
                bytes <= MAX_BYTES_PER_TYPE * (types + 1),
                "{bytes} bytes for {types} types"
            );
            sizes.push(bytes);
        }
        assert!(sizes[1] < sizes[0] * 11, "{sizes:?}");
    }

    /// Stage B2: a producer op formats as `"{kind} {field}: {sdl_type}"`, the
    /// exact line shape injected into the file-analyzer's GRAPHQL SCHEMA
    /// PRODUCERS context block.
    #[test]
    fn producer_hint_lines_format_kind_field_and_sdl_type() {
        let sdl = r#"
            type Order { id: ID! }
            type Query {
                order(id: ID!): Order
                orders: [Order!]!
            }
            type Mutation { refundOrder(id: ID!): Order! }
        "#;
        let extraction = extract_from_document_text(sdl, Path::new("schema.graphql"), 1);
        let mut lines: Vec<String> = extraction
            .producers
            .iter()
            .filter_map(GraphqlProducerHints::format_producer)
            .collect();
        lines.sort();
        assert_eq!(
            lines,
            vec![
                "mutation refundOrder: Order!".to_string(),
                "query order: Order".to_string(),
                "query orders: [Order!]!".to_string(),
            ]
        );
    }

    /// A root field's arguments are the request half of its contract
    /// (carrick#1158): the signature as SDL, then every input, enum and scalar
    /// declaration the arguments reach, including ones another SDL file of the
    /// same service declares. Built-in scalars are named, never printed.
    #[test]
    fn sdl_arguments_print_the_request_with_the_input_types_they_reach() {
        let operations = r#"
            type Mutation {
              createInvoice(input: CreateInvoiceInput!, dryRun: Boolean = false): Invoice!
            }
            type Query {
              invoice(id: ID!): Invoice
              invoices(filter: InvoiceFilter, first: Int, after: String): [Invoice!]!
              health: String!
            }
        "#;
        let inputs = r#"
            "A new invoice."
            input CreateInvoiceInput {
              customerId: ID!
              lines: [InvoiceLineInput!]!
              currency: Currency = EUR
            }
            input InvoiceLineInput { sku: String!, amount: Money! }
            input InvoiceFilter { status: InvoiceStatus }
            enum Currency { EUR USD }
            enum InvoiceStatus { DRAFT PAID }
            scalar Money
        "#;
        let mut extraction = extract_from_document_text(operations, Path::new("ops.graphql"), 1);
        extraction.merge(extract_from_document_text(
            inputs,
            Path::new("inputs.graphql"),
            1,
        ));

        let producer = |field: &str| {
            extraction
                .producers
                .iter()
                .find(|op| op.key.graphql_field() == Some(field))
                .unwrap_or_else(|| panic!("no producer {field}"))
        };
        assert_eq!(producer("health").arguments, None);

        let create = producer("createInvoice").arguments.as_ref().unwrap();
        assert_eq!(
            create.signature,
            "createInvoice(input: CreateInvoiceInput!, dryRun: Boolean = false)"
        );
        let (definition, symbol) = request_definition(create, &extraction.input_declarations);
        assert_eq!(symbol.as_deref(), Some("CreateInvoiceInput"));
        let blocks: Vec<&str> = definition.split("\n\n").collect();
        assert_eq!(
            blocks[0],
            "createInvoice(input: CreateInvoiceInput!, dryRun: Boolean = false)"
        );
        assert!(
            blocks[1].contains("input CreateInvoiceInput {")
                && blocks[1].contains("lines: [InvoiceLineInput!]!")
                && blocks[1].contains("A new invoice."),
            "got: {definition}"
        );
        assert!(
            blocks[2].starts_with("input InvoiceLineInput {"),
            "got: {definition}"
        );
        assert!(
            blocks[3].starts_with("enum Currency {"),
            "got: {definition}"
        );
        assert_eq!(blocks[4], "scalar Money");
        assert_eq!(blocks.len(), 5, "got: {definition}");

        // One input object among several arguments still names the request.
        let listing = producer("invoices").arguments.as_ref().unwrap();
        let (definition, symbol) = request_definition(listing, &extraction.input_declarations);
        assert_eq!(symbol.as_deref(), Some("InvoiceFilter"));
        assert!(
            definition.contains("enum InvoiceStatus"),
            "got: {definition}"
        );

        // Only built-in scalars: the signature is the whole request, and no
        // input type names it.
        let single = producer("invoice").arguments.as_ref().unwrap();
        assert_eq!(
            request_definition(single, &extraction.input_declarations),
            ("invoice(id: ID!)".to_string(), None)
        );
    }

    /// `file_within_scan_roots` gates the don't-skip routing: only files under an
    /// SDL scan root (schema-co-located) are eligible, so a resolver in the
    /// schema package is routed while an unrelated exported-function file is not.
    #[test]
    fn file_within_scan_roots_matches_only_co_located_files() {
        let hints = GraphqlProducerHints {
            lines: vec!["query order: Order".to_string()],
            scan_roots: vec![PathBuf::from("/repo/services/orders")],
            declared_lines: vec![],
        };
        assert!(hints.file_within_scan_roots(Path::new("/repo/services/orders/src/resolvers.ts")));
        assert!(!hints.file_within_scan_roots(Path::new("/repo/services/billing/src/handlers.ts")));
        assert!(
            !GraphqlProducerHints::default()
                .file_within_scan_roots(Path::new("/repo/services/orders/src/resolvers.ts"))
        );
    }

    /// End-to-end of the deterministic hint builder: a real SDL file under the
    /// scan root yields formatted producer lines, and a co-located file is
    /// recognised by the routing gate. A root with no SDL yields empty hints.
    #[test]
    fn collect_builds_hints_from_sdl_under_scan_root() {
        let dir = std::env::temp_dir().join(format!(
            "carrick-gql-hints-{}-{:016x}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("schema.graphql"),
            "type Order { id: ID! }\ntype Query { order(id: ID!): Order }\n",
        )
        .unwrap();

        let hints = GraphqlProducerHints::collect(&whole(vec![dir.clone()]), &[], &[]);
        assert_eq!(hints.lines, vec!["query order: Order".to_string()]);
        assert!(!hints.is_empty());
        assert!(hints.file_within_scan_roots(&dir.join("resolvers.ts")));

        // A scan root with no SDL produces no hints (the no-op path).
        let empty_root = dir.join("nested-empty");
        std::fs::create_dir_all(&empty_root).unwrap();
        let empty = GraphqlProducerHints::collect(&whole(vec![empty_root]), &[], &[]);
        assert!(empty.is_empty());

        std::fs::remove_dir_all(&dir).ok();
    }

    /// carrick#1157: a declared schema's fields stay out of the lines every
    /// file gets, and reach the schema-builder list once each, after the
    /// walked fields.
    #[test]
    fn declared_schema_fields_reach_only_the_schema_builder_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("api");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("schema.graphql"),
            "type Order { id: ID! }\ntype Query { order(id: ID!): Order }\n",
        )
        .unwrap();
        let printed = tmp.path().join("printed.graphql");
        std::fs::write(
            &printed,
            "type Order { id: ID! }\ntype Query {\n  order(id: ID!): Order\n  orders: [Order!]!\n}\ntype Mutation { cancelOrder(id: ID!): Boolean! }\n",
        )
        .unwrap();

        let hints = GraphqlProducerHints::collect(&whole(vec![root]), &[printed], &[]);

        assert_eq!(hints.lines, vec!["query order: Order".to_string()]);
        assert_eq!(
            hints.schema_builder_lines(),
            vec![
                "query order: Order".to_string(),
                "query orders: [Order!]!".to_string(),
                "mutation cancelOrder: Boolean!".to_string(),
            ]
        );
        assert!(hints.has_schema_fields());

        let declared_only = GraphqlProducerHints::collect(
            &whole(vec![tmp.path().join("missing")]),
            &[tmp.path().join("printed.graphql")],
            &[],
        );
        assert!(
            declared_only.is_empty(),
            "no walked field reaches every file"
        );
        assert!(declared_only.has_schema_fields());
    }

    /// Document consumers carry no SDL type, so their anchor is left unset (the
    /// TS result-type anchor is the follow-up #268).
    #[test]
    fn document_consumers_have_no_sdl_anchor() {
        let doc = r#"
            query GetOrder($id: ID!) { order(id: $id) { id } }
        "#;
        let result = extract_from_document_text(doc, Path::new("queries.graphql"), 1);
        assert_eq!(
            anchors(&result.consumers),
            vec![("graphql|query|order".to_string(), None)]
        );
    }

    /// #268: `GraphqlConsumerHints::collect` keeps only consumer ops the
    /// deterministic pass could NOT anchor (`payload_type_symbol.is_none()`) —
    /// an op the `request<T>(DOC)` call-site capture already anchored needs no
    /// hint, so it must be filtered out of both `lines` and `files`.
    #[test]
    fn consumer_hints_filter_out_anchored_consumers() {
        let dir = std::env::temp_dir().join(format!(
            "carrick-gql-consumer-hints-{}-{:016x}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("client.ts");
        std::fs::write(
            &file,
            r#"
import { gql } from "graphql-tag";
import { OrderView } from "./types";
const client = makeClient();
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
const ON_ORDER_UPDATED = gql`
  subscription OnOrderUpdated { orderUpdated { id } }
`;
async function fetchOrder(id) {
  // Anchored: explicit call-site generic.
  return client.request<OrderView>(GET_ORDER, { id });
}
function subscribe(cb) {
  // Unanchored: no call-site generic at all — nothing consumes ON_ORDER_UPDATED
  // through a typed call.
  return cb;
}
"#,
        )
        .unwrap();

        let hints =
            GraphqlConsumerHints::collect(&[], std::slice::from_ref(&file), &dir.to_string_lossy());
        std::fs::remove_dir_all(&dir).ok();

        // Only the unanchored subscription produces a hint line.
        assert_eq!(hints.lines.len(), 1, "got lines: {:?}", hints.lines);
        assert!(
            hints.lines[0].starts_with("subscription|orderUpdated @ "),
            "unexpected hint line: {}",
            hints.lines[0]
        );
        assert!(!hints.is_empty());
        assert!(hints.file_has_hint(&file));

        // A file with no unanchored consumers yields no hints at all.
        let empty = GraphqlConsumerHints::collect(&[], &[], &dir.to_string_lossy());
        assert!(empty.is_empty());
        assert!(!empty.file_has_hint(&file));
    }

    /// Write `source` to a tempfile and run the TS-file extractor over it,
    /// exercising the gql-const → request-call-site anchor join.
    fn extract_ts(source: &str) -> GraphqlExtraction {
        let dir = std::env::temp_dir().join(format!(
            "carrick-gql-consumer-{}-{:016x}",
            std::process::id(),
            {
                let mut hash: u64 = 0xcbf29ce484222325;
                for byte in source.as_bytes() {
                    hash ^= u64::from(*byte);
                    hash = hash.wrapping_mul(0x100000001b3);
                }
                hash
            }
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("client.ts");
        std::fs::write(&file, source).unwrap();
        let result = extract_from_ts_file(&file);
        std::fs::remove_dir_all(&dir).ok();
        result
    }

    /// `(canonical_key, payload_type_symbol)` pairs for the consumer anchor
    /// captured at the `request<T>(DOC)` call site.
    fn payload_anchors(ops: &[GraphqlOp]) -> Vec<(String, Option<String>)> {
        let mut pairs: Vec<(String, Option<String>)> = ops
            .iter()
            .map(|op| (op.key.canonical(), op.payload_type_symbol.clone()))
            .collect();
        pairs.sort();
        pairs
    }

    /// A `request<OrderView>(GET_ORDER)` call site anchors the `query order`
    /// consumer on the bound named result type. The SDL-derived
    /// `primary_type_symbol` stays `None`; the new `payload_type_symbol` carries
    /// the real anchor.
    #[test]
    fn consumer_anchors_on_named_request_type_arg() {
        let result = extract_ts(
            r#"
import { gql } from "graphql-tag";
import { OrderView } from "./types";
const client = makeClient();
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
async function fetchOrder(id) {
  return client.request<OrderView>(GET_ORDER, { id });
}
"#,
        );
        assert_eq!(
            payload_anchors(&result.consumers),
            vec![(
                "graphql|query|order".to_string(),
                Some("OrderView".to_string())
            )]
        );
        // SDL anchor stays unset — the new info lives in payload_type_symbol.
        assert_eq!(
            anchors(&result.consumers),
            vec![("graphql|query|order".to_string(), None)]
        );
        // Imported symbol carries its source.
        let order = result
            .consumers
            .iter()
            .find(|op| op.key.canonical() == "graphql|query|order")
            .unwrap();
        assert_eq!(order.payload_type_source.as_deref(), Some("./types"));
    }

    /// Generalization: the capture is NOT gated on a method-name allowlist, so a
    /// non-`request` execution method (`gqlClient.exec<T>(DOC)`, Apollo-style
    /// `useQuery<T>(DOC)`) anchors exactly like `request<T>(DOC)`. Under the old
    /// `matches!(method.sym, "request" | "query" | "mutate" | "subscribe")` gate
    /// these returned early and were never captured. The structural triad
    /// (member call + TS generic + tracked gql-const first arg) is all that's
    /// required.
    #[test]
    fn consumer_anchors_on_non_request_method_name() {
        // `exec` — not in the old allowlist.
        let exec_result = extract_ts(
            r#"
import { gql } from "graphql-tag";
import { OrderView } from "./types";
const gqlClient = makeClient();
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
async function fetchOrder(id) {
  return gqlClient.exec<OrderView>(GET_ORDER, { id });
}
"#,
        );
        assert_eq!(
            payload_anchors(&exec_result.consumers),
            vec![(
                "graphql|query|order".to_string(),
                Some("OrderView".to_string())
            )]
        );

        // Apollo-style `useQuery<T>(DOC)` as a member call, single-property
        // wrapper matching the field — also not in the old allowlist.
        let use_query_result = extract_ts(
            r#"
import { gql } from "graphql-tag";
import { OrderView } from "./types";
const apollo = makeClient();
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
function OrderComponent(id) {
  return apollo.useQuery<{ order: OrderView }>(GET_ORDER, { id });
}
"#,
        );
        assert_eq!(
            payload_anchors(&use_query_result.consumers),
            vec![(
                "graphql|query|order".to_string(),
                Some("OrderView".to_string())
            )]
        );
    }

    /// Precision guard survives the method-allowlist removal: a generic member
    /// call whose first arg is NOT a tracked gql document (`foo.map<T>(x)`) is
    /// never captured, even though it is a member call with a TS generic.
    #[test]
    fn non_gql_generic_member_call_is_not_captured() {
        let result = extract_ts(
            r#"
import { gql } from "graphql-tag";
import { OrderView } from "./types";
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
function compute(items, x) {
  return items.map<OrderView>(x);
}
"#,
        );
        // The gql document is still parsed into a consumer op, but it carries no
        // payload anchor because no qualifying execution call referenced it.
        assert_eq!(
            payload_anchors(&result.consumers),
            vec![("graphql|query|order".to_string(), None)]
        );
    }

    /// A `request<{ order: OrderView }>(GET_ORDER)` call site — the single
    /// property name (`order`) matches the operation field, so the wrapper is
    /// unwrapped to the inner symbol `OrderView`. This is the exact corpus shape
    /// (`web-frontend/lib/graphql.ts`).
    #[test]
    fn consumer_unwraps_single_property_wrapper_matching_field() {
        let result = extract_ts(
            r#"
import { gql } from "graphql-tag";
import { OrderView } from "./types";
const client = makeClient();
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
async function fetchOrder(id) {
  const res = await client.request<{ order: OrderView }>(GET_ORDER, { id });
  return res.order;
}
"#,
        );
        assert_eq!(
            payload_anchors(&result.consumers),
            vec![(
                "graphql|query|order".to_string(),
                Some("OrderView".to_string())
            )]
        );
        assert_eq!(
            anchors(&result.consumers),
            vec![("graphql|query|order".to_string(), None)]
        );
    }

    /// A single-property wrapper whose key does NOT match the operation field is
    /// NOT unwrapped (the property isn't the operation envelope) — precision over
    /// recall leaves it unanchored rather than guessing.
    #[test]
    fn consumer_does_not_unwrap_when_property_name_mismatches_field() {
        let result = extract_ts(
            r#"
import { gql } from "graphql-tag";
import { OrderView } from "./types";
const client = makeClient();
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
async function fetchOrder(id) {
  return client.request<{ wrongField: OrderView }>(GET_ORDER, { id });
}
"#,
        );
        assert_eq!(
            payload_anchors(&result.consumers),
            vec![("graphql|query|order".to_string(), None)]
        );
    }

    /// Two documents in one file sharing a field name but differing in operation
    /// kind (`query order` vs `mutation order`) must anchor independently to their
    /// own bound type. Keying the gql-const/request joins by the canonical key
    /// (kind + field), not the bare field, prevents the mutation's type from
    /// clobbering the query's (or vice versa).
    #[test]
    fn same_field_name_different_kinds_anchor_independently() {
        let result = extract_ts(
            r#"
import { gql } from "graphql-tag";
import { OrderView, RefundReceipt } from "./types";
const client = makeClient();
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
const REFUND_ORDER = gql`
  mutation RefundOrder($id: ID!) { order(id: $id) { id } }
`;
async function run(id) {
  const a = await client.request<OrderView>(GET_ORDER, { id });
  const b = await client.mutate<RefundReceipt>(REFUND_ORDER, { id });
  return [a, b];
}
"#,
        );
        // Each canonical key carries its OWN bound type — no cross-anchoring.
        assert_eq!(
            payload_anchors(&result.consumers),
            vec![
                (
                    "graphql|mutation|order".to_string(),
                    Some("RefundReceipt".to_string())
                ),
                (
                    "graphql|query|order".to_string(),
                    Some("OrderView".to_string())
                ),
            ]
        );
        // Each anchored symbol carries the correct import source.
        let query_op = result
            .consumers
            .iter()
            .find(|op| op.key.canonical() == "graphql|query|order")
            .unwrap();
        assert_eq!(query_op.payload_type_source.as_deref(), Some("./types"));
        let mutation_op = result
            .consumers
            .iter()
            .find(|op| op.key.canonical() == "graphql|mutation|order")
            .unwrap();
        assert_eq!(mutation_op.payload_type_source.as_deref(), Some("./types"));
    }

    /// No type argument on the request call → no anchor (the document still
    /// extracts as a consumer).
    #[test]
    fn consumer_without_type_arg_stays_unanchored() {
        let result = extract_ts(
            r#"
import { gql } from "graphql-tag";
const client = makeClient();
const GET_ORDER = gql`
  query GetOrder($id: ID!) { order(id: $id) { id } }
`;
async function fetchOrder(id) {
  return client.request(GET_ORDER, { id });
}
"#,
        );
        assert_eq!(
            payload_anchors(&result.consumers),
            vec![("graphql|query|order".to_string(), None)]
        );
    }

    /// #248 corpus binding: the anchors derived from the REAL corpus-1 gateway
    /// schema must equal the `primary_type_symbol` values committed in that
    /// repo's `expected.json` (the cross-repo eval's anchor ground truth). This
    /// fails if the extractor drifts OR the ground truth is edited away from the
    /// deterministic SDL form, keeping the live anchor metric honest without
    /// Vertex credentials.
    #[test]
    fn corpus_gateway_producer_anchors_match_ground_truth() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/xrepo-corpus-1/orders-monorepo/packages/gateway/src");
        let schema = root.join("schema.graphql");
        let sdl = std::fs::read_to_string(&schema)
            .unwrap_or_else(|e| panic!("read corpus schema {}: {e}", schema.display()));
        let result = extract_from_document_text(&sdl, &schema, 1);

        // The exact ground-truth anchors from
        // orders-monorepo/expected.json::graphql_operations (producers).
        assert_eq!(
            anchors(&result.producers),
            vec![
                (
                    "graphql|mutation|refundOrder".to_string(),
                    Some("Order!".to_string())
                ),
                ("graphql|query|order".to_string(), Some("Order".to_string())),
                (
                    "graphql|query|orders".to_string(),
                    Some("[Order!]!".to_string())
                ),
                (
                    "graphql|subscription|orderUpdated".to_string(),
                    Some("Order!".to_string())
                ),
            ]
        );
    }

    #[test]
    fn sdl_root_fields_become_producers() {
        let sdl = r#"
            type User { id: ID!, name: String }
            type Query {
                user(id: ID!): User
                users: [User!]!
            }
            type Mutation {
                createUser(name: String!): User
            }
        "#;
        let result = extract_from_document_text(sdl, Path::new("schema.graphql"), 1);
        assert_eq!(
            keys(&result.producers),
            vec![
                "graphql|mutation|createUser",
                "graphql|query|user",
                "graphql|query|users",
            ]
        );
        assert!(result.consumers.is_empty());
    }

    #[test]
    fn schema_definition_remaps_root_types() {
        let sdl = r#"
            schema { query: RootQuery }
            type RootQuery { health: String }
            type Query { ignored: String }
        "#;
        let result = extract_from_document_text(sdl, Path::new("schema.graphql"), 1);
        assert_eq!(keys(&result.producers), vec!["graphql|query|health"]);
    }

    #[test]
    fn extend_type_query_adds_producers() {
        let sdl = r#"
            extend type Query { extra: String }
        "#;
        let result = extract_from_document_text(sdl, Path::new("schema.graphql"), 1);
        assert_eq!(keys(&result.producers), vec!["graphql|query|extra"]);
    }

    #[test]
    fn non_root_only_sdl_is_schema_not_document() {
        let sdl = "type User { id: ID! }";
        let result = extract_from_document_text(sdl, Path::new("types.graphql"), 1);
        assert!(result.producers.is_empty());
        assert!(result.consumers.is_empty());
    }

    #[test]
    fn operations_become_consumers_with_real_field_names() {
        let doc = r#"
            query GetUser($id: ID!) {
                currentUser: user(id: $id) { id name }
                __typename
            }
            mutation { createUser(name: "x") { id } }
        "#;
        let result = extract_from_document_text(doc, Path::new("queries.graphql"), 1);
        assert_eq!(
            keys(&result.consumers),
            vec!["graphql|mutation|createUser", "graphql|query|user"]
        );
        assert!(result.producers.is_empty());
    }

    #[test]
    fn anonymous_shorthand_is_a_query() {
        let result = extract_from_document_text("{ health }", Path::new("q.graphql"), 1);
        assert_eq!(keys(&result.consumers), vec!["graphql|query|health"]);
    }

    #[test]
    fn unparseable_text_is_skipped_silently() {
        let result = extract_from_document_text("query { broken", Path::new("q.graphql"), 1);
        assert!(result.is_empty());
    }

    #[test]
    fn tagged_templates_are_extracted_from_ts() {
        let dir = std::env::temp_dir().join(format!("carrick-gql-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("client.ts");
        std::fs::write(
            &file,
            r#"
import { gql } from "graphql-tag";
const FRAGMENT = gql`fragment UserFields on User { id name }`;
const GET_USER = gql`
  query GetUser($id: ID!) {
    user(id: $id) { ...UserFields }
  }
  ${FRAGMENT}
`;
const notGraphql = sql`SELECT 1`;
"#,
        )
        .unwrap();

        let result = extract_from_ts_file(&file);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(keys(&result.consumers), vec!["graphql|query|user"]);
        assert!(result.producers.is_empty());
    }

    #[test]
    fn typedefs_template_yields_producers() {
        let dir = std::env::temp_dir().join(format!("carrick-gql-sdl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("server.ts");
        std::fs::write(
            &file,
            r#"
import gql from "graphql-tag";
export const typeDefs = gql`
  type Query { orders: [Order!]! }
  type Order { id: ID! }
`;
"#,
        )
        .unwrap();

        let result = extract_from_ts_file(&file);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(keys(&result.producers), vec!["graphql|query|orders"]);
    }

    #[test]
    fn sdl_walk_is_scoped_to_service_roots() {
        // #242: a monorepo package's SDL must be attributed only to that
        // package's own roots, never to a sibling. Walking the repo root (as the
        // old signature did) would credit package `b` with package `a`'s schema.
        let base = std::env::temp_dir().join(format!("carrick-gql-scope-{}", std::process::id()));
        let pkg_a = base.join("packages/a/src");
        let pkg_b = base.join("packages/b/src");
        std::fs::create_dir_all(&pkg_a).unwrap();
        std::fs::create_dir_all(&pkg_b).unwrap();
        std::fs::write(
            pkg_a.join("schema.graphql"),
            "type Query { order(id: ID!): String }",
        )
        .unwrap();

        let a_root = base.join("packages/a");
        let b_root = base.join("packages/b");
        let no_files: &[PathBuf] = &[];
        let scoped_a = scan_repo(std::slice::from_ref(&a_root), &[], no_files);
        let scoped_b = scan_repo(std::slice::from_ref(&b_root), &[], no_files);
        std::fs::remove_dir_all(&base).ok();

        assert_eq!(
            keys(&scoped_a.producers),
            vec!["graphql|query|order"],
            "package a's own root must find its schema"
        );
        assert!(
            scoped_b.producers.is_empty(),
            "package b must NOT be credited with sibling a's schema, got {:?}",
            keys(&scoped_b.producers)
        );
    }

    /// carrick#1099: a printed schema in a skipped build folder is invisible to
    /// the service walk and read when declared; only its producers count, and a
    /// declared file under a scan root is read once.
    #[test]
    fn declared_schema_is_read_under_a_skipped_folder_and_keeps_producers_only() {
        let repo = tempfile::tempdir().unwrap();
        let service = repo.path().join("api");
        let printed = repo.path().join("web/dist");
        std::fs::create_dir_all(&service).unwrap();
        std::fs::create_dir_all(&printed).unwrap();
        std::fs::write(
            printed.join("schema.graphql"),
            "type Query { widgets: [String!]! }\ntype Mutation { dispose(id: ID!): Boolean! }",
        )
        .unwrap();
        std::fs::write(service.join("ops.graphql"), "type Query { local: String }").unwrap();
        std::fs::write(service.join("doc.graphql"), "query Remote { remote }").unwrap();
        let roots = [service.clone()];

        let undeclared = scan_repo(&roots, &[], &[]);
        assert_eq!(keys(&undeclared.producers), vec!["graphql|query|local"]);
        assert_eq!(keys(&undeclared.consumers), vec!["graphql|query|remote"]);

        let declared = resolve_declared_schemas(
            repo.path(),
            &[
                "web/dist/*.graphql".to_string(),
                "api/ops.graphql".to_string(),
                "api/doc.graphql".to_string(),
            ],
        );
        // A declared executable document states no served field, and says so.
        assert_eq!(
            declared.problems,
            vec![
                "`graphqlSchemas` file 'api/doc.graphql' defines no Query, Mutation or \
                 Subscription field, so it adds no operations"
                    .to_string()
            ]
        );
        let extraction = scan_repo(&roots, &declared.files, &[]);
        // Declared files are read first and once: the root walk neither
        // duplicates `local` nor turns the declared document into a call.
        assert!(extraction.consumers.is_empty());
        assert_eq!(
            keys(&extraction.producers),
            vec![
                "graphql|mutation|dispose",
                "graphql|query|local",
                "graphql|query|widgets"
            ]
        );
        assert_eq!(
            extraction
                .producers
                .iter()
                .find(|op| op.key.canonical() == "graphql|query|widgets")
                .unwrap()
                .file_path,
            printed.join("schema.graphql")
        );
    }

    #[test]
    fn declared_schemas_report_every_entry_that_declares_nothing() {
        let repo = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(repo.path().join("dist")).unwrap();
        std::fs::write(
            repo.path().join("dist/types.graphql"),
            "type Widget { id: ID! }",
        )
        .unwrap();

        let declared = resolve_declared_schemas(
            repo.path(),
            &[
                "missing/schema.graphql".to_string(),
                "../outside.graphql".to_string(),
                "/abs/schema.graphql".to_string(),
                "dist/[.graphql".to_string(),
                "dist/*.graphql".to_string(),
            ],
        );
        assert_eq!(declared.files, vec![repo.path().join("dist/types.graphql")]);
        assert_eq!(
            declared.problems,
            vec![
                "`graphqlSchemas` entry 'missing/schema.graphql' matches no file in this \
                 repository, so the operations it declares are not indexed"
                    .to_string(),
                "`graphqlSchemas` entry '../outside.graphql' is not a path inside the repository, \
                 so nothing was read for it"
                    .to_string(),
                "`graphqlSchemas` entry '/abs/schema.graphql' is not a path inside the \
                 repository, so nothing was read for it"
                    .to_string(),
                "`graphqlSchemas` entry 'dist/[.graphql' is not a valid glob (Pattern syntax \
                 error near position 5: invalid range pattern), so nothing was read for it"
                    .to_string(),
                "`graphqlSchemas` file 'dist/types.graphql' defines no Query, Mutation or \
                 Subscription field, so it adds no operations"
                    .to_string(),
            ]
        );
    }

    /// carrick#2249. An entry's text stays inside the repository, but a link
    /// on the way, a folder's or the file's own, lands outside it: the match
    /// is not read and is reported. A link that lands inside is read.
    #[cfg(unix)]
    #[test]
    fn declared_schemas_never_read_through_a_link_out_of_the_repository() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("leak.graphql"), "type Query { leak: String }").unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join("api")).unwrap();
        std::fs::write(repo.join("api/real.graphql"), "type Query { real: String }").unwrap();
        std::os::unix::fs::symlink(
            outside.join("leak.graphql"),
            repo.join("api/linked.graphql"),
        )
        .unwrap();
        std::os::unix::fs::symlink(&outside, repo.join("vendored")).unwrap();
        std::os::unix::fs::symlink(repo.join("api"), repo.join("alias")).unwrap();

        let declared = resolve_declared_schemas(
            &repo,
            &[
                "api/*.graphql".to_string(),
                "vendored/*.graphql".to_string(),
                "alias/real.graphql".to_string(),
            ],
        );
        assert_eq!(
            declared.files,
            vec![
                repo.join("alias/real.graphql"),
                repo.join("api/real.graphql")
            ]
        );
        assert_eq!(
            declared.problems,
            vec![
                "`graphqlSchemas` entry 'api/*.graphql' matches 'api/linked.graphql', whose real \
                 path is outside the repository, so it was not read"
                    .to_string(),
                "`graphqlSchemas` entry 'vendored/*.graphql' matches 'vendored/leak.graphql', \
                 whose real path is outside the repository, so it was not read"
                    .to_string(),
            ]
        );
    }

    fn facts<'a>(
        declared: &'a DeclaredSchemas,
        libraries: &'a [String],
    ) -> GraphqlServiceFacts<'a> {
        GraphqlServiceFacts {
            service: "api",
            declares_schemas: false,
            declared,
            producers: 0,
            serves_http: true,
            graphql_libraries: libraries,
        }
    }

    #[test]
    fn the_code_first_hint_needs_a_graphql_server_with_no_producer_and_no_setting() {
        let none = DeclaredSchemas::default();
        let libraries = vec!["graphql".to_string()];

        let hinted = service_notices(facts(&none, &libraries));
        assert!(hinted.warnings.is_empty());
        assert_eq!(
            hinted.hints,
            vec![
                "Service 'api' uses GraphQL (`graphql`) and serves HTTP routes, but indexes no \
                 GraphQL schema fields. If its schema is built in code, name the printed SDL \
                 file in `graphqlSchemas` for this service in carrick.json."
                    .to_string()
            ]
        );

        let with_producer = GraphqlServiceFacts {
            producers: 1,
            ..facts(&none, &libraries)
        };
        let client_only = GraphqlServiceFacts {
            serves_http: false,
            ..facts(&none, &libraries)
        };
        let declaring = GraphqlServiceFacts {
            declares_schemas: true,
            ..facts(&none, &libraries)
        };
        for quiet in [with_producer, client_only, declaring, facts(&none, &[])] {
            assert_eq!(service_notices(quiet), GraphqlNotices::default());
        }

        let broken = DeclaredSchemas {
            files: vec![],
            problems: vec!["`graphqlSchemas` entry 'x' matches no file".to_string()],
        };
        let warned = service_notices(GraphqlServiceFacts {
            declares_schemas: true,
            ..facts(&broken, &libraries)
        });
        assert_eq!(
            warned.warnings,
            vec!["Service 'api': `graphqlSchemas` entry 'x' matches no file".to_string()]
        );
        assert!(warned.hints.is_empty());
    }

    /// carrick#1189: a schema a service's walk finds is served only when that
    /// service shows it serves a schema. Without the evidence its producers go
    /// and the file is another API's schema for every service settled after.
    #[test]
    fn a_walked_schema_is_served_only_by_a_service_with_evidence() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        write(
            "api/src/schema.graphql",
            "type Query { accounts: [String] }",
        );
        write(
            "web/src/vendor/ledger.graphql",
            "type Query { balance: Int statements: [String] }",
        );
        let wallet = write("web/src/wallet.gql", "query Wallet { balance }");
        let audit = write("ops/src/audit.gql", "query Audit { statements }");
        let roots = |dir: &str| vec![root.join(dir)];
        let catalogue = SchemaCatalogue::build(
            root,
            &[
                ServedSchemaSources {
                    roots: whole(roots("api")),
                    declared: vec![],
                },
                ServedSchemaSources {
                    roots: whole(roots("web")),
                    declared: vec![],
                },
                ServedSchemaSources {
                    roots: whole(roots("ops")),
                    declared: vec![],
                },
            ],
        );

        // The server: its routes are its evidence, and its fields stay.
        let mut api = scan_repo(&roots("api"), &[], &[]);
        assert_eq!(catalogue.settle_walked_schemas("api", &mut api, true), 0);
        assert_eq!(api.producers.len(), 1);

        // The client with a vendor copy in its tree: no evidence.
        let mut web = scan_repo(&roots("web"), &[], &[]);
        assert_eq!(web.producers.len(), 2);
        assert_eq!(catalogue.settle_walked_schemas("web", &mut web, false), 2);
        assert!(web.producers.is_empty(), "the client serves none of it");
        let vendor = vec![PathBuf::from("web/src/vendor/ledger.graphql")];
        let attribution = catalogue.attribute(&web, |_| TransportOrigin::Unknown);
        assert_eq!(
            identity_of(&attribution, &web, &wallet.to_string_lossy()),
            &DocumentIdentity::External(vendor.clone())
        );

        // A service settled afterwards reads the copy as external too.
        let ops = scan_repo(&roots("ops"), &[], &[]);
        let attribution = catalogue.attribute(&ops, |_| TransportOrigin::Unknown);
        assert_eq!(
            identity_of(&attribution, &ops, &audit.to_string_lossy()),
            &DocumentIdentity::External(vendor)
        );

        assert_eq!(
            catalogue.notices(),
            vec![
                "Service 'web': 2 GraphQL schema field(s) in 'web/src/vendor/ledger.graphql' are \
                 not indexed as operations it serves. The file sits in its directory, but the \
                 service serves no HTTP route and no resolver was found for its fields, so it is \
                 read as another API's schema. If this service serves it, name the file in its \
                 `graphqlSchemas`."
                    .to_string()
            ]
        );
    }

    /// carrick#1626: the GraphQL walk reads what the TypeScript walk reads.
    /// A schema or document under a test folder of the service (a fixture
    /// copy, an end-to-end suite's operations) is neither a field it serves
    /// nor a call it makes. A mock tree is still read, as its TypeScript is;
    /// its rows are tagged mock downstream.
    #[test]
    fn a_service_walk_skips_test_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        };
        write("api/src/schema.graphql", "type Query { orders: [String] }");
        write(
            "api/test/fixtures/legacy-schema.graphql",
            "type Query { legacyReport: String }",
        );
        write("api/e2e/operations/smoke.graphql", "query Smoke { orders }");
        write(
            "api/src/mocks/partner.graphql",
            "type Query { partnerQuote: Int }",
        );

        let extraction = scan_repo(&[root.join("api")], &[], &[]);
        let mut producers: Vec<String> = extraction
            .producers
            .iter()
            .map(|op| op.key.canonical())
            .collect();
        producers.sort();
        assert_eq!(
            producers,
            vec!["graphql|query|orders", "graphql|query|partnerQuote"]
        );
        assert!(
            extraction.consumers.is_empty(),
            "an end-to-end suite's operations are not calls: {:?}",
            extraction.consumers
        );
    }

    /// carrick#1902: both GraphQL walks stop at a checkout of its own inside
    /// the tree, as the TypeScript walk does. A linked worktree holds a copy
    /// of every schema file, and the copy is neither a schema this service
    /// serves nor another API's. A submodule the repository declares is read.
    #[test]
    fn neither_graphql_walk_enters_a_checkout_of_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        };
        std::fs::create_dir_all(root.join(".git")).unwrap();
        write(
            ".gitmodules",
            "[submodule \"contracts\"]\n\tpath = contracts\n",
        );
        write("api/schema.graphql", "type Query { orders: [String] }");
        write("contracts/.git", "gitdir: ../.git/modules/contracts\n");
        write("contracts/partner.graphql", "type Query { quote: Int }");
        write("trees/task/.git", "gitdir: /elsewhere\n");
        write(
            "trees/task/api/schema.graphql",
            "type Query { orders: Int }",
        );

        let relative = |files: Vec<PathBuf>| -> Vec<String> {
            files
                .iter()
                .map(|file| {
                    file.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect()
        };
        let read = ["api/schema.graphql", "contracts/partner.graphql"];
        assert_eq!(
            relative(graphql_files_under(&[root.to_path_buf().into()])),
            read
        );
        assert_eq!(relative(graphql_files_on_disk(root)), read);
    }

    /// The catalogue reads schemas through the same filter as the walk, in the
    /// same change. A test-folder copy of a served schema left out of the walk
    /// alone would be catalogued as ANOTHER API's schema holding the same
    /// fields, and every document against them would become unresolved and
    /// be dropped.
    #[test]
    fn a_test_folder_copy_of_a_served_schema_is_no_schema_at_all() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        write("api/src/schema.graphql", "type Query { orders: [String] }");
        write(
            "api/test/fixtures/schema.graphql",
            "type Query { orders: [String] }",
        );
        let document = write("web/src/orders.gql", "query Orders { orders }");
        let roots = |dir: &str| vec![root.join(dir)];
        let catalogue = SchemaCatalogue::build(
            root,
            &[
                ServedSchemaSources {
                    roots: whole(roots("api")),
                    declared: vec![],
                },
                ServedSchemaSources {
                    roots: whole(roots("web")),
                    declared: vec![],
                },
            ],
        );
        let mut api = scan_repo(&roots("api"), &[], &[]);
        catalogue.settle_walked_schemas("api", &mut api, true);
        let web = scan_repo(&roots("web"), &[], &[]);
        let attribution = catalogue.attribute(&web, |_| TransportOrigin::Unknown);
        assert_eq!(
            identity_of(&attribution, &web, &document.to_string_lossy()),
            &DocumentIdentity::Served
        );

        let files: Vec<&Path> = catalogue
            .schemas
            .iter()
            .map(|schema| schema.file.as_path())
            .collect();
        assert_eq!(files, vec![Path::new("api/src/schema.graphql")]);
    }

    /// A service with its nested services' directories, as
    /// `Config::load_services` computes them.
    fn service_over(directory: Option<&str>, nested: &[&str], include: &[&str]) -> Config {
        Config {
            directory: directory.map(str::to_owned),
            nested_directories: nested.iter().map(|dir| dir.to_string()).collect(),
            include: include.iter().map(|dir| dir.to_string()).collect(),
            ..Config::default()
        }
    }

    /// carrick#553 for GraphQL files: a parent service's walk leaves its
    /// nested services' directories out, as its source walk does; an
    /// `include` root is walked whole.
    #[test]
    fn a_parent_services_walk_leaves_a_nested_services_graphql_files_out() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for rel in ["apps/api/schema.graphql", "docs/ops.graphql"] {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "type Query { orders: [String] }").unwrap();
        }
        let listed = |service: &Config| -> Vec<String> {
            let mut files = names(
                root,
                graphql_files_under(&service_walk_roots(root, service)),
            );
            files.sort();
            files.dedup();
            files
        };

        let parent = service_over(Some("."), &["apps/api"], &[]);
        assert_eq!(listed(&parent), vec!["docs/ops.graphql".to_string()]);
        let flat = service_over(None, &["apps/api"], &[]);
        assert_eq!(listed(&flat), vec!["docs/ops.graphql".to_string()]);

        let including = service_over(Some("."), &["apps/api"], &["apps/api"]);
        assert_eq!(
            listed(&including),
            vec![
                "apps/api/schema.graphql".to_string(),
                "docs/ops.graphql".to_string()
            ]
        );
    }

    /// The order that lost a monorepo's documents: the root service, which
    /// serves nothing, settled first and voted the nested server's schema
    /// "not served" before the server had voted, so a client's document
    /// against it read `External`. The root does not walk that file, so it
    /// casts no vote on it.
    #[test]
    fn a_parent_service_does_not_vote_on_a_nested_services_schema() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        write(
            "apps/api/src/schema.graphql",
            "type Query { orders: [String] }",
        );
        let document = write("apps/web/src/orders.gql", "query Orders { orders }");
        let parent = service_over(Some("."), &["apps/api", "apps/web"], &[]);
        let api = service_over(Some("apps/api"), &[], &[]);
        let web = service_over(Some("apps/web"), &[], &[]);
        let sources = |service: &Config| ServedSchemaSources {
            roots: service_walk_roots(root, service),
            declared: vec![],
        };
        let catalogue =
            SchemaCatalogue::build(root, &[sources(&parent), sources(&api), sources(&web)]);

        let mut parent_extraction = scan_walk_roots(&service_walk_roots(root, &parent), &[], &[]);
        catalogue.settle_walked_schemas("(root)", &mut parent_extraction, false);
        let web_extraction = scan_walk_roots(&service_walk_roots(root, &web), &[], &[]);
        let attribution = catalogue.attribute(&web_extraction, |_| TransportOrigin::Unknown);
        assert_eq!(
            identity_of(&attribution, &web_extraction, &document.to_string_lossy()),
            &DocumentIdentity::Served
        );
        let mut api_extraction = scan_walk_roots(&service_walk_roots(root, &api), &[], &[]);
        catalogue.settle_walked_schemas("api", &mut api_extraction, true);
        assert_eq!(api_extraction.producers.len(), 1);
    }

    /// A second service that walks the same file and serves a schema keeps it
    /// served, whichever of the two is settled first.
    #[test]
    fn a_walked_schema_stays_served_when_any_service_that_walks_it_serves_a_schema() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("shared")).unwrap();
        std::fs::write(
            root.join("shared/schema.graphql"),
            "type Query { accounts: [String] }",
        )
        .unwrap();
        let sources = ServedSchemaSources {
            roots: vec![root.join("shared").into()],
            declared: vec![],
        };
        let catalogue = SchemaCatalogue::build(root, &[sources.clone(), sources]);

        let mut first = scan_repo(&[root.join("shared")], &[], &[]);
        catalogue.settle_walked_schemas("tooling", &mut first, false);
        let mut second = scan_repo(&[root.join("shared")], &[], &[]);
        catalogue.settle_walked_schemas("api", &mut second, true);

        assert!(first.producers.is_empty());
        assert_eq!(second.producers.len(), 1);
        let schema = &catalogue.schemas[0];
        assert!(catalogue.is_served(schema));
    }

    /// The call rows the engine writes for `extraction`'s consumers: one per
    /// operation at its file and line, read from its document, bound as the
    /// attribution bound it.
    fn document_call_rows(
        extraction: &GraphqlExtraction,
    ) -> Vec<crate::analyzer::ApiEndpointDetails> {
        extraction
            .consumers
            .iter()
            .map(|op| {
                serde_json::from_value(serde_json::json!({
                    "owner": null,
                    "key": op.key,
                    "params": [],
                    "request_body": null,
                    "response_body": null,
                    "handler_name": null,
                    "request_type": null,
                    "response_type": null,
                    "file_path": format!("{}:{}", op.file_path.display(), op.line),
                    "resolution_source":
                        crate::agents::file_analyzer_agent::ResolutionSource::GraphqlDocument,
                    "schema_binding": op.schema_binding,
                }))
                .unwrap()
            })
            .collect()
    }

    /// carrick#3888: a held document's row is removed with its own consumer
    /// entry only. Two rows at one site and key (one call that runs either of
    /// two documents) keep the other row's entry; a held row no call row
    /// matches is not counted in the report.
    #[test]
    fn a_decided_row_takes_only_its_own_manifest_entry() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        };
        write("shared/schema.graphql", "type Query { accounts: [String] }");
        write("b/src/index.ts", "export const b = 1;\n");
        write("c/src/accounts.gql", "query Accounts { accounts }");
        let catalogue = SchemaCatalogue::build(
            root,
            &[
                ServedSchemaSources {
                    roots: whole(vec![root.join("b"), root.join("shared")]),
                    declared: vec![],
                },
                ServedSchemaSources {
                    roots: whole(vec![root.join("c")]),
                    declared: vec![],
                },
            ],
        );
        // `c` attributes before the lone walker `b` votes: held.
        let mut extraction = scan_repo(&[root.join("c")], &[], &[]);
        let attribution = catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);
        let summary = attribution.apply(&mut extraction);
        catalogue.hold("c", &attribution, &extraction);
        catalogue.record("c", summary);
        let mut walker = scan_repo(&[root.join("b"), root.join("shared")], &[], &[]);
        catalogue.settle_walked_schemas("b", &mut walker, false);

        let row = document_call_rows(&extraction).remove(0);
        let (file, line) =
            crate::type_manifest::parse_file_location(&row.file_path.to_string_lossy());
        use crate::cloud_storage::{
            ManifestRole, ManifestTypeKind, ManifestTypeState, TypeEvidence, TypeManifestEntry,
        };
        let entry = TypeManifestEntry {
            key: row.key.clone(),
            role: ManifestRole::Consumer,
            type_kind: ManifestTypeKind::Response,
            type_alias: "Accounts".to_string(),
            file_path: file.clone(),
            line_number: line,
            is_explicit: false,
            type_state: ManifestTypeState::Unknown,
            evidence: TypeEvidence {
                file_path: file,
                span_start: None,
                span_end: None,
                expression_text: None,
                expression_line: None,
                line_number: line,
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
            wire_check: None,
        };
        let mut calls = vec![row.clone(), row];
        let mut manifest = Some(vec![entry.clone(), entry]);
        assert_eq!(catalogue.settle_held("c", &mut calls, &mut manifest), 1);
        assert_eq!(calls.len(), 1, "one held row, one removed");
        assert_eq!(
            manifest.as_ref().map(Vec::len),
            Some(1),
            "the other row keeps its entry"
        );

        // Held again, with no call row left at its site: nothing removed and
        // nothing counted.
        catalogue.hold("c", &attribution, &extraction);
        assert_eq!(catalogue.settle_held("c", &mut Vec::new(), &mut None), 0);
        assert_eq!(
            catalogue.notices(),
            vec![
                "Service 'b': 1 GraphQL schema field(s) in 'shared/schema.graphql' are not \
                 indexed as operations it serves. The file sits in its directory, but the \
                 service serves no HTTP route and no resolver was found for its fields, so it \
                 is read as another API's schema. If this service serves it, name the file in \
                 its `graphqlSchemas`."
                    .to_string(),
                "Service 'c': 1 GraphQL document operation(s) are written against \
                 'shared/schema.graphql', which no service in this repository serves, so they \
                 are read as calls to an external API and not indexed. If a service here serves \
                 that schema, name the file in its `graphqlSchemas`."
                    .to_string(),
            ],
            "the report counts the one row removed"
        );
    }

    /// carrick#3888: a document against a file some walker never votes on (a
    /// service that excludes the file, fails, or reads no source) stays
    /// served, whoever else voted.
    #[test]
    fn a_walker_never_heard_keeps_the_document_served() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        };
        write("shared/schema.graphql", "type Query { accounts: [String] }");
        write("c/src/accounts.gql", "query Accounts { accounts }");
        let walker = || ServedSchemaSources {
            roots: whole(vec![root.join("shared")]),
            declared: vec![],
        };
        let catalogue = SchemaCatalogue::build(
            root,
            &[
                walker(),
                walker(),
                ServedSchemaSources {
                    roots: whole(vec![root.join("c")]),
                    declared: vec![],
                },
            ],
        );
        let mut extraction = scan_repo(&[root.join("c")], &[], &[]);
        let attribution = catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);
        let summary = attribution.apply(&mut extraction);
        catalogue.hold("c", &attribution, &extraction);
        catalogue.record("c", summary);
        // One walker votes that it serves nothing; the other is never heard.
        let mut walked = scan_repo(&[root.join("shared")], &[], &[]);
        catalogue.settle_walked_schemas("b", &mut walked, false);
        let mut calls = document_call_rows(&extraction);
        assert_eq!(catalogue.settle_held("c", &mut calls, &mut None), 0);
        assert_eq!(calls.len(), 1, "the row stays served");
    }

    /// carrick#3888: a carried walker votes only on the files it does not
    /// exclude, as a live one does. Here its vote would serve `shared` and
    /// send the document, which a vendor copy also holds, to an unknown
    /// transport; excluded, it is never heard and the document stays served.
    #[test]
    fn a_carried_walker_does_not_vote_on_a_file_it_excludes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        };
        write("shared/schema.graphql", "type Query { accounts: [String] }");
        write("v/vendor.graphql", "type Query { accounts: [String] }");
        write("c/src/accounts.gql", "query Accounts { accounts }");
        let catalogue = SchemaCatalogue::build(
            root,
            &[
                ServedSchemaSources {
                    roots: whole(vec![root.join("shared")]),
                    declared: vec![],
                },
                ServedSchemaSources {
                    roots: whole(vec![root.join("shared"), root.join("v")]),
                    declared: vec![],
                },
                ServedSchemaSources {
                    roots: whole(vec![root.join("c")]),
                    declared: vec![],
                },
            ],
        );
        let mut walked = scan_repo(&[root.join("shared"), root.join("v")], &[], &[]);
        catalogue.settle_walked_schemas("b", &mut walked, false);
        let shared = root.join("shared");
        catalogue.settle_carried("a", &whole(vec![shared.clone()]), |path| {
            path.starts_with(&shared)
        });
        let mut extraction = scan_repo(&[root.join("c")], &[], &[]);
        let attribution = catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);
        let summary = attribution.apply(&mut extraction);
        catalogue.hold("c", &attribution, &extraction);
        catalogue.record("c", summary);
        let mut calls = document_call_rows(&extraction);
        assert_eq!(calls.len(), 1, "held, not decided");
        assert_eq!(catalogue.settle_held("c", &mut calls, &mut None), 0);
        assert_eq!(calls.len(), 1, "the row stays served");
    }

    /// carrick#3663: a document's identity is what it would be had every
    /// service that walks a schema file covering it voted first. Each service
    /// is settled, then attributes its own documents, in every order; the
    /// verdict and the report read the same in all of them.
    #[test]
    fn a_documents_identity_waits_for_every_walker() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        };
        write("shared/schema.graphql", "type Query { accounts: [String] }");
        write("a/src/index.ts", "export const a = 1;\n");
        write("b/src/index.ts", "export const b = 1;\n");
        write("c/src/accounts.gql", "query Accounts { accounts }");
        // (name, walk roots, serves a schema)
        type Service = (&'static str, Vec<PathBuf>, bool);
        let roots = |dirs: &[&str]| dirs.iter().map(|d| root.join(d)).collect::<Vec<_>>();
        // Every order of `services`, each settling then attributing; the
        // report once every service is settled.
        let outcomes = |services: Vec<Service>| -> BTreeSet<Vec<String>> {
            let mut orders: Vec<Vec<usize>> = vec![vec![]];
            for _ in 0..services.len() {
                orders = orders
                    .into_iter()
                    .flat_map(|order| {
                        (0..services.len())
                            .filter(|i| !order.contains(i))
                            .map(|i| {
                                let mut next = order.clone();
                                next.push(i);
                                next
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect();
            }
            orders
                .iter()
                .map(|order| {
                    let catalogue = SchemaCatalogue::build(
                        root,
                        &services
                            .iter()
                            .map(|(_, dirs, _)| ServedSchemaSources {
                                roots: whole(dirs.clone()),
                                declared: vec![],
                            })
                            .collect::<Vec<_>>(),
                    );
                    let mut calls = BTreeMap::new();
                    for &i in order {
                        let (name, dirs, serves) = &services[i];
                        let mut extraction = scan_repo(dirs, &[], &[]);
                        catalogue.settle_walked_schemas(name, &mut extraction, *serves);
                        let attribution =
                            catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);
                        let summary = attribution.apply(&mut extraction);
                        catalogue.hold(name, &attribution, &extraction);
                        catalogue.record(name, summary);
                        calls.insert(*name, document_call_rows(&extraction));
                    }
                    for (name, rows) in &mut calls {
                        catalogue.settle_held(name, rows, &mut None);
                    }
                    catalogue.notices()
                })
                .collect()
        };
        let external_line = "Service 'c': 1 GraphQL document operation(s) are written against \
                             'shared/schema.graphql', which no service in this repository \
                             serves, so they are read as calls to an external API and not \
                             indexed. If a service here serves that schema, name the file in \
                             its `graphqlSchemas`.";
        let unserved_line = |service: &str| {
            format!(
                "Service '{service}': 1 GraphQL schema field(s) in 'shared/schema.graphql' are \
                 not indexed as operations it serves. The file sits in its directory, but the \
                 service serves no HTTP route and no resolver was found for its fields, so it \
                 is read as another API's schema. If this service serves it, name the file in \
                 its `graphqlSchemas`."
            )
        };

        // Two services include the schema, one serving and one not; a third
        // service's document is served whichever votes first.
        let both = outcomes(vec![
            ("a", roots(&["a", "shared"]), true),
            ("b", roots(&["b", "shared"]), false),
            ("c", roots(&["c"]), false),
        ]);
        assert_eq!(
            both,
            BTreeSet::from([vec![unserved_line("b")]]),
            "every order reads the document as served"
        );

        // A lone walker that serves nothing: the document is another API's
        // whether it attributes before or after the walker votes.
        let lone = outcomes(vec![
            ("b", roots(&["b", "shared"]), false),
            ("c", roots(&["c"]), false),
        ]);
        assert_eq!(
            lone,
            BTreeSet::from([vec![unserved_line("b"), external_line.to_string()]]),
            "every order reads the document as external"
        );

        // The document's own service walks the schema and serves nothing; a
        // second walker serves it.
        let own = outcomes(vec![
            ("a", roots(&["a", "shared"]), true),
            ("c", roots(&["c", "shared"]), false),
        ]);
        assert_eq!(
            own,
            BTreeSet::from([vec![unserved_line("c")]]),
            "every order reads the document as served"
        );
    }

    /// The engine builds the catalogue from the repository path as given, and
    /// scans each service under its canonical form. A checkout reached
    /// through a symlink (or given as `.`) must still settle its walked files.
    #[cfg(unix)]
    #[test]
    fn a_walked_schema_settles_when_the_scan_root_is_the_canonical_path() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("checkout");
        std::fs::create_dir_all(real.join("web/src/vendor")).unwrap();
        std::fs::write(
            real.join("web/src/vendor/ledger.graphql"),
            "type Query { balance: Int }",
        )
        .unwrap();
        std::fs::write(real.join("web/src/wallet.gql"), "query Wallet { balance }").unwrap();
        let link = tmp.path().join("linked");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let catalogue = SchemaCatalogue::build(
            &link,
            &[ServedSchemaSources {
                roots: vec![link.join("web").into()],
                declared: vec![],
            }],
        );

        let canonical = real.canonicalize().unwrap();
        let mut web = scan_repo(&[canonical.join("web")], &[], &[]);
        assert_eq!(catalogue.settle_walked_schemas("web", &mut web, false), 1);
        let attribution = catalogue.attribute(&web, |_| TransportOrigin::Unknown);
        let wallet = canonical.join("web/src/wallet.gql");
        assert_eq!(
            identity_of(&attribution, &web, &wallet.to_string_lossy()),
            &DocumentIdentity::External(vec![PathBuf::from("web/src/vendor/ledger.graphql")])
        );
    }

    fn known(file: &str, origin: SchemaOrigin, sdl: &str) -> KnownSchema {
        KnownSchema {
            file: PathBuf::from(file),
            origin,
            root_keys: extract_from_document_text(sdl, Path::new(file), 1)
                .producers
                .iter()
                .map(|op| op.key.canonical())
                .collect(),
        }
    }

    /// Two schemas that share one root field, `viewer`: the shape carrick#1134
    /// has to tell apart without a codegen config.
    fn two_schema_catalogue() -> SchemaCatalogue {
        SchemaCatalogue {
            schemas: vec![
                known(
                    "tools/dist/catalog.graphql",
                    SchemaOrigin::Served,
                    "type Query { products: [String] viewer: String } \
                     type Mutation { addProduct(name: String): String }",
                ),
                known(
                    "tools/dist/ledger.graphql",
                    SchemaOrigin::External,
                    "type Query { balance: Int statements: [String] viewer: String }",
                ),
            ],
            ..Default::default()
        }
    }

    /// One document per file, parsed as the scan parses a `.graphql` file.
    fn documents(docs: &[(&str, &str)]) -> GraphqlExtraction {
        let mut extraction = GraphqlExtraction::default();
        for (file, text) in docs {
            extraction.merge(extract_from_document_text(text, Path::new(file), 1));
        }
        extraction
    }

    fn identity_of<'a>(
        attribution: &'a ConsumerAttribution,
        extraction: &GraphqlExtraction,
        file: &str,
    ) -> &'a DocumentIdentity {
        let op = extraction
            .consumers
            .iter()
            .find(|op| op.file_path == Path::new(file))
            .unwrap_or_else(|| panic!("no consumer in {file}"));
        attribution
            .identity(op)
            .expect("every document is attributed")
    }

    #[test]
    fn a_document_is_attributed_to_the_schema_that_holds_its_fields() {
        let catalogue = two_schema_catalogue();
        let extraction = documents(&[
            (
                "served.gql",
                "query A { products } mutation B { addProduct(name: \"x\") }",
            ),
            // `retiredListing` is in no schema: left out of the basis, so the
            // document is still the served schema's and the field still reads
            // as a missing operation.
            (
                "drift.gql",
                "query A { products } query B { retiredListing }",
            ),
            ("external.gql", "query A { balance } query B { statements }"),
            ("spans.gql", "query A { products balance }"),
            ("nowhere.gql", "query A { somethingElse }"),
        ]);
        let attribution = catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);

        assert_eq!(
            identity_of(&attribution, &extraction, "served.gql"),
            &DocumentIdentity::Served
        );
        assert_eq!(
            identity_of(&attribution, &extraction, "drift.gql"),
            &DocumentIdentity::Served
        );
        assert_eq!(
            identity_of(&attribution, &extraction, "external.gql"),
            &DocumentIdentity::External(vec![PathBuf::from("tools/dist/ledger.graphql")])
        );
        assert_eq!(
            identity_of(&attribution, &extraction, "spans.gql"),
            &DocumentIdentity::Unresolved
        );
        assert_eq!(
            identity_of(&attribution, &extraction, "nowhere.gql"),
            &DocumentIdentity::NoLocalSchema
        );
    }

    /// A document that selects a nested field the served schema removed still
    /// holds that schema's root field, so it stays the served schema's and its
    /// operation stays a call. Attribution reads root fields only.
    #[test]
    fn a_removed_nested_field_keeps_the_document_with_its_schema() {
        let catalogue = two_schema_catalogue();
        let mut extraction = documents(&[("nested.gql", "query A { products { id legacySku } }")]);
        let attribution = catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);

        assert_eq!(
            identity_of(&attribution, &extraction, "nested.gql"),
            &DocumentIdentity::Served
        );
        let summary = attribution.apply(&mut extraction);
        assert!(summary.is_empty());
        assert_eq!(keys(&extraction.consumers), vec!["graphql|query|products"]);
        assert_eq!(
            extraction.consumers[0].schema_binding,
            Some(SchemaBinding::Served)
        );
    }

    /// A document whose only root field no schema holds (the served schema
    /// removed it, and no external schema declares it) is never dropped: it
    /// has no local identity, stays a call, and reads as a missing operation.
    /// The same holds whether or not the repository also holds an external
    /// schema.
    #[test]
    fn a_removed_root_field_stays_a_call() {
        let served_only = SchemaCatalogue {
            schemas: vec![known(
                "tools/dist/catalog.graphql",
                SchemaOrigin::Served,
                "type Query { products: [String] }",
            )],
            ..Default::default()
        };
        for catalogue in [served_only, two_schema_catalogue()] {
            let mut extraction = documents(&[("retired.gql", "query A { retiredListing }")]);
            let attribution = catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);

            assert_eq!(
                identity_of(&attribution, &extraction, "retired.gql"),
                &DocumentIdentity::NoLocalSchema
            );
            let summary = attribution.apply(&mut extraction);
            assert!(summary.is_empty(), "nothing is dropped or counted");
            assert_eq!(
                keys(&extraction.consumers),
                vec!["graphql|query|retiredListing"]
            );
            assert_eq!(
                extraction.consumers[0].schema_binding,
                Some(SchemaBinding::NoLocalSchema)
            );
        }
    }

    #[test]
    fn a_shared_field_is_settled_by_the_transport_or_left_unresolved() {
        let catalogue = two_schema_catalogue();
        let extraction = documents(&[
            ("internal.ts", "query A { viewer }"),
            ("external.ts", "query A { viewer }"),
            ("unknown.gql", "query A { viewer }"),
        ]);
        let attribution = catalogue.attribute(&extraction, |file| {
            match file.to_str().unwrap_or_default() {
                "internal.ts" => TransportOrigin::Internal,
                "external.ts" => TransportOrigin::External,
                _ => TransportOrigin::Unknown,
            }
        });

        assert_eq!(
            identity_of(&attribution, &extraction, "internal.ts"),
            &DocumentIdentity::Served
        );
        assert_eq!(
            identity_of(&attribution, &extraction, "external.ts"),
            &DocumentIdentity::External(vec![PathBuf::from("tools/dist/ledger.graphql")])
        );
        assert_eq!(
            identity_of(&attribution, &extraction, "unknown.gql"),
            &DocumentIdentity::Unresolved
        );
    }

    /// Schema text in the service's own source (a `typeDefs` template) is not
    /// a file in the catalogue, but the service serves it all the same.
    #[test]
    fn the_services_own_producers_are_a_served_schema() {
        let catalogue = two_schema_catalogue();
        let mut extraction = documents(&[("doc.gql", "query A { balance }")]);
        extraction.merge(extract_from_document_text(
            "type Query { balance: Int }",
            Path::new("src/typedefs.ts"),
            4,
        ));
        let attribution = catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);

        assert_eq!(
            identity_of(&attribution, &extraction, "doc.gql"),
            &DocumentIdentity::Unresolved,
            "own producers and the external schema both hold `balance`, with no transport"
        );
    }

    #[test]
    fn apply_removes_external_and_unresolved_documents_and_counts_them() {
        let catalogue = two_schema_catalogue();
        let mut extraction = documents(&[
            ("served.gql", "query A { products }"),
            ("external.gql", "query A { balance } query B { statements }"),
            ("spans.gql", "query A { products balance }"),
            ("nowhere.gql", "query A { somethingElse }"),
        ]);
        let attribution = catalogue.attribute(&extraction, |_| TransportOrigin::Unknown);
        let summary = attribution.apply(&mut extraction);

        assert_eq!(
            keys(&extraction.consumers),
            vec!["graphql|query|products", "graphql|query|somethingElse"]
        );
        assert_eq!(
            extraction
                .consumers
                .iter()
                .map(|op| op.schema_binding)
                .collect::<Vec<_>>(),
            vec![
                Some(SchemaBinding::Served),
                Some(SchemaBinding::NoLocalSchema)
            ]
        );
        assert_eq!(
            summary,
            AttributionSummary {
                external: [(vec![PathBuf::from("tools/dist/ledger.graphql")], 2)]
                    .into_iter()
                    .collect(),
                unresolved: 2,
            }
        );

        catalogue.record("web", summary);
        let notices = catalogue.notices();
        assert_eq!(notices.len(), 2, "{notices:?}");
        assert!(
            notices[0].starts_with(
                "Service 'web': 2 GraphQL document operation(s) are written against \
                 'tools/dist/ledger.graphql', which no service in this repository serves"
            ),
            "{}",
            notices[0]
        );
        // A retry that removes nothing replaces the earlier record.
        catalogue.record("web", AttributionSummary::default());
        assert!(catalogue.notices().is_empty());
    }

    /// Outside a git repository every schema file on disk counts, build
    /// folders included; dependency folders and documents never do.
    #[test]
    fn catalogue_marks_walked_and_declared_schemas_served_and_the_rest_external() {
        let repo = tempfile::tempdir().unwrap();
        let write = |relative: &str, text: &str| {
            let path = repo.path().join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "apps/api/src/schema.graphql",
            "type Query { orders: [String] }",
        );
        write(
            "tools/dist/printed.graphql",
            "type Query { invoices: [String] }",
        );
        write("tools/dist/vendor.graphql", "type Query { balance: Int }");
        write(
            "node_modules/pkg/schema.graphql",
            "type Query { dependency: Int }",
        );
        write("apps/web/src/doc.gql", "query A { balance }");
        write("apps/web/src/types.graphql", "type Widget { id: ID! }");

        let catalogue = SchemaCatalogue::build(
            repo.path(),
            &[
                ServedSchemaSources {
                    roots: vec![repo.path().join("apps/api").into()],
                    declared: vec![repo.path().join("tools/dist/printed.graphql")],
                },
                ServedSchemaSources {
                    roots: vec![repo.path().join("apps/web").into()],
                    declared: vec![],
                },
            ],
        );
        let mut seen: Vec<(String, SchemaOrigin)> = catalogue
            .schemas
            .iter()
            .map(|s| (s.file.display().to_string(), s.origin))
            .collect();
        seen.sort_by(|a, b| a.0.cmp(&b.0));

        assert_eq!(
            seen,
            vec![
                (
                    "apps/api/src/schema.graphql".to_string(),
                    SchemaOrigin::Served
                ),
                (
                    "tools/dist/printed.graphql".to_string(),
                    SchemaOrigin::Served
                ),
                (
                    "tools/dist/vendor.graphql".to_string(),
                    SchemaOrigin::External
                ),
            ]
        );
    }

    #[test]
    fn env_reads_cover_every_runtime_spelling() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("client.ts");
        std::fs::write(
            &file,
            "const a = process.env.CATALOG_URL ?? 'http://localhost:4000';\n\
             const b = process.env['LEDGER_URL'];\n\
             const c = import.meta.env.VITE_API_URL;\n\
             const d = import.meta.url;\n\
             const e = Deno.env.get('LEDGER_TOKEN');\n\
             export { a, b, c, d, e };\n",
        )
        .unwrap();

        assert_eq!(
            file_env_reads(&file).into_iter().collect::<Vec<_>>(),
            vec!["CATALOG_URL", "LEDGER_TOKEN", "LEDGER_URL", "VITE_API_URL"]
        );
        assert!(file_env_reads(&dir.path().join("schema.graphql")).is_empty());
    }

    /// carrick#4670: the PR's base copy of a schema decides which selection
    /// breaks the PR introduced. A printed copy's doubt is lifted only when
    /// the base declared every undeclared field; a hand-written schema's
    /// reading is read against its base too, and keeps its own `partial`.
    #[test]
    fn the_pr_base_copy_decides_which_selection_breaks_are_the_prs() {
        use crate::analyzer::ApiEndpointDetails;
        use crate::graphql_selection::{
            PartialSchema, SelectedLeaf, SelectedTypes, UndeclaredField, UndeclaredSelection,
        };
        const BASE: &str = "type Parcel { id: ID!, etaDays: Int }\n\
                            type Query { parcel(id: ID!): Parcel }\n";
        let field = |name: &str| UndeclaredField {
            on_type: "Parcel".to_string(),
            field: name.to_string(),
        };
        let row = |schema: &str,
                   partial: Option<PartialSchema>,
                   fields: Vec<UndeclaredField>,
                   retyped_to: Option<&str>| ApiEndpointDetails {
            undeclared_selection: Some(UndeclaredSelection {
                fields,
                schema: schema.to_string(),
                partial,
                types: SelectedTypes {
                    leaves: retyped_to
                        .map(|named| SelectedLeaf {
                            on_type: "Parcel".to_string(),
                            field: "etaDays".to_string(),
                            named: named.to_string(),
                        })
                        .into_iter()
                        .collect(),
                    ..Default::default()
                },
                base_declared: false,
            }),
            ..Default::default()
        };
        let printed = "api/schema.graphql";
        let catalogue = SchemaCatalogue {
            declared: [PathBuf::from(printed)].into(),
            ..Default::default()
        };
        let mut calls = vec![
            // (a) printed, the base declared the field
            row(
                printed,
                Some(PartialSchema::PrintedFromCode),
                vec![field("etaDays")],
                None,
            ),
            // (b) hand-written, the base declared the field
            row("web/schema.graphql", None, vec![field("etaDays")], None),
            // (c) printed, the base lacked the field too
            row(
                printed,
                Some(PartialSchema::PrintedFromCode),
                vec![field("note")],
                None,
            ),
            // (d) several schemas: never read
            row(
                printed,
                Some(PartialSchema::SeveralSchemas),
                vec![field("etaDays")],
                None,
            ),
            // (e) a retype alone
            row(printed, None, Vec::new(), Some("String")),
            // (f) a retype beside a field the base lacked
            row(
                printed,
                Some(PartialSchema::PrintedFromCode),
                vec![field("note")],
                Some("String"),
            ),
            // (g) git cannot read the base copy
            row("gone/schema.graphql", None, vec![field("etaDays")], None),
        ];
        let (lifted, retyped) = catalogue.lift_changes_made_by_pr(&mut calls, |schema| {
            (schema != "gone/schema.graphql").then(|| BASE.to_string())
        });
        let selection = |i: usize| calls[i].undeclared_selection.as_ref().unwrap();
        let decided: Vec<bool> = (0..calls.len())
            .map(|i| selection(i).decided_by_pr_diff())
            .collect();
        assert_eq!(
            decided,
            [true, true, false, false, true, false, false],
            "{calls:#?}"
        );
        assert_eq!(selection(0).partial, None);
        assert_eq!(selection(1).partial, None);
        assert_eq!(selection(2).partial, Some(PartialSchema::PrintedFromCode));
        assert_eq!(selection(3).partial, Some(PartialSchema::SeveralSchemas));
        assert_eq!(selection(5).partial, Some(PartialSchema::PrintedFromCode));
        assert!(!selection(3).base_declared, "several schemas are not read");
        assert!(!selection(6).base_declared, "no base copy, no mark");
        assert_eq!((lifted, retyped), (1, 2), "the counts keep their meaning");
    }

    /// carrick#5500: a row at a call whose generated module is absent is
    /// typed from every served schema that declares its root field and the
    /// document's selection. The files must agree on the text, and an
    /// abstaining or disagreeing file leaves the row untyped.
    #[test]
    fn a_module_absent_row_is_typed_from_the_served_schemas_when_they_agree() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let write = |rel: &str, text: &str| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        let schema = "type Depot { code: String! city: String } type Query { depot: Depot }";
        let first = write("api/a.graphql", schema);
        let second = write("api/b.graphql", schema);
        let document = write("web/depot.graphql", "query Depot { depot { code } }");
        let catalogue = |files: Vec<PathBuf>| {
            SchemaCatalogue::build(
                root,
                &[ServedSchemaSources {
                    roots: whole(vec![root.join("api")]),
                    declared: files,
                }],
            )
        };
        let rows = || {
            let mut extraction = scan_repo(&[root.join("web")], &[], &[]);
            let text = std::fs::read_to_string(&document).unwrap();
            let parsed = graphql_parser::parse_query::<String>(&text).unwrap();
            let fragments = crate::graphql_selection::fragments_of(&parsed);
            let graphql_parser::query::Definition::Operation(definition) = &parsed.definitions[0]
            else {
                panic!("an operation");
            };
            let (operation, _) =
                crate::graphql_document_sites::parsed_operation(definition, &fragments);
            for op in &mut extraction.consumers {
                op.operation = Some(operation.clone());
                op.schema_binding = Some(SchemaBinding::Served);
                op.absent_module_document = Some(document.clone());
            }
            extraction
        };

        let mut both = rows();
        assert_eq!(
            catalogue(vec![first.clone(), second.clone()]).read_schema_result_types(&mut both),
            1
        );
        let read = both.consumers[0].schema_result_type.clone().expect("typed");
        assert_eq!(read.text, "{ __typename?: \"Depot\"; code: string } | null");
        assert_eq!(
            read.schemas,
            vec![
                PathBuf::from("api/a.graphql"),
                PathBuf::from("api/b.graphql")
            ]
        );

        // A module-present row is not touched.
        let mut present = rows();
        present.consumers[0].absent_module_document = None;
        assert_eq!(
            catalogue(vec![first.clone(), second.clone()]).read_schema_result_types(&mut present),
            0
        );
        assert!(present.consumers[0].schema_result_type.is_none());

        // A second served file that types the field differently: nothing.
        write(
            "api/b.graphql",
            "type Depot { code: Int! city: String } type Query { depot: Depot }",
        );
        let mut differ = rows();
        assert_eq!(
            catalogue(vec![first.clone(), second.clone()]).read_schema_result_types(&mut differ),
            0
        );
        assert!(differ.consumers[0].schema_result_type.is_none());

        // A row not bound to a served schema: nothing.
        let mut unbound = rows();
        unbound.consumers[0].schema_binding = Some(SchemaBinding::NoLocalSchema);
        assert_eq!(
            catalogue(vec![first]).read_schema_result_types(&mut unbound),
            0
        );
    }
}
