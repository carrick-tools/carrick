//! What a GraphQL operation selects, and the fields it selects that the schema
//! it is sent to does not declare.
//!
//! A GraphQL server validates every operation against its schema before it
//! runs it, and a field the schema does not declare on the type it is selected
//! on fails the whole operation (the specification's field selection rule).
//! That is decided by two texts alone, the schema's type definitions and the
//! operation's selection set, so no compiler type takes part. It has to be read
//! here because the type check cannot see it, twice over:
//!
//! - a code-first schema's resolver returns its backing record, which can hold
//!   a member the schema no longer exposes (carrick#1875), so the producer's
//!   type still has the field;
//! - a client's generated result type marks every nullable field optional
//!   (`field?: T | null`), so a producer type without the field still
//!   satisfies it.
//!
//! The answer is a fact only when the schema the scan read is the whole schema
//! the server serves. [`PartialSchema`] says when it may not be (a printed
//! code-first schema is never taken as whole: it can be stale), and a
//! doubt is carried beside the fields rather than dropped: the pair is then
//! not judged compatible either (`Analyzer::set_pair_outcomes`).
//!
//! Fail closed throughout: a parent type the schema does not define as an
//! object or interface type has its direct fields left unread (a union's
//! members are read through its inline fragments), and a fragment spread whose
//! definition the document does not hold is not read.

use std::collections::{BTreeSet, HashMap, HashSet};

use graphql_parser::query;
use graphql_parser::schema;
use serde::{Deserialize, Serialize};

use crate::graphql::Leaf;
use crate::operation::GraphqlOperationKind;

/// What one field's selection set asks for, as the document states it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionSet {
    /// Fields selected directly, by their schema name (an alias names the
    /// result key, not the field).
    pub fields: Vec<SelectedField>,
    /// Selections that apply on a type: inline fragments, and fragment spreads
    /// read through to their definition. `None` is an inline fragment with no
    /// type condition, which applies on the parent type.
    pub on_types: Vec<(Option<String>, SelectionSet)>,
    /// `Some(fragment name)` on the set a named spread was read through;
    /// `None` for an inline fragment and for a field's own set.
    pub spread: Option<String>,
    /// Spreads written in this set that were not read: the document holds no
    /// such fragment, or the fragment is already being expanded.
    pub unread_spreads: Vec<String>,
    /// A field, inline fragment or spread written directly in this set
    /// carries a directive. For the set a spread reads it is also true when
    /// the fragment definition carries one, and a root field's own directives
    /// are folded into its set.
    pub directives: bool,
}

/// One selected field and what it selects in turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedField {
    pub name: String,
    /// The alias as written; `None` when the field is selected by its name.
    pub alias: Option<String>,
    pub selection: SelectionSet,
}

/// A field an operation selects on a type whose schema does not declare it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UndeclaredField {
    pub on_type: String,
    pub field: String,
}

/// Why the schema an operation was read against may not be the whole schema
/// its server serves. Any of these makes the reading a doubt, never a break.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartialSchema {
    /// The repository serves more than one schema file, so a server may
    /// compose several of them, or the operation may go to another one.
    SeveralSchemas,
    /// The schema file is one a service names in `graphqlSchemas`, the
    /// setting for a schema printed from a code-first server (carrick#1099),
    /// or the reading service builds a schema in code, so any schema file it
    /// serves may be a copy printed from that code (carrick#3200). The server builds its schema from code, so a printed file can be stale
    /// against it: a field the code still declares may be missing from the
    /// file.
    PrintedFromCode,
    /// The schema names, extends or roots its operations in a type it does
    /// not define, so the rest of it is written somewhere else.
    TypesDefinedElsewhere,
    /// The schema applies a directive it does not define and the
    /// specification does not either, as one part of a composed (federated or
    /// stitched) schema does.
    ComposedSchema,
    /// The repository's source states schema text for a type the operation
    /// reads, which a server can add to the schema file when it builds the
    /// schema at runtime.
    SchemaTextInSource,
    /// The repository's source files could not be listed, so schema text in
    /// them could not be ruled out.
    SourcesUnread,
}

impl PartialSchema {
    /// The sentence a doubt is stated in, for a pair it leaves unverifiable.
    pub fn sentence(self) -> &'static str {
        match self {
            PartialSchema::SeveralSchemas => {
                "the repository serves more than one GraphQL schema, so the one read may not be \
                 the whole schema this operation is sent to"
            }
            PartialSchema::PrintedFromCode => {
                "the server is code-first, so this file may be a stale export of its schema"
            }
            PartialSchema::TypesDefinedElsewhere => {
                "the schema read refers to types it does not define, so it is not the whole schema"
            }
            PartialSchema::ComposedSchema => {
                "the schema read applies directives it does not define, as one part of a \
                 federated or stitched schema does"
            }
            PartialSchema::SchemaTextInSource => {
                "the repository's source also states schema text for a type this operation \
                 reads, which a server can add when it builds its schema"
            }
            PartialSchema::SourcesUnread => {
                "the repository's source files could not be listed to rule out schema text in them"
            }
        }
    }
}

/// What an operation's row selects that its schema does not declare, carried
/// on the GraphQL call row (`calls[].undeclared_selection`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndeclaredSelection {
    /// The fields, sorted and deduplicated.
    pub fields: Vec<UndeclaredField>,
    /// The repository-relative schema file they were read against.
    pub schema: String,
    /// Why that schema may not be the whole schema served; absent when the
    /// scan holds it whole, which is when the fields are a break.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<PartialSchema>,
    /// What this operation selects whose declared type a PR may change. Read
    /// on a PR run only and never written to the index
    /// ([`Self::states_something`]).
    #[serde(skip)]
    pub types: SelectedTypes,
    /// The PR's fork-point copy of `schema` was read and declares every field
    /// in `fields` (vacuously, when `fields` is empty). Set by
    /// `SchemaCatalogue::lift_changes_made_by_pr` on a PR run only; never
    /// written to the index.
    #[serde(skip)]
    pub base_declared: bool,
}

/// A leaf field an operation selects, with the named type the head schema
/// declares for it (list and non-null markers stripped).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SelectedLeaf {
    pub on_type: String,
    pub field: String,
    pub named: String,
}

/// A selected field whose named type differs between the schema file as the
/// PR's fork point held it and the file the PR leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetypedField {
    pub on_type: String,
    pub field: String,
    pub was: String,
    pub now: String,
}

/// The type half of a PR run's reading of one operation row
/// (`SchemaCatalogue::read_selected_types`, then
/// `SchemaCatalogue::lift_type_changes_made_by_pr`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectedTypes {
    /// Leaf fields the operation selects, as the head schema types them.
    pub leaves: Vec<SelectedLeaf>,
    /// Whether another schema or schema-stating source may also serve the
    /// operation: then a changed type in this file is not the whole answer.
    pub several_schemas: bool,
    /// The selected fields the PR retypes. Empty until the lift finds some.
    pub retyped: Vec<RetypedField>,
}

