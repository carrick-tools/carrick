//! Where a code-first GraphQL field's resolver FUNCTION sits, read from the
//! AST at the line the file-analyzer named for the field (carrick#1256).
//!
//! The model reports a root field's `resolver_line` as the line the field is
//! declared on. In a schema built in code that is the field's property
//! (`createInvoice: t.prismaField({`), and the function that actually
//! resolves it is the `resolve` property several lines further down, inside
//! the config object the field call takes. A line-only `FunctionReturn`
//! anchor at the field line cannot reach it: the sidecar binds a bare line to
//! a function starting within two lines, so it finds nothing when the
//! resolver is further away, and it finds the WRONG function when a
//! neighbour is closer: the builder callback one line above (`(t) => ({`),
//! whose return is the whole fields object, or the previous field's resolver.
//! Both answers are confidently about something else.
//!
//! This pass reads the structure instead and hands the sidecar the exact span
//! of the resolver function, which its span locator resolves to that function
//! and nothing else. The shapes are the ones GraphQL-in-JavaScript has: a
//! field property whose value is a call (or object) carrying a config object
//! with a function-valued `resolve` (graphql-js field config, and every
//! builder that mirrors it), a resolver-map property whose value IS the
//! function, a method shorthand, a named function declaration, a class method.
//! No library is named: `resolve` is the field-config vocabulary of the
//! GraphQL reference implementation, and it is used only to break a tie
//! between two function-valued properties (a `validate` beside a `resolve`).
//!
//! A field whose resolver is written as a name rather than a literal
//! (`resolve: listRecentParcels`, or the resolver-map shorthand `{ orders }`)
//! is reported as [`ResolverAnchor::Named`], and the caller follows that name
//! to the function it binds with [`named_resolver`]: a module-scope
//! declaration in the same file, or an import to chase to the module that
//! declares it. A line-only anchor at the field would bind to a neighbour
//! instead, which is worse than abstaining, so anything the name does not
//! lead to a function literal sends no request at all (carrick#1294).

use std::collections::HashMap;
use std::path::Path;

use swc_common::{SourceMap, Spanned, sync::Lrc};
use swc_ecma_ast::{
    ArrowFunctionBody, CallExpr, ClassMethod, Decl, DefaultDecl, Expr, ExprOrSpread, FnDecl,
    MethodProp, ModuleDecl, ModuleItem, ObjectLit, Pat, Prop, PropName, PropOrSpread, ReturnStmt,
    Stmt, VarDeclarator,
};
use swc_ecma_visit::{Visit, VisitWith};

use crate::graphql::SdlTypeFields;
use crate::graphql_schema_builder::PackageValueReader;
use crate::import_bindings::DEFAULT_EXPORT;
use crate::operation::GraphqlOperationKind;

/// Nested calls a field value is read through (`t.field(withAuth({ … }))`).
const CALL_DEPTH: usize = 3;

/// The resolver anchor for a field at a given line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolverAnchor {
    /// A function literal resolves the field. `lo`/`hi` are its SWC span in
    /// the scanner's own units (UTF-8 bytes from
    /// [`crate::swc_scanner::SWC_SPAN_BASE`]); convert at the request
    /// boundary, never store converted (carrick#805).
    Function { lo: u32, hi: u32 },
    /// The field names its resolver instead of writing it: `resolve:
    /// listRecentParcels`, or a resolver-map shorthand whose key IS the
    /// binding (`{ orders }`). The name is the binding as written in this
    /// file; [`named_resolver`] says what it leads to.
    Named(String),
    /// The field's structure is on the line but its resolver is neither a
    /// function literal nor a name this pass can follow (a member expression,
    /// `resolve: this.list`), or two function-valued properties compete and
    /// neither is `resolve`. The caller must send no anchor at all.
    Unresolvable,
    /// Nothing on the line reads as a field definition or a function
    /// declaration. The caller keeps whatever it did before.
    Absent,
}

/// Read the resolver anchor for the field declared on `line` (1-based) of
/// `content`. A file that does not parse yields [`ResolverAnchor::Absent`].
pub fn resolver_anchor(file_path: &Path, content: &str, line: u32) -> ResolverAnchor {
    let Some((source_map, module)) =
        crate::swc_scanner::parse_standalone_module(file_path, content)
    else {
        return ResolverAnchor::Absent;
    };
    let mut finder = AnchorFinder {
        source_map,
        line,
        from_properties: Vec::new(),
        from_declarations: Vec::new(),
    };
    module.visit_with(&mut finder);

    // A property declared on the line owns the answer: the first one that
    // resolves (or refuses) wins, in source order. The outermost property
    // comes first, so `health: t.string({ resolve: () => 'ok' })` is read from
    // `health` inward, never from the builder callback that also starts here.
    if let Some(anchor) = finder
        .from_properties
        .into_iter()
        .find(|anchor| *anchor != ResolverAnchor::Absent)
    {
        return anchor;
    }
    // Otherwise a named function declared on the line: a resolver-map entry
    // implemented as a function declaration, a `const resolveX = async () =>`
    // binding, a class method. Callbacks passed as call arguments are NOT
    // taken: the builder's `(t) => ({` callback is one, and its return is the
    // fields object, not a field.
    finder
        .from_declarations
        .into_iter()
        .next()
        .unwrap_or(ResolverAnchor::Absent)
}

struct AnchorFinder {
    source_map: Lrc<SourceMap>,
    line: u32,
    /// Resolutions of every property whose key starts on `line`, in visit
    /// (source) order.
    from_properties: Vec<ResolverAnchor>,
    /// Spans of named functions declared on `line`, in visit order.
    from_declarations: Vec<ResolverAnchor>,
}

impl AnchorFinder {
    fn starts_on_line(&self, spanned: &dyn Spanned) -> bool {
        self.source_map.lookup_char_pos(spanned.span().lo).line as u32 == self.line
    }
}

impl Visit for AnchorFinder {
    fn visit_prop(&mut self, prop: &Prop) {
        let on_line = match prop {
            Prop::KeyValue(kv) => self.starts_on_line(&kv.key),
            Prop::Method(method) => self.starts_on_line(&method.key),
            Prop::Shorthand(ident) => self.starts_on_line(ident),
            _ => false,
        };
        if on_line {
            self.from_properties.push(anchor_from_prop(prop));
        }
        prop.visit_children_with(self);
    }