/// An `undeclared_selection` that states no undeclared field and no retyped
/// field is read-time scratch and is not written to the index.
pub fn states_nothing(selection: &Option<UndeclaredSelection>) -> bool {
    selection.as_ref().is_none_or(|s| !s.states_something())
}

impl UndeclaredSelection {
    /// Whether this row states a fact or a doubt about the operation: an
    /// undeclared field, or a retyped one. A row that holds only the types
    /// read from the head schema states neither.
    pub fn states_something(&self) -> bool {
        !self.fields.is_empty() || !self.types.retyped.is_empty()
    }

    /// Whether the break this row states is one the PR's own diff of its
    /// schema proves (carrick#4670): the fork-point copy declared what the
    /// operation selects, as the client reads it, so main had no break here.
    /// A selected field the PR retypes, beside no undeclared field the base
    /// copy lacked; or undeclared fields with no doubt, every one of which the
    /// base copy declared.
    pub fn decided_by_pr_diff(&self) -> bool {
        (!self.types.retyped.is_empty() && (self.fields.is_empty() || self.base_declared))
            || (self.partial.is_none() && !self.fields.is_empty() && self.base_declared)
    }

    /// The verdict's diagnostic for a pair whose selected fields the PR
    /// retypes in the schema it serves.
    pub fn retyped_sentence(&self) -> String {
        let fields = self
            .types
            .retyped
            .iter()
            .map(|f| {
                format!(
                    "`{}.{}` from `{}` to `{}`",
                    f.on_type, f.field, f.was, f.now
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "This PR changes {fields} in the schema `{}`. The operation selects the field(s) \
             and reads the old type.",
            self.schema
        )
    }

    /// The verdict's diagnostic for a pair this selection breaks.
    pub fn break_sentence(&self) -> String {
        let fields = self
            .fields
            .iter()
            .map(|f| format!("`{}.{}`", f.on_type, f.field))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "The operation selects {fields}, which the schema `{}` does not declare; a GraphQL \
             server rejects the whole operation.",
            self.schema
        )
    }

    /// Why a pair this selection may break stays unverifiable.
    pub fn doubt_sentence(&self, partial: PartialSchema) -> String {
        let fields = self
            .fields
            .iter()
            .map(|f| format!("`{}.{}`", f.on_type, f.field))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "The operation selects {fields}, which the schema `{}` does not declare, but {}.",
            self.schema,
            partial.sentence()
        )
    }
}

/// Fragment definitions of one document, by name.
pub type Fragments<'d> = HashMap<&'d str, &'d query::FragmentDefinition<'d, String>>;

/// Every fragment definition `document` holds.
pub fn fragments_of<'d>(document: &'d query::Document<'d, String>) -> Fragments<'d> {
    document
        .definitions
        .iter()
        .filter_map(|definition| match definition {
            query::Definition::Fragment(fragment) => Some((fragment.name.as_str(), fragment)),
            query::Definition::Operation(_) => None,
        })
        .collect()
}

/// The selection a parsed selection set states, fragment spreads read through
/// to the definitions in `fragments`.
pub fn read_selection_set(
    set: &query::SelectionSet<'_, String>,
    fragments: &Fragments<'_>,
) -> SelectionSet {
    read_set(set, fragments, &mut Vec::new())
}

fn read_set(
    set: &query::SelectionSet<'_, String>,
    fragments: &Fragments<'_>,
    expanding: &mut Vec<String>,
) -> SelectionSet {
    let mut out = SelectionSet::default();
    for item in &set.items {
        match item {
            query::Selection::Field(field) => {
                out.directives |= !field.directives.is_empty();
                out.fields.push(SelectedField {
                    name: field.name.clone(),
                    alias: field.alias.clone(),
                    selection: read_set(&field.selection_set, fragments, expanding),
                })
            }
            query::Selection::InlineFragment(inline) => {
                out.directives |= !inline.directives.is_empty();
                let condition = inline
                    .type_condition
                    .as_ref()
                    .map(|query::TypeCondition::On(name)| name.clone());
                out.on_types.push((
                    condition,
                    read_set(&inline.selection_set, fragments, expanding),
                ));
            }
            query::Selection::FragmentSpread(spread) => {
                // A spread the document does not define is not read, and a
                // fragment that spreads itself is read once; both are listed
                // so a reader that needs every field can tell.
                out.directives |= !spread.directives.is_empty();
                let Some(fragment) = fragments.get(spread.fragment_name.as_str()) else {
                    out.unread_spreads.push(spread.fragment_name.clone());
                    continue;
                };
                if expanding.contains(&spread.fragment_name) {
                    out.unread_spreads.push(spread.fragment_name.clone());
                    continue;
                }
                expanding.push(spread.fragment_name.clone());
                let query::TypeCondition::On(condition) = &fragment.type_condition;
                let mut selection = read_set(&fragment.selection_set, fragments, expanding);
                selection.spread = Some(spread.fragment_name.clone());
                selection.directives |= !fragment.directives.is_empty();
                expanding.pop();
                out.on_types.push((Some(condition.clone()), selection));
            }
        }
    }
    out
}

/// Scalars every schema has without defining them.
pub(crate) const BUILT_IN_SCALARS: &[&str] = &["Int", "Float", "String", "Boolean", "ID"];

/// Directives the specification defines, which a schema applies without
/// defining them.
const SPECIFIED_DIRECTIVES: &[&str] = &[
    "deprecated",
    "specifiedBy",
    "oneOf",
    "include",
    "skip",
    "defer",
    "stream",
];

/// One schema file's types, as far as selection validity reads them.
#[derive(Debug, Clone, Default)]
pub struct SchemaFile {
    /// Object and interface types, definitions and extensions together: name
    /// -> field name -> the field's named type, list and non-null markers
    /// stripped.
    composite: HashMap<String, HashMap<String, Leaf>>,
    /// Enum name -> its values in declaration order, extensions appended.
    enums: HashMap<String, Vec<String>>,
    /// Custom scalars the file defines.
    scalars: HashSet<String>,
    /// Names of the interface types the file defines or extends.
    interfaces: HashSet<String>,
    /// Names of the union types the file defines or extends.
    unions: HashSet<String>,
    /// Root operation type names, from a `schema` definition or the defaults.
    roots: HashMap<GraphqlOperationKind, String>,
    /// Why this file alone may not be the whole schema, read from its text.
    own_doubt: Option<PartialSchema>,
}

impl SchemaFile {
    /// Read `text` as a schema. `None` when it does not parse as one or states
    /// no type-system definition (an executable document, say).
    pub fn parse(text: &str) -> Option<Self> {
        let document = schema::parse_schema::<String>(text).ok()?;
        let mut file = SchemaFile::default();
        let mut defined: HashSet<String> = BUILT_IN_SCALARS.iter().map(|s| s.to_string()).collect();
        let mut referenced: BTreeSet<String> = BTreeSet::new();
        let mut extended: BTreeSet<String> = BTreeSet::new();
        let mut directives_defined: HashSet<String> = SPECIFIED_DIRECTIVES
            .iter()
            .map(|name| name.to_string())
            .collect();
        let mut directives_applied: BTreeSet<String> = BTreeSet::new();
        let mut schema_definition = false;
        let mut has_type_system = false;
        let mut enum_extensions: Vec<(String, Vec<String>)> = Vec::new();

        fn add_fields(
            file: &mut SchemaFile,
            name: &str,
            fields: &[schema::Field<'_, String>],
            referenced: &mut BTreeSet<String>,
            applied: &mut BTreeSet<String>,
        ) {
            let entry = file.composite.entry(name.to_string()).or_default();
            for field in fields {
                let named = named_type(&field.field_type).to_string();
                referenced.insert(named.clone());
                for argument in &field.arguments {
                    referenced.insert(named_type(&argument.value_type).to_string());
                    applied.extend(argument.directives.iter().map(|d| d.name.clone()));
                }
                applied.extend(field.directives.iter().map(|d| d.name.clone()));
                entry.insert(
                    field.name.clone(),
                    crate::graphql::sdl_leaf(&field.field_type),
                );
            }
        }

        for definition in &document.definitions {
            match definition {
                schema::Definition::SchemaDefinition(definition) => {
                    has_type_system = true;
                    schema_definition = true;
                    directives_applied.extend(definition.directives.iter().map(|d| d.name.clone()));
                    for (kind, name) in [
                        (GraphqlOperationKind::Query, &definition.query),
                        (GraphqlOperationKind::Mutation, &definition.mutation),
                        (GraphqlOperationKind::Subscription, &definition.subscription),
                    ] {
                        if let Some(name) = name {
                            file.roots.insert(kind, name.clone());
                        }
                    }
                }
                schema::Definition::TypeDefinition(definition) => {
                    has_type_system = true;
                    match definition {
                        schema::TypeDefinition::Object(object) => {
                            defined.insert(object.name.clone());
                            referenced.extend(object.implements_interfaces.iter().cloned());
                            directives_applied
                                .extend(object.directives.iter().map(|d| d.name.clone()));
                            add_fields(
                                &mut file,
                                &object.name,
                                &object.fields,
                                &mut referenced,
                                &mut directives_applied,
                            );
                        }
                        schema::TypeDefinition::Interface(interface) => {
                            defined.insert(interface.name.clone());
                            file.interfaces.insert(interface.name.clone());
                            referenced.extend(interface.implements_interfaces.iter().cloned());
                            directives_applied
                                .extend(interface.directives.iter().map(|d| d.name.clone()));
                            add_fields(
                                &mut file,
                                &interface.name,
                                &interface.fields,
                                &mut referenced,
                                &mut directives_applied,
                            );
                        }
                        schema::TypeDefinition::Union(union) => {
                            defined.insert(union.name.clone());
                            file.unions.insert(union.name.clone());
                            referenced.extend(union.types.iter().cloned());
                            directives_applied
                                .extend(union.directives.iter().map(|d| d.name.clone()));
                        }
                        schema::TypeDefinition::Scalar(scalar) => {
                            defined.insert(scalar.name.clone());
                            file.scalars.insert(scalar.name.clone());
                            directives_applied
                                .extend(scalar.directives.iter().map(|d| d.name.clone()));
                        }
                        schema::TypeDefinition::Enum(enumeration) => {
                            defined.insert(enumeration.name.clone());
                            file.enums.insert(
                                enumeration.name.clone(),
                                enumeration.values.iter().map(|v| v.name.clone()).collect(),
                            );
                            directives_applied
                                .extend(enumeration.directives.iter().map(|d| d.name.clone()));
                        }
                        schema::TypeDefinition::InputObject(input) => {
                            defined.insert(input.name.clone());
                            directives_applied
                                .extend(input.directives.iter().map(|d| d.name.clone()));
                            for field in &input.fields {
                                referenced.insert(named_type(&field.value_type).to_string());
                                directives_applied
                                    .extend(field.directives.iter().map(|d| d.name.clone()));
                            }
                        }
                    }
                }
                schema::Definition::TypeExtension(extension) => {
                    has_type_system = true;
                    match extension {
                        schema::TypeExtension::Object(object) => {
                            extended.insert(object.name.clone());
                            referenced.extend(object.implements_interfaces.iter().cloned());
                            directives_applied
                                .extend(object.directives.iter().map(|d| d.name.clone()));
                            add_fields(
                                &mut file,
                                &object.name,
                                &object.fields,
                                &mut referenced,
                                &mut directives_applied,
                            );
                        }
                        schema::TypeExtension::Interface(interface) => {
                            extended.insert(interface.name.clone());
                            file.interfaces.insert(interface.name.clone());
                            directives_applied
                                .extend(interface.directives.iter().map(|d| d.name.clone()));
                            add_fields(
                                &mut file,
                                &interface.name,
                                &interface.fields,
                                &mut referenced,
                                &mut directives_applied,
                            );
                        }
                        schema::TypeExtension::Union(union) => {
                            extended.insert(union.name.clone());
                            file.unions.insert(union.name.clone());
                            referenced.extend(union.types.iter().cloned());
                        }
                        schema::TypeExtension::Scalar(scalar) => {
                            extended.insert(scalar.name.clone());
                        }
                        schema::TypeExtension::Enum(enumeration) => {
                            extended.insert(enumeration.name.clone());
                            enum_extensions.push((
                                enumeration.name.clone(),
                                enumeration.values.iter().map(|v| v.name.clone()).collect(),
                            ));
                        }
                        schema::TypeExtension::InputObject(input) => {
                            extended.insert(input.name.clone());
                            for field in &input.fields {
                                referenced.insert(named_type(&field.value_type).to_string());
                            }
                        }
                    }
                }
                schema::Definition::DirectiveDefinition(directive) => {
                    has_type_system = true;
                    directives_defined.insert(directive.name.clone());
                    for argument in &directive.arguments {
                        referenced.insert(named_type(&argument.value_type).to_string());
                    }
                }
            }
        }
        if !has_type_system {
            return None;
        }
        for (name, values) in enum_extensions {
            file.enums.entry(name).or_default().extend(values);
        }
        if !schema_definition {
            for (kind, name) in [
                (GraphqlOperationKind::Query, "Query"),
                (GraphqlOperationKind::Mutation, "Mutation"),
                (GraphqlOperationKind::Subscription, "Subscription"),
            ] {
                if defined.contains(name) || extended.contains(name) {
                    file.roots.insert(kind, name.to_string());
                }
            }
        }
        let roots_defined = file.roots.values().all(|root| defined.contains(root));
        let self_contained = referenced.iter().all(|name| defined.contains(name))
            && extended.iter().all(|name| defined.contains(name))
            && roots_defined;
        file.own_doubt = if !self_contained {
            Some(PartialSchema::TypesDefinedElsewhere)
        } else if directives_applied
            .iter()
            .any(|name| !directives_defined.contains(name))
        {
            Some(PartialSchema::ComposedSchema)
        } else {
            None
        };
        Some(file)
    }

    /// Why this file alone may not be the whole schema, from its own text.
    pub fn own_doubt(&self) -> Option<PartialSchema> {
        self.own_doubt
    }

    /// The type names of every object and interface type the file defines or
    /// extends, and its root type names.
    pub fn type_names(&self) -> impl Iterator<Item = &str> {
        self.composite
            .keys()
            .map(String::as_str)
            .chain(self.roots.values().map(String::as_str))
    }

    /// The name of the `kind` root type, when this file has one.
    pub fn root_type(&self, kind: GraphqlOperationKind) -> Option<&str> {
        self.roots.get(&kind).map(String::as_str)
    }

    /// The named type of root field `field` of the `kind` root type, when this
    /// file declares that field.
    pub fn root_field_type(&self, kind: GraphqlOperationKind, field: &str) -> Option<&str> {
        let root = self.roots.get(&kind)?;
        self.composite.get(root)?.get(field).map(leaf_name)
    }

    /// The named type this file declares for `field` on the object or
    /// interface type `on_type`, list and non-null markers stripped.
    pub fn field_type(&self, on_type: &str, field: &str) -> Option<&str> {
        self.composite.get(on_type)?.get(field).map(leaf_name)
    }

    /// The type this file declares for `field` on `on_type`, wrappers kept.
    pub fn field_leaf(&self, on_type: &str, field: &str) -> Option<&Leaf> {
        self.composite.get(on_type)?.get(field)
    }

    /// Whether `name` is a type this file reads as a leaf: not an object or
    /// interface type it defines. Only meaningful when the file is
    /// self-contained (`own_doubt` is `None`), since a type defined elsewhere
    /// also reads as a leaf.
    pub fn is_leaf_type(&self, name: &str) -> bool {
        !self.composite.contains_key(name)
    }

    /// The leaf fields `selection`, selected under root field `field` of a
    /// `kind` operation, selects on types this file declares them on, each
    /// with its named type. A file with a doubt of its own reads none.
    pub fn selected_leaves(
        &self,
        kind: GraphqlOperationKind,
        field: &str,
        selection: &SelectionSet,
    ) -> BTreeSet<SelectedLeaf> {
        let mut out = BTreeSet::new();
        if self.own_doubt.is_none()
            && let Some(parent) = self.root_field_type(kind, field)
        {
            self.collect_leaves(parent, selection, &mut out);
        }
        out
    }

    fn collect_leaves(
        &self,
        parent: &str,
        selection: &SelectionSet,
        out: &mut BTreeSet<SelectedLeaf>,
    ) {
        if let Some(fields) = self.composite.get(parent) {
            for field in &selection.fields {
                if field.name.starts_with("__") {
                    continue;
                }
                let Some(named) = fields.get(&field.name).map(leaf_name) else {
                    continue;
                };
                if self.is_leaf_type(named) {
                    out.insert(SelectedLeaf {
                        on_type: parent.to_string(),
                        field: field.name.clone(),
                        named: named.to_string(),
                    });
                } else {
                    self.collect_leaves(named, &field.selection, out);
                }
            }
        }
        for (condition, nested) in &selection.on_types {
            self.collect_leaves(condition.as_deref().unwrap_or(parent), nested, out);
        }
    }

    /// Whether this file declares `field` on the object or interface type
    /// `on_type`.
    pub fn declares(&self, on_type: &str, field: &str) -> bool {
        self.composite
            .get(on_type)
            .is_some_and(|fields| fields.contains_key(field))
    }

    /// The fields `selection`, selected under root field `field` of a `kind`
    /// operation, selects on a type this file does not declare them on. Empty
    /// when the file does not declare the root field: an operation the schema
    /// does not serve is the missing-operation reading's to state.
    pub fn undeclared(
        &self,
        kind: GraphqlOperationKind,
        field: &str,
        selection: &SelectionSet,
    ) -> BTreeSet<UndeclaredField> {
        let mut out = BTreeSet::new();
        if let Some(parent) = self.root_field_type(kind, field) {
            self.walk(parent, selection, &mut out);
        }
        out
    }

    fn walk(&self, parent: &str, selection: &SelectionSet, out: &mut BTreeSet<UndeclaredField>) {
        if let Some(fields) = self.composite.get(parent) {
            for field in &selection.fields {
                // Introspection fields (`__typename`) are on every type.
                if field.name.starts_with("__") {
                    continue;
                }
                match fields.get(&field.name) {
                    Some(named) => self.walk(leaf_name(named), &field.selection, out),
                    None => {
                        out.insert(UndeclaredField {
                            on_type: parent.to_string(),
                            field: field.name.clone(),
                        });
                    }
                }
            }
        }
        for (condition, nested) in &selection.on_types {
            self.walk(condition.as_deref().unwrap_or(parent), nested, out);
        }
    }
}

/// Why a result type was not printed from a schema and a selection. Each
/// variant is one fail-closed case: the row keeps its placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintAbstain {
    /// The file does not declare the root field.
    RootNotDeclared,
    /// The selection reads a field the parent type does not declare.
    UndeclaredField { on_type: String, field: String },
    /// A named type the file does not define (not built in, scalar, enum,
    /// object or interface).
    UndefinedType(String),
    /// A union or interface type, or a fragment whose condition is not the
    /// parent's own object type.
    AbstractType(String),
    /// A spread the document does not define, or one that spreads itself.
    UnreadSpread(String),
    /// A directive written on a field, an inline fragment, a spread or the
    /// fragment a spread reads.
    Directive,
    /// An introspection field other than an unaliased `__typename`.
    Introspection(String),
    /// One response key names two different fields.
    KeyNamesTwoFields(String),
    /// A sub-selection on a leaf type.
    SelectionOnLeaf(String),
    /// An object-typed field with no selection.
    MissingSelection(String),
    /// The root field's type is a custom scalar, so the text would be a bare
    /// `unknown`.
    RootCustomScalar,
    /// The text is over [`MAX_PRINTED_BYTES`].
    TooLong,
}