    fn visit_fn_decl(&mut self, decl: &FnDecl) {
        if self.starts_on_line(&decl.ident) {
            self.from_declarations
                .push(function_span(decl.function.span));
        }
        decl.visit_children_with(self);
    }

    fn visit_var_declarator(&mut self, declarator: &VarDeclarator) {
        if self.starts_on_line(declarator)
            && let Some(init) = declarator.init.as_deref()
            && let Some(anchor) = function_literal(unwrap_expr(init))
        {
            self.from_declarations.push(anchor);
        }
        declarator.visit_children_with(self);
    }

    fn visit_class_method(&mut self, method: &ClassMethod) {
        if self.starts_on_line(&method.key) {
            self.from_declarations
                .push(function_span(method.function.span));
        }
        method.visit_children_with(self);
    }
}

fn function_span(span: swc_common::Span) -> ResolverAnchor {
    ResolverAnchor::Function {
        lo: span.lo.0,
        hi: span.hi.0,
    }
}

/// The span of the function literal `expr` is, if it is one.
fn function_literal_span(expr: &Expr) -> Option<swc_common::Span> {
    match expr {
        Expr::Arrow(arrow) => Some(arrow.span),
        Expr::Fn(fn_expr) => Some(fn_expr.function.span),
        _ => None,
    }
}

/// The function literal `expr` is, if it is one.
fn function_literal(expr: &Expr) -> Option<ResolverAnchor> {
    function_literal_span(expr).map(function_span)
}

/// Strip the wrappers TypeScript lets a value wear without changing it.
fn unwrap_expr(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(paren) => unwrap_expr(&paren.expr),
        Expr::TsAs(as_expr) => unwrap_expr(&as_expr.expr),
        Expr::TsSatisfies(satisfies) => unwrap_expr(&satisfies.expr),
        Expr::TsNonNull(non_null) => unwrap_expr(&non_null.expr),
        Expr::TsTypeAssertion(assertion) => unwrap_expr(&assertion.expr),
        Expr::TsConstAssertion(assertion) => unwrap_expr(&assertion.expr),
        other => other,
    }
}

fn anchor_from_prop(prop: &Prop) -> ResolverAnchor {
    match prop {
        Prop::KeyValue(kv) => anchor_from_value(unwrap_expr(&kv.value), CALL_DEPTH),
        Prop::Method(MethodProp { function, .. }) => function_span(function.span),
        // `{ orders, users }`: the resolver is a binding, not a literal.
        Prop::Shorthand(ident) => ResolverAnchor::Named(ident.sym.to_string()),
        _ => ResolverAnchor::Absent,
    }
}

/// Read a field property's value down to its resolver function.
fn anchor_from_value(value: &Expr, depth: usize) -> ResolverAnchor {
    if let Some(anchor) = function_literal(value) {
        return anchor;
    }
    match value {
        Expr::Object(object) => anchor_from_config(object),
        Expr::Call(call) if depth > 0 => {
            // The first argument that reads as a field config decides; a call
            // whose arguments carry no config (`t.exposeID('id')`) is not a
            // resolver-bearing field and leaves the line to its neighbours.
            call.args
                .iter()
                .map(|ExprOrSpread { expr, .. }| anchor_from_value(unwrap_expr(expr), depth - 1))
                .find(|anchor| *anchor != ResolverAnchor::Absent)
                .unwrap_or(ResolverAnchor::Absent)
        }
        // A name in the field property's own value position is the resolver
        // map's shape (`users: listUsers`), so it is a binding to follow.
        Expr::Ident(ident) if depth == CALL_DEPTH => ResolverAnchor::Named(ident.sym.to_string()),
        // A name INSIDE a field call's arguments is a config or a wrapper
        // passed by name (`t.field(withScope, { … })`), never the resolver —
        // following it would type the field with a middleware's return. A
        // member expression names a property of a value this pass cannot
        // evaluate. Structure found, function not: send nothing.
        Expr::Ident(_) | Expr::Member(_) => ResolverAnchor::Unresolvable,
        _ => ResolverAnchor::Absent,
    }
}

/// The resolver inside a field config object: the `resolve` property when
/// there is one, else the sole function-valued property.
fn anchor_from_config(object: &ObjectLit) -> ResolverAnchor {
    let mut functions: Vec<ResolverAnchor> = Vec::new();
    for prop in &object.props {
        let PropOrSpread::Prop(prop) = prop else {
            continue;
        };
        let (name, value): (Option<String>, Option<ResolverAnchor>) = match &**prop {
            Prop::KeyValue(kv) => (prop_name(&kv.key), function_literal(unwrap_expr(&kv.value))),
            Prop::Method(method) => (
                prop_name(&method.key),
                Some(function_span(method.function.span)),
            ),
            Prop::Shorthand(ident) => (Some(ident.sym.to_string()), None),
            _ => (None, None),
        };
        if name.as_deref() == Some("resolve") {
            // The field names its resolver. A literal is the answer, whatever
            // else the config carries; a binding is a name to follow.
            return value.unwrap_or_else(|| named_binding(prop));
        }
        if let Some(anchor) = value {
            functions.push(anchor);
        }
    }
    match functions.len() {
        0 => ResolverAnchor::Absent,
        1 => functions.remove(0),
        _ => ResolverAnchor::Unresolvable,
    }
}

/// The binding a property names when its value is not a function literal:
/// `resolve: listRecentParcels` and the shorthand `{ resolve }` both name one.
fn named_binding(prop: &Prop) -> ResolverAnchor {
    match prop {
        Prop::KeyValue(kv) => match unwrap_expr(&kv.value) {
            Expr::Ident(ident) => ResolverAnchor::Named(ident.sym.to_string()),
            _ => ResolverAnchor::Unresolvable,
        },
        Prop::Shorthand(ident) => ResolverAnchor::Named(ident.sym.to_string()),
        _ => ResolverAnchor::Unresolvable,
    }
}