/// The longest result type text printed from a schema: a backstop, since the
/// text is linear in the selection it prints.
pub const MAX_PRINTED_BYTES: usize = 65_536;

/// The one table of built-in scalars and the type each sends. The compiler
/// engine's `graphql-leaves.ts` reads the same file.
const GRAPHQL_SCALARS: &str = include_str!("sidecar/src/capture/graphql-scalars.json");

fn built_in_scalar_type(name: &str) -> Option<String> {
    static TABLE: std::sync::OnceLock<HashMap<String, String>> = std::sync::OnceLock::new();
    TABLE
        .get_or_init(|| serde_json::from_str(GRAPHQL_SCALARS).unwrap_or_default())
        .get(name)
        .cloned()
}

fn is_empty_selection(set: &SelectionSet) -> bool {
    set.fields.is_empty() && set.on_types.is_empty() && set.unread_spreads.is_empty()
}

impl SchemaFile {
    /// The type of root field `field` of a `kind` operation, as the type a
    /// client's generated result type states for the field's payload,
    /// printed from this file and the field's `selection`. Slice one: object
    /// types, scalars, enums and lists; any union, interface or fragment on
    /// another type, and any directive, abstains.
    pub fn print_result_type(
        &self,
        kind: GraphqlOperationKind,
        field: &str,
        selection: &SelectionSet,
    ) -> Result<String, PrintAbstain> {
        let root = self.roots.get(&kind).ok_or(PrintAbstain::RootNotDeclared)?;
        let leaf = self
            .composite
            .get(root)
            .and_then(|fields| fields.get(field))
            .ok_or(PrintAbstain::RootNotDeclared)?;
        let text = self.print_leaf(leaf, &[selection], true)?;
        if text == "unknown" {
            return Err(PrintAbstain::RootCustomScalar);
        }
        if text.len() > MAX_PRINTED_BYTES {
            return Err(PrintAbstain::TooLong);
        }
        Ok(text)
    }