/// What a resolver binding leads to, read from the module that uses the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamedResolver {
    /// The name is declared in THIS module as a function, at this span (the
    /// scanner's own byte units, as [`ResolverAnchor::Function`]) and this
    /// 1-based line.
    Declared { lo: u32, hi: u32, line: u32 },
    /// The name is imported: `specifier` is the module it comes from and
    /// `imported` the name that module publishes it under (`default` for a
    /// default import). The caller resolves the module and asks again there.
    Imported { specifier: String, imported: String },
}

/// Follow the binding `name` from the module in `content`.
///
/// Only MODULE-SCOPE declarations are read: a function of the same name
/// nested inside another function is a different binding, and answering with
/// it would be the confident wrong answer this pass exists to avoid. The
/// declaration must bind a function LITERAL — a `function` declaration, a
/// `const`/`let` initialised with an arrow or function expression, or a
/// default export of either. A name bound to anything else (another
/// identifier, a call's result, a class) yields `None`, and so does a name
/// the module neither declares nor imports.
pub fn named_resolver(file_path: &Path, content: &str, name: &str) -> Option<NamedResolver> {
    let (source_map, module) = crate::swc_scanner::parse_standalone_module(file_path, content)?;
    let line_of = |span: swc_common::Span| source_map.lookup_char_pos(span.lo).line as u32;
    let declared = |span: swc_common::Span| {
        Some(NamedResolver::Declared {
            lo: span.lo.0,
            hi: span.hi.0,
            line: line_of(span),
        })
    };
    // Imports are collected as the body is walked so one pass answers both
    // questions; a local declaration wins over an import of the same name,
    // exactly as the language binds it.
    let mut imports: HashMap<String, (String, String)> = HashMap::new();
    for item in &module.body {
        let decl = match item {
            ModuleItem::Stmt(Stmt::Decl(decl)) => decl,
            ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(export)) => &export.decl,
            ModuleItem::ModuleDecl(ModuleDecl::Import(import)) => {
                if import.type_only {
                    continue;
                }
                for spec in &import.specifiers {
                    let (local, imported) = match spec {
                        swc_ecma_ast::ImportSpecifier::Named(named) if !named.is_type_only => {
                            let imported = match &named.imported {
                                Some(swc_ecma_ast::ModuleExportName::Ident(ident)) => {
                                    ident.sym.to_string()
                                }
                                Some(swc_ecma_ast::ModuleExportName::Str(text)) => {
                                    text.value.to_string_lossy().into_owned()
                                }
                                None => named.local.sym.to_string(),
                            };
                            (named.local.sym.to_string(), imported)
                        }
                        swc_ecma_ast::ImportSpecifier::Default(default) => {
                            (default.local.sym.to_string(), DEFAULT_EXPORT.to_string())
                        }
                        // A namespace binds a module, not a function, and a
                        // type-only name binds no value at all.
                        _ => continue,
                    };
                    imports.insert(
                        local,
                        (import.src.value.to_string_lossy().into_owned(), imported),
                    );
                }
                continue;
            }
            // `export default listRecentParcels` republishes a binding this
            // same walk answers under its own name; `export default () => …`
            // and `export default function () {}` are the function itself.
            ModuleItem::ModuleDecl(ModuleDecl::ExportDefaultDecl(export))
                if name == DEFAULT_EXPORT =>
            {
                return match &export.decl {
                    DefaultDecl::Fn(function) => declared(function.function.span),
                    _ => None,
                };
            }
            ModuleItem::ModuleDecl(ModuleDecl::ExportDefaultExpr(export))
                if name == DEFAULT_EXPORT =>
            {
                return declared(function_literal_span(unwrap_expr(&export.expr))?);
            }
            _ => continue,
        };
        match decl {
            Decl::Fn(function) if function.ident.sym.as_ref() == name => {
                return declared(function.function.span);
            }
            Decl::Var(var) => {
                for declarator in &var.decls {
                    let Pat::Ident(ident) = &declarator.name else {
                        continue;
                    };
                    if ident.id.sym.as_ref() != name {
                        continue;
                    }
                    let init = declarator.init.as_deref()?;
                    return declared(function_literal_span(unwrap_expr(init))?);
                }
            }
            _ => {}
        }
    }
    imports
        .remove(name)
        .map(|(specifier, imported)| NamedResolver::Imported {
            specifier,
            imported,
        })
}

fn prop_name(name: &PropName) -> Option<String> {
    match name {
        PropName::Ident(ident) => Some(ident.sym.to_string()),
        PropName::Str(string) => Some(string.value.to_string_lossy().into_owned()),
        _ => None,
    }
}

/// A root field the service's own schema says a property of this file
/// defines (carrick#1295): `kind`, `field` and the 1-based line of the
/// property's key, which [`resolver_anchor`] reads down to the resolver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootFieldClaim {
    pub kind: GraphqlOperationKind,
    pub field: String,
    pub line: u32,
}

/// The root fields the object literals of `content` define, keyed by the
/// service's schema (carrick#1295).
///
/// A schema built in code states, per object, which type its keys are the
/// fields of only through the library's own call (`kit.queryFields(...)`),
/// which no library-agnostic reader can name. The printed schema states it
/// instead: an object whose static keys are all fields of exactly ONE type in
/// `schema`, and that type a root operation type, is that type's fields
/// object. A property of it is claimed when all of these hold:
///
/// - The object is reached from a call that runs when the module loads,
///   through a value that came out of a package
///   ([`PackageValueReader::module_scope_package_calls`]), only through call
///   arguments, function bodies and their top-level returns, parentheses and
///   object property values. A request body built inside a handler
///   (`client.recall({ parcel: id })`) is never one.
/// - Its value reads as a field definition: a function, a call or config
///   object carrying a resolver ([`ResolverAnchor::Function`], or
///   [`ResolverAnchor::Unresolvable`] when the structure is there and the
///   function is not), or a name that leads to a function or an import. A
///   literal (`crates: true`), a bare member and a name bound to anything
///   else define no field.
///
/// An object that is a root's fields object is not read further: its values
/// are field definitions, and the objects inside them (arguments, configs,
/// query shapes) are not fields objects.
pub fn root_field_claims(
    file_path: &Path,
    content: &str,
    schema: &SdlTypeFields,
    reader: &mut PackageValueReader,
) -> Vec<RootFieldClaim> {
    root_field_claims_per_schema(
        file_path,
        content,
        &[schema],
        ClaimReading::Declared,
        reader,
    )
    .pop()
    .unwrap_or_default()
}

/// How [`root_field_claims_per_schema`] reads a schema's fields objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimReading {
    /// A schema the service states it serves (declared or its own SDL): the
    /// rules of [`root_field_claims`].
    Declared,
    /// A committed printed schema the scan asks the code about
    /// (carrick#5307). Nothing states the service serves it, so a property
    /// counts only as a SERVER's definition of a root field
    /// ([`ClaimWalk::server_definition`]); and since a print can lag the code,
    /// a fields object may hold keys the print lacks
    /// ([`ClaimWalk::root_fields_object`]).
    Printed,
}

/// [`root_field_claims`] keyed on each of `schemas` in turn, with the file
/// parsed once: one list of claims per schema, in order (carrick#5307 asks
/// every committed schema of the repository of one file).
pub fn root_field_claims_per_schema(
    file_path: &Path,
    content: &str,
    schemas: &[&SdlTypeFields],
    reading: ClaimReading,
    reader: &mut PackageValueReader,
) -> Vec<Vec<RootFieldClaim>> {
    let mut per_schema = vec![Vec::new(); schemas.len()];
    if schemas.iter().all(|schema| schema.roots.is_empty()) {
        return per_schema;
    }
    let Some((source_map, module)) =
        crate::swc_scanner::parse_standalone_module(file_path, content)
    else {
        return per_schema;
    };
    let calls = reader.module_scope_package_calls(file_path, &module);
    if calls.is_empty() {
        return per_schema;
    }
    for (schema, claims) in schemas.iter().zip(per_schema.iter_mut()) {
        if schema.roots.is_empty() {
            continue;
        }
        let mut walk = ClaimWalk {
            file_path,
            content,
            schema,
            reading,
            reader: &mut *reader,
            source_map: source_map.clone(),
            named: HashMap::new(),
            claims: Vec::new(),
        };
        for call in &calls {
            walk.call_arguments(call);
        }
        *claims = walk.claims;
    }
    per_schema
}

struct ClaimWalk<'a> {
    file_path: &'a Path,
    content: &'a str,
    schema: &'a SdlTypeFields,
    reading: ClaimReading,
    reader: &'a mut PackageValueReader,
    source_map: Lrc<SourceMap>,
    /// Binding name -> whether it leads to a function or an import.
    named: HashMap<String, bool>,
    claims: Vec<RootFieldClaim>,
}

impl ClaimWalk<'_> {
    fn call_arguments(&mut self, call: &CallExpr) {
        for ExprOrSpread { spread, expr } in &call.args {
            if spread.is_none() {
                self.reach(expr, None);
            }
        }
    }

    /// Read `expr` for the objects it reaches. `under` is the key of the
    /// object property `expr` is the value of, when it is one.
    fn reach(&mut self, expr: &Expr, under: Option<&str>) {
        match unwrap_expr(expr) {
            Expr::Object(object) => self.object(object, under),
            Expr::Call(call) => self.call_arguments(call),
            Expr::Arrow(arrow) => match &*arrow.body {
                ArrowFunctionBody::Expr(body) => self.reach(body, None),
                ArrowFunctionBody::FunctionBody(block) => self.returns(&block.stmts),
            },
            Expr::Fn(function) => {
                if let Some(body) = &function.function.body {
                    self.returns(&body.stmts);
                }
            }
            _ => {}
        }
    }

    /// A function body's own `return` values; nested blocks and functions
    /// are not read.
    fn returns(&mut self, statements: &[Stmt]) {
        for statement in statements {
            if let Stmt::Return(ReturnStmt { arg: Some(arg), .. }) = statement {
                self.reach(arg, None);
            }
        }
    }

    fn object(&mut self, object: &ObjectLit, under: Option<&str>) {
        let keyed: Vec<(String, &Prop)> = object
            .props
            .iter()
            .filter_map(|prop| match prop {
                PropOrSpread::Prop(prop) => static_key(prop).map(|key| (key, &**prop)),
                PropOrSpread::Spread(_) => None,
            })
            .collect();
        if keyed.is_empty() {
            return;
        }
        let Some(kind) = self.root_fields_object(&keyed, under) else {
            for (key, prop) in keyed {
                if let Prop::KeyValue(kv) = prop {
                    self.reach(&kv.value, Some(&key));
                }
            }
            return;
        };
        for (field, prop) in keyed {
            let defines = match self.reading {
                ClaimReading::Declared => self.defines_a_field(prop),
                // A key the print lacks is a field added in code since the
                // schema was printed (carrick#5307): not stated here.
                ClaimReading::Printed => {
                    self.schema.root_declares(kind, &field)
                        && self.server_definition(prop, under, kind)
                }
            };
            if !defines {
                continue;
            }
            let key_span = match prop {
                Prop::KeyValue(kv) => kv.key.span(),
                Prop::Method(method) => method.key.span(),
                other => other.span(),
            };
            self.claims.push(RootFieldClaim {
                kind,
                field,
                line: self.source_map.lookup_char_pos(key_span.lo).line as u32,
            });
        }
    }

    /// The root kind `keyed` is the fields object of: every key is a field of
    /// that one root type. Reading a printed schema (carrick#5307), a print
    /// made before the code gained a field also holds: the keys the schema
    /// declares anywhere are all fields of that one root type and outnumber
    /// the other keys, and every other key's value is a server's field
    /// definition.
    fn root_fields_object(
        &mut self,
        keyed: &[(String, &Prop)],
        under: Option<&str>,
    ) -> Option<GraphqlOperationKind> {
        let schema = self.schema;
        if let Some(kind) = schema.sole_root_holding(keyed.iter().map(|(key, _)| key.as_str())) {
            return Some(kind);
        }
        if self.reading == ClaimReading::Declared {
            return None;
        }
        let (known, unprinted): (Vec<_>, Vec<_>) =
            keyed.iter().partition(|(key, _)| schema.declares(key));
        // Printed keys must be the larger part: an object of other things that
        // shares one name with a root field (an RPC router's `health`
        // procedure) is not a fields object.
        if unprinted.is_empty() || unprinted.len() >= known.len() {
            return None;
        }
        let kind = schema.sole_root_holding(known.iter().map(|(key, _)| key.as_str()))?;
        unprinted
            .iter()
            .all(|(_, prop)| self.server_definition(prop, under, kind))
            .then_some(kind)
    }

    /// Whether a property of a root's fields object is a SERVER's definition
    /// of that root field, in the two shapes a GraphQL server is handed
    /// (carrick#5307), with no library named:
    ///
    /// - a field config carrying a `resolve` property, the GraphQL reference
    ///   implementation's field-config vocabulary that schema builders mirror
    ///   (`t.field({ resolve })`, `{ type, resolve }`), written in the value
    ///   or in a call's arguments ([`carries_resolve`]);
    /// - a resolver map: the fields object is the value of a key that names
    ///   the root type itself (`Query: { … }`), and the property's value is a
    ///   function this repo declares: a literal, a method, a module-scope
    ///   function of this file, or one import hop to a module of this repo
    ///   that declares it.
    ///
    /// A client's operation-keyed wrapper (`rates: build.query({ query })`)
    /// carries no `resolve` and sits under no root type's name, and a
    /// permissions map keyed by root type (`Query: { widgets: allow }`) holds
    /// values out of a package, so neither defines a field.
    fn server_definition(
        &mut self,
        prop: &Prop,
        under: Option<&str>,
        kind: GraphqlOperationKind,
    ) -> bool {
        if let Prop::KeyValue(kv) = prop
            && carries_resolve(unwrap_expr(&kv.value), CALL_DEPTH)
        {
            return true;
        }
        if under.is_none_or(|name| self.schema.roots.get(name) != Some(&kind)) {
            return false;
        }
        match anchor_from_prop(prop) {
            ResolverAnchor::Function { .. } => true,
            ResolverAnchor::Named(name) => {
                match named_resolver(self.file_path, self.content, &name) {
                    Some(NamedResolver::Declared { .. }) => true,
                    Some(NamedResolver::Imported {
                        specifier,
                        imported,
                    }) => self.reader.imports_a_declared_function(
                        self.file_path,
                        &specifier,
                        &imported,
                    ),
                    None => false,
                }
            }
            ResolverAnchor::Unresolvable | ResolverAnchor::Absent => false,
        }
    }
}