    fn print_leaf(
        &self,
        leaf: &Leaf,
        sets: &[&SelectionSet],
        nullable: bool,
    ) -> Result<String, PrintAbstain> {
        let wrap = |text: String| {
            if nullable {
                format!("{text} | null")
            } else {
                text
            }
        };
        match leaf {
            Leaf::NonNull(inner) => self.print_leaf(inner, sets, false),
            Leaf::List(inner) => Ok(wrap(format!(
                "Array<{}>",
                self.print_leaf(inner, sets, true)?
            ))),
            Leaf::Scalar(name) | Leaf::Enum(name) | Leaf::Type(name) => {
                let selected = sets.iter().any(|set| !is_empty_selection(set));
                if let Some(text) = built_in_scalar_type(name) {
                    if selected {
                        return Err(PrintAbstain::SelectionOnLeaf(name.clone()));
                    }
                    return Ok(wrap(text));
                }
                if self.scalars.contains(name) {
                    if selected {
                        return Err(PrintAbstain::SelectionOnLeaf(name.clone()));
                    }
                    return Ok("unknown".to_string());
                }
                if let Some(values) = self.enums.get(name) {
                    if selected {
                        return Err(PrintAbstain::SelectionOnLeaf(name.clone()));
                    }
                    if values.is_empty() {
                        return Err(PrintAbstain::UndefinedType(name.clone()));
                    }
                    let union = values
                        .iter()
                        .map(|value| format!("\"{value}\""))
                        .collect::<Vec<_>>()
                        .join(" | ");
                    return Ok(wrap(union));
                }
                if self.interfaces.contains(name) || self.unions.contains(name) {
                    return Err(PrintAbstain::AbstractType(name.clone()));
                }
                if !self.composite.contains_key(name) {
                    return Err(PrintAbstain::UndefinedType(name.clone()));
                }
                if !selected {
                    return Err(PrintAbstain::MissingSelection(name.clone()));
                }
                Ok(wrap(self.print_object(name, sets)?))
            }
        }
    }

    /// The members of an object type's selection: flattened in codegen's
    /// order, merged by response key, `__typename` first, then leaves, then
    /// aliased leaves, then fields with a sub-selection.
    fn print_object(&self, object: &str, sets: &[&SelectionSet]) -> Result<String, PrintAbstain> {
        struct Group<'s> {
            key: String,
            name: &'s str,
            aliased: bool,
            nodes: Vec<&'s SelectedField>,
        }
        let mut nodes = Vec::new();
        self.flatten(object, sets, &mut nodes)?;
        let mut groups: Vec<Group<'_>> = Vec::new();
        for node in nodes {
            let key = node.alias.clone().unwrap_or_else(|| node.name.clone());
            match groups.iter_mut().find(|group| group.key == key) {
                Some(group) => {
                    if group.name != node.name {
                        return Err(PrintAbstain::KeyNamesTwoFields(key));
                    }
                    group.nodes.push(node);
                }
                None => groups.push(Group {
                    key,
                    name: &node.name,
                    aliased: node.alias.is_some(),
                    nodes: vec![node],
                }),
            }
        }
        let fields = self.composite.get(object);
        let mut typename = false;
        let (mut leaves, mut aliased, mut links) = (Vec::new(), Vec::new(), Vec::new());
        for group in &groups {
            if group.name == "__typename" {
                if group.aliased {
                    return Err(PrintAbstain::Introspection(group.key.clone()));
                }
                typename = true;
                continue;
            }
            if group.name.starts_with("__") {
                return Err(PrintAbstain::Introspection(group.name.to_string()));
            }
            let declared = fields
                .and_then(|fields| fields.get(group.name))
                .ok_or_else(|| PrintAbstain::UndeclaredField {
                    on_type: object.to_string(),
                    field: group.name.to_string(),
                })?;
            let sub: Vec<&SelectionSet> = group.nodes.iter().map(|n| &n.selection).collect();
            let has_sub = sub.iter().any(|set| !is_empty_selection(set));
            let optional = if matches!(declared, Leaf::NonNull(_)) {
                ""
            } else {
                "?"
            };
            let text = format!(
                "{}{optional}: {}",
                group.key,
                self.print_leaf(declared, &sub, true)?
            );
            if has_sub {
                links.push(text);
            } else if group.aliased {
                aliased.push(text);
            } else {
                leaves.push(text);
            }
        }
        let tn = format!(
            "__typename{}: \"{object}\"",
            if typename { "" } else { "?" }
        );
        let members: Vec<String> = std::iter::once(tn)
            .chain(leaves)
            .chain(aliased)
            .chain(links)
            .collect();
        Ok(format!("{{ {} }}", members.join("; ")))
    }

    /// The fields `sets` selects on object type `object`: inline fragments
    /// first (each flattened on its own), then the sets' own fields, then
    /// the named spreads (each flattened on its own).
    fn flatten<'s>(
        &self,
        object: &str,
        sets: &[&'s SelectionSet],
        out: &mut Vec<&'s SelectedField>,
    ) -> Result<(), PrintAbstain> {
        let mut inline = Vec::new();
        let mut spreads = Vec::new();
        for set in sets {
            if let Some(name) = set.unread_spreads.first() {
                return Err(PrintAbstain::UnreadSpread(name.clone()));
            }
            if set.directives {
                return Err(PrintAbstain::Directive);
            }
            for (condition, nested) in &set.on_types {
                if let Some(condition) = condition
                    && condition != object
                {
                    return Err(PrintAbstain::AbstractType(condition.clone()));
                }
                if nested.spread.is_some() {
                    spreads.push(nested);
                } else {
                    inline.push(nested);
                }
            }
        }
        for nested in inline {
            self.flatten(object, &[nested], out)?;
        }
        for set in sets {
            out.extend(set.fields.iter());
        }
        for nested in spreads {
            self.flatten(object, &[nested], out)?;
        }
        Ok(())
    }
}