/// Whether `value` is a field config carrying a `resolve` property, or a call
/// with one among its arguments, read through up to `depth` nested calls.
fn carries_resolve(value: &Expr, depth: usize) -> bool {
    match value {
        Expr::Object(object) => object.props.iter().any(|prop| {
            matches!(prop, PropOrSpread::Prop(prop) if static_key(prop).as_deref() == Some("resolve"))
        }),
        Expr::Call(call) if depth > 0 => call
            .args
            .iter()
            .any(|ExprOrSpread { expr, .. }| carries_resolve(unwrap_expr(expr), depth - 1)),
        _ => false,
    }
}

impl ClaimWalk<'_> {
    /// Whether a property of a root's fields object reads as a field
    /// definition.
    fn defines_a_field(&mut self, prop: &Prop) -> bool {
        match anchor_from_prop(prop) {
            ResolverAnchor::Function { .. } => true,
            // Structure found and its function not: a call or a config object
            // carrying the resolver (`t.field({ resolve: store.run })`). A bare
            // member (`crates: store.list`) is a value, not a definition.
            ResolverAnchor::Unresolvable => matches!(
                prop,
                Prop::KeyValue(kv) if matches!(unwrap_expr(&kv.value), Expr::Call(_) | Expr::Object(_))
            ),
            ResolverAnchor::Named(name) => {
                let (file_path, content) = (self.file_path, self.content);
                *self
                    .named
                    .entry(name)
                    .or_insert_with_key(|name| named_resolver(file_path, content, name).is_some())
            }
            ResolverAnchor::Absent => false,
        }
    }
}

/// A property's key when it is written as a name or a string.
fn static_key(prop: &Prop) -> Option<String> {
    match prop {
        Prop::KeyValue(kv) => prop_name(&kv.key),
        Prop::Method(method) => prop_name(&method.key),
        Prop::Getter(getter) => prop_name(&getter.key),
        Prop::Setter(setter) => prop_name(&setter.key),
        Prop::Shorthand(ident) => Some(ident.sym.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn at(content: &str, line: u32) -> ResolverAnchor {
        resolver_anchor(&PathBuf::from("schema.ts"), content, line)
    }

    /// The bytes an anchor names, so a test reads the function it points at.
    fn text<'a>(content: &'a str, anchor: &ResolverAnchor) -> &'a str {
        let ResolverAnchor::Function { lo, hi } = anchor else {
            panic!("expected a function anchor, got {anchor:?}");
        };
        let base = crate::swc_scanner::SWC_SPAN_BASE as usize;
        &content[*lo as usize - base..*hi as usize - base]
    }

    const BUILDER_FIELDS: &str = "\
import { kit } from '../kit.ts';
import { findParcel, listParcels, listRecentParcels } from './store.ts';

// Colis — lecture (multi-byte text above every site, so byte and UTF-16 units differ below)
kit.queryFields((t) => ({
  parcels: t.field({
    type: ['Parcel'],
    resolve: () => listParcels(),
  }),
  parcel: t.field({
    type: 'Parcel',
    nullable: true,
    args: { id: t.arg.id({ required: true }) },
    resolve: async (_root, args) => findParcel(String(args.id)),
  }),
  heaviestParcel: t.field({
    type: 'Parcel',
    validate: (_args: unknown) => true,
    resolve: () => listParcels()[0],
  }),
  recentParcels: t.field({
    type: ['Parcel'],
    resolve: listRecentParcels,
  }),
}));
";

    /// The field line names the field; the anchor is the `resolve` arrow
    /// several lines below it, in BYTE units (the em dash above shifts UTF-16
    /// positions, and this span must not move with them).
    #[test]
    fn a_field_property_anchors_its_resolve_function() {
        let anchor = at(BUILDER_FIELDS, 6);
        assert_eq!(text(BUILDER_FIELDS, &anchor), "() => listParcels()");
        let anchor = at(BUILDER_FIELDS, 10);
        assert_eq!(
            text(BUILDER_FIELDS, &anchor),
            "async (_root, args) => findParcel(String(args.id))",
            "an async arrow's span starts at `async`"
        );
    }

    /// Two function-valued properties: `resolve` is the resolver, whatever
    /// the other is called.
    #[test]
    fn resolve_wins_over_another_function_valued_property() {
        let anchor = at(BUILDER_FIELDS, 16);
        assert_eq!(text(BUILDER_FIELDS, &anchor), "() => listParcels()[0]");
    }

    /// A resolver passed by name is a binding for the caller to follow, and
    /// the name is the one the SOURCE writes — never the field's own name,
    /// which is what the model reports as the resolver function.
    #[test]
    fn an_identifier_resolver_names_its_binding() {
        assert_eq!(
            at(BUILDER_FIELDS, 21),
            ResolverAnchor::Named("listRecentParcels".to_string())
        );
    }

    /// A member expression names a property of a value this pass cannot
    /// evaluate, and a name passed as a field call's ARGUMENT is a config or
    /// a wrapper rather than the resolver. Both send nothing: following the
    /// wrapper would type the field with the wrapper's return.
    #[test]
    fn a_member_or_an_argument_name_is_unresolvable() {
        let content = "\
kit.queryFields((t) => ({
  archived: t.field({
    type: ['Parcel'],
    resolve: store.listArchived,
  }),
  scoped: t.field(withScope, {
    type: ['Parcel'],
  }),
  configured: t.field(archivedFieldConfig),
}));

export function withScope(): string {
  return 'scope';
}
";
        assert_eq!(at(content, 2), ResolverAnchor::Unresolvable);
        assert_eq!(at(content, 6), ResolverAnchor::Unresolvable);
        assert_eq!(at(content, 9), ResolverAnchor::Unresolvable);
    }

    /// The model pointed at the `resolve:` line itself.
    #[test]
    fn the_resolve_line_anchors_the_same_function() {
        let anchor = at(BUILDER_FIELDS, 8);
        assert_eq!(text(BUILDER_FIELDS, &anchor), "() => listParcels()");
    }

    /// The builder callback starts on line 5 and is a call argument: it is
    /// not a resolver, and a line with no field property and no declaration
    /// leaves the caller its line-only anchor.
    #[test]
    fn a_builder_callback_line_is_absent() {
        assert_eq!(at(BUILDER_FIELDS, 5), ResolverAnchor::Absent);
        assert_eq!(at(BUILDER_FIELDS, 3), ResolverAnchor::Absent);
    }

    /// `type: ['Parcel']` is a property on its line whose value is a literal:
    /// not a field definition, so the line-only anchor is kept.
    #[test]
    fn a_config_literal_line_is_absent() {
        assert_eq!(at(BUILDER_FIELDS, 7), ResolverAnchor::Absent);
    }

    /// Same-line resolver: the outermost property on the line is read inward
    /// to the resolver, not to the builder callback that also starts there.
    #[test]
    fn a_one_line_field_reads_inward_to_its_resolver() {
        let content = "\
kit.queryType({
  fields: (t) => ({
    health: t.string({ resolve: () => 'ok' }),
  }),
});
";
        assert_eq!(text(content, &at(content, 3)), "() => 'ok'");
    }

    /// graphql-js field config: an object value with a method shorthand, and
    /// a resolver map whose property value IS the function.
    #[test]
    fn object_configs_and_resolver_maps_anchor_their_functions() {
        let content = "\
const Query = new GraphQLObjectType({
  name: 'Query',
  fields: {
    orders: {
      type: new GraphQLList(Order),
      resolve(_parent, _args, ctx) { return ctx.orders; },
    },
  },
});
const resolvers = {
  Query: {
    users: async (_parent: unknown, _args: unknown, ctx: Ctx) => ctx.users(),
    accounts,
    invoices: resolveInvoices,
  },
};
";
        assert_eq!(
            text(content, &at(content, 4)),
            "resolve(_parent, _args, ctx) { return ctx.orders; }",
            "a method shorthand's function span carries its name"
        );
        assert_eq!(
            text(content, &at(content, 12)),
            "async (_parent: unknown, _args: unknown, ctx: Ctx) => ctx.users()"
        );
        assert_eq!(
            at(content, 13),
            ResolverAnchor::Named("accounts".to_string()),
            "a resolver-map shorthand names the binding its key is"
        );
        assert_eq!(
            at(content, 14),
            ResolverAnchor::Named("resolveInvoices".to_string()),
            "a resolver-map entry whose value IS a name names that binding"
        );
    }

    /// Named resolvers: a function declaration, an arrow binding, a class
    /// method. Each is anchored at its own function.
    #[test]
    fn declared_functions_on_the_line_are_anchored() {
        let content = "\
export async function orders(): Promise<Order[]> {
  return [];
}
export const users = async (): Promise<User[]> => [];
class OrderResolver {
  @Query(() => [Order])
  orders(): Order[] {
    return [];
  }
}
";
        assert_eq!(
            text(content, &at(content, 1)),
            "async function orders(): Promise<Order[]> {\n  return [];\n}",
            "a declaration's function span carries the keyword and name"
        );
        assert_eq!(
            text(content, &at(content, 4)),
            "async (): Promise<User[]> => []"
        );
        assert_eq!(
            text(content, &at(content, 7)),
            "@Query(() => [Order])\n  orders(): Order[] {\n    return [];\n  }",
            "a class method's span carries its decorators, as the sidecar's node does"
        );
    }

    /// A file that does not parse states nothing.
    #[test]
    fn an_unparseable_file_is_absent() {
        assert_eq!(at("const = ;;; {{{", 1), ResolverAnchor::Absent);
    }

    fn binding(content: &str, name: &str) -> Option<NamedResolver> {
        named_resolver(&PathBuf::from("resolvers.ts"), content, name)
    }

    /// The bytes a declaration names, and the line it starts on.
    fn declared<'a>(content: &'a str, found: &Option<NamedResolver>) -> (&'a str, u32) {
        let Some(NamedResolver::Declared { lo, hi, line }) = found else {
            panic!("expected a declaration, got {found:?}");
        };
        let base = crate::swc_scanner::SWC_SPAN_BASE as usize;
        (&content[*lo as usize - base..*hi as usize - base], *line)
    }

    const DECLARING_MODULE: &str = "\
import { kit } from './kit.ts';
import { listArchived as archived } from './archive.ts';
import loadParcels from './loader.ts';
import type { Parcel } from './kit.ts';
import * as store from './store.ts';