/// The named type under a leaf's list and non-null wrappers.
fn leaf_name(leaf: &Leaf) -> &str {
    match leaf {
        Leaf::Scalar(name) | Leaf::Enum(name) | Leaf::Type(name) => name,
        Leaf::List(inner) | Leaf::NonNull(inner) => leaf_name(inner),
    }
}

fn named_type<'t>(ty: &'t schema::Type<'_, String>) -> &'t str {
    match ty {
        schema::Type::NamedType(name) => name,
        schema::Type::ListType(inner) | schema::Type::NonNullType(inner) => named_type(inner),
    }
}

/// The object and interface type names schema `text` defines or extends,
/// empty when it is not schema text.
pub fn schema_text_types(text: &str) -> BTreeSet<String> {
    SchemaFile::parse(text)
        .map(|file| file.type_names().map(str::to_string).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = r#"
        type Query {
          parcel(id: ID!): Parcel
          depots: [Depot!]!
          stop(id: ID!): Stop
        }
        interface Located { city: String }
        type Parcel implements Located {
          id: ID!
          weightGrams: Int
          city: String
          depot: Depot
        }
        type Depot implements Located { code: String!, city: String }
        union Stop = Parcel | Depot
    "#;

    fn selection_of(document: &str, field: &str) -> SelectionSet {
        let document = query::parse_query::<String>(document).expect("document");
        let fragments = fragments_of(&document);
        for definition in &document.definitions {
            let query::Definition::Operation(query::OperationDefinition::Query(q)) = definition
            else {
                continue;
            };
            for item in &q.selection_set.items {
                if let query::Selection::Field(f) = item
                    && f.name == field
                {
                    return read_selection_set(&f.selection_set, &fragments);
                }
            }
        }
        panic!("no root field {field}");
    }

    fn undeclared(document: &str, field: &str) -> Vec<(String, String)> {
        SchemaFile::parse(SCHEMA)
            .expect("schema")
            .undeclared(
                GraphqlOperationKind::Query,
                field,
                &selection_of(document, field),
            )
            .into_iter()
            .map(|f| (f.on_type, f.field))
            .collect()
    }

    #[test]
    fn a_field_the_type_does_not_declare_is_named_with_its_type() {
        let found = undeclared(
            "query P { parcel(id: 1) { id etaDays depot { code openedAt } } }",
            "parcel",
        );
        assert_eq!(
            found,
            vec![
                ("Depot".to_string(), "openedAt".to_string()),
                ("Parcel".to_string(), "etaDays".to_string()),
            ]
        );
    }

    #[test]
    fn selected_leaves_name_each_selected_scalar_with_its_named_type() {
        let file = SchemaFile::parse(SCHEMA).expect("schema");
        let selection = selection_of(
            "query P { parcel(id: 1) { id weightGrams depot { code } } }",
            "parcel",
        );
        let leaves: Vec<(String, String, String)> = file
            .selected_leaves(GraphqlOperationKind::Query, "parcel", &selection)
            .into_iter()
            .map(|l| (l.on_type, l.field, l.named))
            .collect();
        let leaf = |t: &str, f: &str, n: &str| (t.to_string(), f.to_string(), n.to_string());
        assert_eq!(
            leaves,
            vec![
                leaf("Depot", "code", "String"),
                leaf("Parcel", "id", "ID"),
                leaf("Parcel", "weightGrams", "Int"),
            ]
        );
        assert_eq!(file.field_type("Parcel", "weightGrams"), Some("Int"));
        assert!(file.is_leaf_type("Int"));
        assert!(!file.is_leaf_type("Depot"));
    }

    #[test]
    fn declared_fields_aliases_and_introspection_read_clean() {
        assert!(
            undeclared(
                "query P { parcel(id: 1) { __typename id grams: weightGrams depot { code } } }",
                "parcel"
            )
            .is_empty()
        );
    }

    #[test]
    fn fragments_are_read_on_their_own_type() {
        let document = "query P { stop(id: 1) { ...on Parcel { id etaDays } ...DepotBits } }
                        fragment DepotBits on Depot { code etaDays }";
        assert_eq!(
            undeclared(document, "stop"),
            vec![
                ("Depot".to_string(), "etaDays".to_string()),
                ("Parcel".to_string(), "etaDays".to_string()),
            ]
        );
    }

    #[test]
    fn a_union_field_and_an_unknown_spread_are_not_read() {
        // `city` directly on the union is not read; neither is a spread the
        // document does not define.
        assert!(undeclared("query P { stop(id: 1) { city ...Elsewhere } }", "stop").is_empty());
    }

    #[test]
    fn an_operation_the_schema_does_not_serve_states_nothing_here() {
        assert!(undeclared("query P { parcels { id nope } }", "parcels").is_empty());
    }

    #[test]
    fn interface_fields_are_read_on_the_interface() {
        let schema = "type Query { place: Located } interface Located { city: String }";
        let file = SchemaFile::parse(schema).expect("schema");
        let found = file.undeclared(
            GraphqlOperationKind::Query,
            "place",
            &selection_of("query P { place { city code } }", "place"),
        );
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn a_self_contained_schema_raises_no_doubt() {
        assert_eq!(SchemaFile::parse(SCHEMA).unwrap().own_doubt(), None);
    }

    #[test]
    fn a_schema_that_names_or_extends_types_it_does_not_define_is_partial() {
        for text in [
            "type Query { parcel: Parcel }",
            "type Query { ok: Boolean } extend type Parcel { etaDays: Int }",
            "extend type Query { parcel: Boolean }",
        ] {
            assert_eq!(
                SchemaFile::parse(text).unwrap().own_doubt(),
                Some(PartialSchema::TypesDefinedElsewhere),
                "{text}"
            );
        }
    }

    #[test]
    fn an_undefined_directive_marks_a_composed_schema() {
        let text = "type Query { parcel: Parcel } type Parcel @key(fields: \"id\") { id: ID! }";
        assert_eq!(
            SchemaFile::parse(text).unwrap().own_doubt(),
            Some(PartialSchema::ComposedSchema)
        );
        let defined = "directive @cost(weight: Int) on FIELD_DEFINITION
                       type Query { parcel: Parcel @cost(weight: 2) @deprecated }
                       type Parcel { id: ID! }";
        assert_eq!(SchemaFile::parse(defined).unwrap().own_doubt(), None);
    }

    #[test]
    fn an_executable_document_is_not_a_schema() {
        assert!(SchemaFile::parse("query P { parcel { id } }").is_none());
        assert!(schema_text_types("query P { parcel { id } }").is_empty());
        assert_eq!(
            schema_text_types("extend type Parcel { etaDays: Int }"),
            BTreeSet::from(["Parcel".to_string()])
        );
    }
}

#[cfg(test)]
mod print_tests {
    use super::*;
    use crate::graphql_document_sites::parsed_operation;

    const PARCELS: &str = r#"
        scalar DateTime
        enum State { WAITING IN_TRANSIT DELIVERED }
        extend enum State { LOST }
        interface Located { city: String }
        union Stop = Parcel | Depot
        type Depot implements Located { code: String!, city: String }
        type Parcel implements Located {
          id: ID!
          city: String
          weightGrams: Int
          state: State!
          sentAt: DateTime
          depot: Depot
          depots: [Depot!]
        }
        type Query {
          parcel(id: ID!): Parcel
          stop: Stop
          located: Located
          when: DateTime!
          count: Int!
          ghost: Ghost
        }
    "#;

    fn parse_schema(text: &str) -> SchemaFile {
        SchemaFile::parse(text).expect("schema")
    }

    type Printed = Vec<(String, String, Result<String, PrintAbstain>)>;

    /// Every `(operation, root field)` of `document` with what the schema
    /// prints for it.
    fn print_all(schema: &SchemaFile, document: &str) -> Printed {
        let document = query::parse_query::<String>(document).expect("document");
        let fragments = fragments_of(&document);
        let mut out = Vec::new();
        for definition in &document.definitions {
            let query::Definition::Operation(definition) = definition else {
                continue;
            };
            let (operation, _) = parsed_operation(definition, &fragments);
            for (field, selection) in operation.fields.iter().zip(&operation.selections) {
                out.push((
                    operation.name.clone().unwrap_or_default(),
                    field.clone(),
                    schema.print_result_type(operation.kind, field, selection),
                ));
            }
        }
        out
    }

    fn print_one(document: &str) -> Result<String, PrintAbstain> {
        let mut all = print_all(&parse_schema(PARCELS), document);
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0).2
    }

    /// A `goldens.jsonl` row's text is what the printer must print for it,
    /// byte for byte, when the row is one of slice one's; every other row
    /// states an abstract type, a directive or a root custom scalar, which
    /// slice one abstains on.
    fn check_goldens(schema: &str, ops: &str, goldens: &str, printed: &[&str]) {
        let schema = parse_schema(schema);
        let got = print_all(&schema, ops);
        let mut seen = 0;
        for line in goldens.lines() {
            let golden: serde_json::Value = serde_json::from_str(line).expect("golden row");
            let op = golden["op"].as_str().unwrap();
            let field = golden["field"].as_str().unwrap();
            let (_, _, result) = got
                .iter()
                .find(|(o, f, _)| o == op && f == field)
                .unwrap_or_else(|| panic!("no row {op}.{field}"));
            seen += 1;
            if let Some(text) = golden["text"].as_str()
                && printed.contains(&op)
            {
                assert_eq!(result.as_deref(), Ok(text), "{op}.{field}");
                continue;
            }
            match (golden["abstain"].as_str(), result) {
                (Some("directive in selection"), Err(PrintAbstain::Directive)) => {}
                (Some("root custom scalar"), Err(PrintAbstain::RootCustomScalar)) => {}
                (None, Err(PrintAbstain::AbstractType(_))) => {}
                other => panic!("{op}.{field}: {other:?}"),
            }
        }
        assert_eq!(seen, got.len(), "every printed row has a golden");
    }

    #[test]
    fn the_slice_fixture_prints_its_goldens() {
        check_goldens(
            include_str!("../tests/fixtures/graphql-schema-print/slice-fixture/schema.graphql"),
            include_str!("../tests/fixtures/graphql-schema-print/slice-fixture/ops.graphql"),
            include_str!("../tests/fixtures/graphql-schema-print/slice-fixture/goldens.jsonl"),
            &["ParcelView", "ParcelList", "ParcelCount", "Deliver"],
        );
    }

    #[test]
    fn the_shape_probes_print_the_goldens_slice_one_reaches_and_abstain_on_the_rest() {
        check_goldens(
            include_str!("../tests/fixtures/graphql-schema-print/shapes-1/schema.graphql"),
            include_str!("../tests/fixtures/graphql-schema-print/shapes-1/ops.graphql"),
            include_str!("../tests/fixtures/graphql-schema-print/shapes-1/goldens.jsonl"),
            &["ParcelView", "ParcelList", "Deliver"],
        );
        check_goldens(
            include_str!("../tests/fixtures/graphql-schema-print/shapes-2/schema.graphql"),
            include_str!("../tests/fixtures/graphql-schema-print/shapes-2/ops.graphql"),
            include_str!("../tests/fixtures/graphql-schema-print/shapes-2/goldens.jsonl"),
            &["E"],
        );
        check_goldens(
            include_str!("../tests/fixtures/graphql-schema-print/shapes-3/schema.graphql"),
            include_str!("../tests/fixtures/graphql-schema-print/shapes-3/ops.graphql"),
            include_str!("../tests/fixtures/graphql-schema-print/shapes-3/goldens.jsonl"),
            &["H", "I"],
        );
    }

    #[test]
    fn the_printer_states_the_grammar() {
        assert_eq!(print_one("query { count }").as_deref(), Ok("number"));
        assert_eq!(
            print_one("query { parcel(id: 1) { id state sentAt depots { code } } }").as_deref(),
            Ok(
                "{ __typename?: \"Parcel\"; id: string; state: \"WAITING\" | \"IN_TRANSIT\" | \"DELIVERED\" | \"LOST\"; sentAt?: unknown; depots?: Array<{ __typename?: \"Depot\"; code: string }> | null } | null"
            )
        );
    }

    #[test]
    fn an_alias_is_the_key_and_follows_the_unaliased_leaves() {
        assert_eq!(
            print_one("query { parcel(id: 1) { grams: weightGrams id } }").as_deref(),
            Ok("{ __typename?: \"Parcel\"; id: string; grams?: number | null } | null")
        );
    }

    #[test]
    fn a_named_spread_places_its_fields_after_the_own_leaves() {
        assert_eq!(
            print_one("query { parcel(id: 1) { ...Place id } } fragment Place on Parcel { city }")
                .as_deref(),
            Ok("{ __typename?: \"Parcel\"; id: string; city?: string | null } | null")
        );
    }

    #[test]
    fn an_inline_fragment_on_the_parents_own_type_is_read() {
        assert_eq!(
            print_one("query { parcel(id: 1) { id ... on Parcel { city } } }").as_deref(),
            Ok("{ __typename?: \"Parcel\"; city?: string | null; id: string } | null")
        );
    }

    #[test]
    fn a_fragment_on_another_type_abstains() {
        assert!(matches!(
            print_one("query { parcel(id: 1) { id ... on Located { city } } }"),
            Err(PrintAbstain::AbstractType(_))
        ));
    }

    #[test]
    fn a_union_or_interface_field_abstains() {
        assert!(matches!(
            print_one("query { stop { __typename } }"),
            Err(PrintAbstain::AbstractType(_))
        ));
        assert!(matches!(
            print_one("query { located { city } }"),
            Err(PrintAbstain::AbstractType(_))
        ));
    }

    #[test]
    fn a_root_custom_scalar_abstains() {
        assert_eq!(
            print_one("query { when }"),
            Err(PrintAbstain::RootCustomScalar)
        );
    }

    #[test]
    fn a_type_the_file_does_not_define_abstains() {
        assert!(matches!(
            print_one("query { ghost { id } }"),
            Err(PrintAbstain::UndefinedType(_))
        ));
    }

    #[test]
    fn a_field_the_parent_does_not_declare_abstains() {
        assert!(matches!(
            print_one("query { parcel(id: 1) { nope } }"),
            Err(PrintAbstain::UndeclaredField { .. })
        ));
        assert_eq!(
            print_one("query { nothing }"),
            Err(PrintAbstain::RootNotDeclared)
        );
    }

    #[test]
    fn a_missing_and_a_recursive_spread_abstain() {
        assert!(matches!(
            print_one("query { parcel(id: 1) { ...Gone } }"),
            Err(PrintAbstain::UnreadSpread(_))
        ));
        assert!(matches!(
            print_one("query { parcel(id: 1) { ...Loop } } fragment Loop on Parcel { id ...Loop }"),
            Err(PrintAbstain::UnreadSpread(_))
        ));
    }

    #[test]
    fn a_directive_anywhere_abstains() {
        for document in [
            "query { parcel(id: 1) { city @include(if: true) } }",
            "query { parcel(id: 1) { ... on Parcel @skip(if: true) { city } } }",
            "query { parcel(id: 1) { ...P @include(if: true) } } fragment P on Parcel { city }",
            "query { parcel(id: 1) { ...P } } fragment P on Parcel @a { city }",
            "query { parcel(id: 1) @include(if: true) { city } }",
            "query { parcel(id: 1) { depot { code @skip(if: true) } } }",
        ] {
            assert_eq!(
                print_one(document),
                Err(PrintAbstain::Directive),
                "{document}"
            );
        }
    }

    #[test]
    fn an_introspection_field_other_than_typename_abstains() {
        assert!(matches!(
            print_one("query { parcel(id: 1) { __schema } }"),
            Err(PrintAbstain::Introspection(_))
        ));
        assert!(matches!(
            print_one("query { parcel(id: 1) { t: __typename } }"),
            Err(PrintAbstain::Introspection(_))
        ));
    }

    #[test]
    fn one_key_naming_two_fields_abstains() {
        assert!(matches!(
            print_one("query { parcel(id: 1) { city: id city } }"),
            Err(PrintAbstain::KeyNamesTwoFields(_))
        ));
    }

    #[test]
    fn a_selection_on_a_leaf_or_none_on_an_object_abstains() {
        assert!(matches!(
            print_one("query { parcel(id: 1) { id { x } } }"),
            Err(PrintAbstain::SelectionOnLeaf(_))
        ));
        assert!(matches!(
            print_one("query { parcel(id: 1) { depot } }"),
            Err(PrintAbstain::MissingSelection(_))
        ));
    }

    #[test]
    fn field_type_strips_wrappers_and_field_leaf_keeps_them() {
        let schema = parse_schema(PARCELS);
        assert_eq!(schema.field_type("Parcel", "depots"), Some("Depot"));
        assert_eq!(
            schema.field_leaf("Parcel", "depots"),
            Some(&Leaf::List(Box::new(Leaf::NonNull(Box::new(Leaf::Type(
                "Depot".to_string()
            ))))))
        );
    }

    #[test]
    fn enum_values_keep_declaration_order_with_extensions_last() {
        let schema = parse_schema("extend enum E { C } enum E { A B } type Query { e: E }");
        assert_eq!(schema.enums["E"], ["A", "B", "C"]);
    }

    #[test]
    fn unions_enums_and_scalars_stay_out_of_the_composite_types() {
        let schema = parse_schema(PARCELS);
        let names: BTreeSet<&str> = schema.type_names().collect();
        assert_eq!(
            names,
            BTreeSet::from(["Depot", "Located", "Parcel", "Query"])
        );
    }

    #[test]
    fn the_reader_keeps_an_alias_and_states_what_it_could_not_read() {
        let document = query::parse_query::<String>(
            "query { a: parcel { city ...Gone ...Loop @x } } fragment Loop on Parcel { ...Loop }",
        )
        .expect("document");
        let fragments = fragments_of(&document);
        let query::Definition::Operation(query::OperationDefinition::Query(q)) =
            &document.definitions[0]
        else {
            panic!("query");
        };
        let query::Selection::Field(root) = &q.selection_set.items[0] else {
            panic!("field");
        };
        assert_eq!(root.alias.as_deref(), Some("a"));
        let set = read_selection_set(&root.selection_set, &fragments);
        assert_eq!(set.unread_spreads, ["Gone"]);
        assert!(set.directives);
        let (_, looped) = &set.on_types[0];
        assert_eq!(looped.spread.as_deref(), Some("Loop"));
        assert_eq!(looped.unread_spreads, ["Loop"]);
        assert_eq!(set.fields[0].alias, None);
    }
}