// Colis — déclarations
export function listParcels(): Parcel[] {
  return [];
}

export const listRecentParcels = (): Parcel[] => [];

const PAGE_SIZE = 20;

export function wrap(): void {
  function listParcels(): string[] {
    return [];
  }
}

function countParcels(): number {
  return 0;
}
";

    /// A function declaration and an arrow binding at module scope are each
    /// found by name, spanned at the function itself.
    #[test]
    fn a_module_scope_declaration_answers_its_name() {
        let found = binding(DECLARING_MODULE, "listParcels");
        assert_eq!(
            declared(DECLARING_MODULE, &found),
            ("function listParcels(): Parcel[] {\n  return [];\n}", 8)
        );
        let found = binding(DECLARING_MODULE, "listRecentParcels");
        assert_eq!(
            declared(DECLARING_MODULE, &found),
            ("(): Parcel[] => []", 12)
        );
        // A resolver used in the file that declares it need not be exported.
        let found = binding(DECLARING_MODULE, "countParcels");
        assert_eq!(
            declared(DECLARING_MODULE, &found),
            ("function countParcels(): number {\n  return 0;\n}", 22)
        );
    }

    /// An imported name reports the module to ask next and the name that
    /// module publishes it under, so a renaming import resolves through the
    /// EXPORTED name rather than the local one.
    #[test]
    fn an_imported_name_reports_the_module_to_ask() {
        assert_eq!(
            binding(DECLARING_MODULE, "archived"),
            Some(NamedResolver::Imported {
                specifier: "./archive.ts".to_string(),
                imported: "listArchived".to_string(),
            })
        );
        assert_eq!(
            binding(DECLARING_MODULE, "loadParcels"),
            Some(NamedResolver::Imported {
                specifier: "./loader.ts".to_string(),
                imported: DEFAULT_EXPORT.to_string(),
            })
        );
    }

    /// Names that bind no function this pass can reach: a namespace (a
    /// module, not a function), a type-only import, a constant, a name
    /// declared only inside another function, and a name the module neither
    /// declares nor imports.
    #[test]
    fn a_name_binding_no_reachable_function_is_none() {
        for name in ["store", "Parcel", "PAGE_SIZE", "unknownResolver"] {
            assert_eq!(binding(DECLARING_MODULE, name), None, "{name}");
        }
        let found = binding(DECLARING_MODULE, "listParcels");
        assert_eq!(
            declared(DECLARING_MODULE, &found).1,
            8,
            "the module-scope declaration, never the same name nested in `wrap`"
        );
    }

    /// A default export is reachable under the name the export table
    /// publishes it as, whether it is written as a declaration or a literal.
    #[test]
    fn a_default_export_answers_under_its_published_name() {
        let content = "export default function (): number {\n  return 1;\n}\n";
        assert_eq!(
            declared(content, &binding(content, DEFAULT_EXPORT)),
            ("function (): number {\n  return 1;\n}", 1)
        );
        let content = "export default (): number => 1;\n";
        assert_eq!(
            declared(content, &binding(content, DEFAULT_EXPORT)),
            ("(): number => 1", 1)
        );
        let content = "const resolve = (): number => 1;\nexport default resolve;\n";
        assert_eq!(
            binding(content, DEFAULT_EXPORT),
            None,
            "a default export that republishes a binding is one hop too far"
        );
    }

    // ---- root_field_claims (carrick#1295) ----

    const CRATE_SCHEMA: &str = "\
type Query {
  crate(id: ID!): Crate
  crates: [Crate!]!
  health: String!
}

type Mutation {
  sealCrate(id: ID!): Crate!
  relabelCrate(id: ID!, label: String!): Crate!
}

type Crate {
  id: ID!
  label: String!
  crate: Crate
}
";

    /// `(kind field, line)` for every claim the reader makes on `content`.
    fn claims(content: &str) -> Vec<(String, u32)> {
        claims_reading(content, ClaimReading::Declared)
    }

    /// The claims read as a printed schema the scan asks about (carrick#5307).
    fn printed_claims(content: &str) -> Vec<(String, u32)> {
        claims_reading(content, ClaimReading::Printed)
    }

    fn claims_reading(content: &str, reading: ClaimReading) -> Vec<(String, u32)> {
        let schema = crate::graphql::extract_from_document_text(
            CRATE_SCHEMA,
            &PathBuf::from("schema.graphql"),
            1,
        )
        .schema_types;
        let mut reader = PackageValueReader::new(None);
        root_field_claims_per_schema(
            &PathBuf::from("crates.ts"),
            content,
            &[&schema],
            reading,
            &mut reader,
        )
        .pop()
        .unwrap_or_default()
        .into_iter()
        .map(|claim| (format!("{:?} {}", claim.kind, claim.field), claim.line))
        .collect()
    }

    fn at_lines(items: &[(&str, u32)]) -> Vec<(String, u32)> {
        items
            .iter()
            .map(|(field, line)| (field.to_string(), *line))
            .collect()
    }

    /// (a) A keyed builder's fields object claims each field at its property.
    #[test]
    fn a_root_fields_object_claims_each_field_at_its_property() {
        let content = "\
import { kit } from '@example/kit';
import { listCrates } from './store';

kit.queryFields((t) => ({
  crate: t.field({
    type: 'Crate',
    resolve: (_root, args) => ({ id: args.id }),
  }),
  crates: t.field({
    type: ['Crate'],
    resolve: listCrates,
  }),
}));
";
        assert_eq!(
            claims(content),
            at_lines(&[("Query crate", 5), ("Query crates", 9)])
        );
    }

    /// carrick#5307: reading a printed schema, a field the code gained since
    /// the print does not hide the printed fields beside it, and is not
    /// claimed. A schema the service states it serves is read as before: an
    /// unprinted key makes the object no fields object.
    #[test]
    fn a_fields_object_with_one_unprinted_key_claims_its_printed_fields() {
        let content = "\
import { kit } from '@example/kit';

kit.queryFields((t) => ({
  crates: t.field({ resolve: () => [] }),
  health: t.string({ resolve: () => 'ok' }),
  crateCount: t.int({ resolve: () => 0 }),
}));
";
        assert_eq!(
            printed_claims(content),
            at_lines(&[("Query crates", 4), ("Query health", 5)])
        );
        assert_eq!(
            claims(content),
            Vec::new(),
            "a declared schema reads as on main"
        );
    }

    /// carrick#5307: an object of other things that shares one name with a
    /// root field (an RPC router's `health` procedure) is no fields object.
    #[test]
    fn an_object_mostly_of_unprinted_keys_claims_nothing() {
        let content = "\
import { kit } from '@example/kit';

export const appRouter = kit.router({
  health: kit.procedure.query(() => 'ok'),
  processDocument: kit.procedure.mutation(() => 'done'),
});
";
        assert_eq!(printed_claims(content), Vec::new());
    }

    /// carrick#5307: the tie, as many unprinted keys as printed ones, is no
    /// fields object.
    #[test]
    fn as_many_unprinted_keys_as_printed_ones_claims_nothing() {
        let content = "\
import { kit } from '@example/kit';

kit.queryFields((t) => ({
  crates: t.field({ resolve: () => [] }),
  health: t.string({ resolve: () => 'ok' }),
  crateCount: t.int({ resolve: () => 0 }),
  crateLabels: t.field({ resolve: () => [] }),
}));
";
        assert_eq!(printed_claims(content), Vec::new());
    }

    /// carrick#5307: a client's operation-keyed wrapper, whose keys happen
    /// to be every root field of a printed schema, defines none of them: it
    /// carries no `resolve` and sits under no root type's name.
    #[test]
    fn a_client_wrapper_keyed_by_root_fields_defines_none_of_them() {
        let content = "\
import { createClient } from '@example/fetch';

export const crateApi = createClient({
  endpoints: (build) => ({
    crates: build.query({ query: () => '/crates' }),
    crate: build.query({ query: (id: string) => `/crates/${id}` }),
    health: build.query({ query: () => '/health' }),
  }),
});
";
        assert_eq!(printed_claims(content), Vec::new());
        assert_eq!(
            claims(content).len(),
            3,
            "a declared schema still reads the wrapper as main does"
        );
    }

    /// carrick#5307: a permissions map keyed by root type holds values out
    /// of a package, not resolvers; a resolver map of functions this file
    /// declares defines its fields.
    #[test]
    fn a_root_type_keyed_map_defines_a_field_only_with_a_declared_function() {
        let permissions = "\
import { allow, shield } from '@example/guard';

export const permissions = shield({
  Query: { crates: allow, health: allow },
});
";
        assert_eq!(printed_claims(permissions), Vec::new());
        let resolvers = "\
import { makeSchema } from '@example/server';

function listCrates() {
  return [];
}

export const schema = makeSchema({
  resolvers: {
    Query: {
      crates: listCrates,
      health: () => 'ok',
    },
  },
});
";
        assert_eq!(
            printed_claims(resolvers),
            at_lines(&[("Query crates", 10), ("Query health", 11)])
        );
    }

    /// (b) A fields callback inside a config object is reached too.
    #[test]
    fn a_fields_callback_in_a_config_object_claims_its_fields() {
        let content = "\
import { kit } from '@example/kit';

kit.queryType({
  fields: (t) => ({
    health: t.string({ resolve: () => 'ok' }),
  }),
});
";
        assert_eq!(claims(content), at_lines(&[("Query health", 5)]));
    }

    /// (c) An object built inside a function body is not a fields object,
    /// whatever its keys are.
    #[test]
    fn an_object_inside_a_function_body_claims_nothing() {
        let content = "\
import { kit } from '@example/kit';

export function register() {
  kit.queryFields(() => ({ crates: () => [] }));
}
";
        assert_eq!(claims(content), at_lines(&[]));
    }

    /// (d) A property whose value is a literal or a plain data object
    /// defines no field.
    #[test]
    fn literal_and_data_values_claim_nothing() {
        let content = "\
import { kit } from '@example/kit';

kit.select({ crates: true });
kit.select({ crates: { select: { id: true } } });
";
        assert_eq!(claims(content), at_lines(&[]));
    }

    /// (e) Keys that two types declare are ambiguous between them.
    #[test]
    fn keys_two_types_declare_claim_nothing() {
        let content = "\
import { kit } from '@example/kit';

kit.resolvers({ crate: (x: unknown) => x });
";
        assert_eq!(claims(content), at_lines(&[]));
    }

    /// (f) A non-root type's fields object claims nothing.
    #[test]
    fn a_non_root_fields_object_claims_nothing() {
        let content = "\
import { kit } from '@example/kit';

kit.objectType('Crate', {
  fields: (t) => ({
    id: t.exposeID('id'),
    label: t.exposeString('label'),
    crate: t.field({ type: 'Crate', resolve: (c) => c }),
  }),
});
";
        assert_eq!(claims(content), at_lines(&[]));
    }

    /// (g) A field call whose resolver is a member the reader cannot follow
    /// is still a field definition.
    #[test]
    fn a_field_call_with_a_member_resolver_claims_the_field() {
        let content = "\
import { kit } from '@example/kit';
import * as store from './store';

kit.mutationFields((t) => ({
  sealCrate: t.field({
    type: 'Crate',
    resolve: store.run,
  }),
}));
";
        assert_eq!(claims(content), at_lines(&[("Mutation sealCrate", 5)]));
    }

    /// (h) A name bound to an object, not a function, defines no field; nor
    /// does a bare member.
    #[test]
    fn a_name_bound_to_an_object_or_a_bare_member_claims_nothing() {
        let content = "\
import { kit } from '@example/kit';
import * as store from './store';

const crateShape = { id: true };

kit.select({ crates: crateShape });
kit.select({ health: store.health });
";
        assert_eq!(claims(content), at_lines(&[]));
    }

    /// A call through a value of this module's own making is not a schema
    /// builder's.
    #[test]
    fn a_call_through_a_local_value_claims_nothing() {
        let content = "\
const kit = { queryFields: (f: unknown) => f };

kit.queryFields(() => ({ crates: () => [] }));
";
        assert_eq!(claims(content), at_lines(&[]));
    }
}
