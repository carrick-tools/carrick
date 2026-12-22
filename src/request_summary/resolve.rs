//! The value resolver (carrick#3504): what a value may hold, read where it
//! is written and followed to where it is decided.
//!
//! Design: carrick-cloud
//! `docs/internal/decisions/2026-11-07-one-value-resolver.md` (sections 2.1
//! to 2.7 and 3). Step S0 lifted discovery's value walk (carrick#2432) here
//! unchanged, so every later reader grows from one walk. Step S1 added the
//! binding table and the one write census (section 2.4): a module binding
//! is its initialiser and every value written to it ([`ModuleBinding`]).
//!
//! Two halves:
//!
//! - **Lowering** ([`Reader::value_of`] and its siblings), at extract time:
//!   a callee that is a value rather than a definition (a parameter, a key
//!   of one, a parameter's default, a local set to `a ?? b`, a function an
//!   in-repo factory returns) becomes a [`ValueAt`] term. Nothing decides
//!   what a value is by its name: a name or a member is kept as its span,
//!   and the compiler's row there says what it holds.
//! - **Resolving** ([`Resolver`]), after the compiler rows are read: a term
//!   is followed through what holds it: what each caller passes at that
//!   position and key, the default when a caller passes nothing there, each
//!   side of a fallback, each construction of a class whose field it is,
//!   what an in-repo factory returns, `f.bind(x)` as `f`. The resolver never
//!   collapses the values it finds (the decision record's D4): the consumer
//!   applies its own agreement policy (discovery's is `agree`).
//!
//! The consumer turns each resolved end (a labelled export, an in-repo
//! definition, a function written in place) into its own result through
//! [`Follow`], at the point the walk reaches it, so the resolver's guards
//! (`fields_reading`, the returns cap) wrap that work exactly as they did
//! inside discovery.

use super::decided_sites::written_key;
use super::row_calls::Reach;
use super::stop::Stop;
use super::*;
use crate::position_rows::{Kind, Row};
use std::cell::{Cell, RefCell};

mod documents;
pub(super) mod flow;
mod text;
mod text_reader;

pub(crate) use documents::{DocumentEnd, DocumentLookup, document_calls};
pub(super) use text::{
    args_text, list_of, loop_head_names, pattern_members, text_of, written_as_const,
};
pub(super) use text_reader::{
    ArgTexts, CallAt, Hop, PartValue, PiecedText, SpanAt, TextPart, TextValue, handed, per_element,
};

/// How many object literals deep an argument's keys are read (the decision
/// record's object-depth cap, D7).
const MAX_VALUE_DEPTH: usize = 4;

/// How many values one query holds, and how many in-repo factories' returns
/// one value may be read through (D7 sets the second at 8 hops; S0 keeps
/// today's 16 so nothing moves).
pub(super) const MAX_VALUES: usize = 16;

/// How many values one query reads before it answers that it cannot say
/// (the decision record's step cap, D7, set from the S0 census: at most 917
/// steps over 57,099 queries in the largest repo read). A query over it
/// answers one value nothing reads, never the part it read.
const MAX_QUERY_STEPS: usize = 2048;

/// A binding and every value written to it (the decision record's section
/// 2.4): a module-scope `const`, `let` or `var` (carrick#3504 S1), or a
/// function's own `let` or `var` its body writes again (S1b). Its
/// initialiser and each assignment the write census places. Keyed in
/// [`FileIr::module_bindings`] by the 1-based line its name is declared on
/// and the name, as a compiler row names a declaration.
#[derive(Debug, Clone, Default)]
pub(super) struct ModuleBinding {
    /// Where it is declared (carrick#3794): the scope that owns it.
    pub(super) declared: Declared,
    /// What the initialiser may hold, read in module scope. Empty when the
    /// declaration has none.
    pub(super) init: Vec<ValueAt>,
    /// Where each plain assignment to the binding starts (`name = value`),
    /// anywhere in the module: its value is in the [`BindingWrite`] of the
    /// body it is written in.
    pub(super) writes: Vec<u32>,
    /// Something writes the binding in a form whose value no reader states:
    /// a compound or logical assignment, an update, a destructuring target,
    /// a loop head, a second declaration, or `with` or `eval` in the module
    /// (soundness rule 1). An importer cannot assign a module's binding
    /// (rule 2), so the module's own census is complete.
    pub(super) unplaceable: bool,
    /// How it is declared.
    pub(super) kind: BindingKind,
    /// What the initialiser states as text ([`text::text_of`], carrick#3504
    /// S2), or an enum's members. `None` for a declaration with no
    /// initialiser.
    pub(super) text: Option<ValueAt>,
    /// The module only ever reads the object the binding holds through its
    /// entries: nothing writes the binding, an entry of it, or exports it,
    /// and every reference to it is an entry read. Only then is an entry's
    /// value the one its literal states.
    pub(super) entries_kept: bool,
    /// As `entries_kept`, but the module also hands the name to calls as an
    /// argument (`create(opts)`, carrick#3504 S5a): `handed` starts each. The
    /// entries are then the literal's only where every such call is one
    /// whose reader is the labelled maker the entry is read for.
    pub(super) entries_handed: bool,
    pub(super) handed: Vec<u32>,
    /// The module exports the declaration inline (`export const x`).
    pub(super) exported: bool,
    /// The binding is in the table for the text reader alone: a function's
    /// own local its body never writes again. The scope already holds it for
    /// every other reader (`scope.held`), so [`Resolver::binding_values`]
    /// does not answer for it.
    pub(super) text_only: bool,
    /// A key of a destructuring (`const { key: name } = init`) at module
    /// scope: [`Self::init`] is the member read `init.key`. Only
    /// [`Resolver::binding_values`] reads it, and only where every value it
    /// holds is an in-repo definition (K3).
    pub(super) destructured: bool,
    /// The module reads the object the binding holds only through a member,
    /// and otherwise only writes it in place, tests it or returns it
    /// ([`WriteCensus::object_held`], carrick#3670), whether or not it
    /// exports the binding. Only then is a member read of the object the
    /// key of a literal placed in it (carrick#2448); the importers' uses are
    /// `Resolver::contested_exports`'s.
    pub(super) object_kept: bool,
    /// A `const`, `let` or `var` declarator of a plain name: not a
    /// destructured key, a parameter's default, an enum or a class member.
    /// Only such a binding's initialiser is what the procedures walk reads
    /// a router name as (carrick#3538).
    pub(super) plain: bool,
    /// For a function's own written `let`, the ways that reach each read,
    /// keyed by where the read starts ([`flow::reaching`], carrick#3679 S8):
    /// [`Resolver::written_at`] answers from it. Empty where the flow
    /// refused the local or disagrees with the write census (D6): every
    /// reader then keeps the initialiser and every write.
    pub(super) reads: BTreeMap<u32, Vec<flow::WayAt>>,
    /// For a `const` whose initialiser is an array literal, its elements
    /// ([`text::list_of`], carrick#2093): what a loop over it reads.
    pub(super) elements: Option<Vec<ValueAt>>,
    /// The initialiser is written `as const`: an importer cannot change the
    /// list without a cast.
    pub(super) list_frozen: bool,
    /// The module never changes the list the binding holds
    /// ([`WriteCensus::list_kept`]).
    pub(super) list_kept: bool,
    /// The module never changes the list or any element it holds
    /// ([`WriteCensus::elements_kept`], carrick#4266): what a key read off an
    /// element of a loop over it needs, since an object element may change
    /// where a string cannot.
    pub(super) elements_kept: bool,
    /// For a loop head, the tests of the loop's head names that hold on
    /// every path from the start of the body to each read of this name
    /// (carrick#4265), by where the read starts: an element a test rules
    /// out is never read there.
    pub(super) element_tests: BTreeMap<u32, Vec<ElementTest>>,
}

/// A test of a name a loop head binds, on the way to a read in the loop
/// body (carrick#4265, [`flow::loop_body_tests`]): the element the name
/// takes passes `test` (`holds`) or fails it (`!holds`), as the guard of a
/// way reads it ([`super::alternatives::WayGuard`]). `of` is the tested
/// name's [`ValueAt::Each`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ElementTest {
    pub(super) of: ValueAt,
    pub(super) test: super::alternatives::WayTest,
    pub(super) holds: bool,
}

impl ModuleBinding {
    /// Whether the value readers (discovery's callee walk, the receiver
    /// walk) read this entry: an enum holds no value, a loop head is the
    /// text reader's alone, and a text-only local is held by its scope. A
    /// [`Self::scoped_entry`] is read here (carrick#3794 T3): a nested
    /// function's own top-level local stays `text_only` (D2), and the
    /// procedures walk still refuses the class at its own choke point.
    pub(super) fn values_read(&self) -> bool {
        !matches!(
            self.kind,
            BindingKind::Enum
                | BindingKind::StaticField
                | BindingKind::Getter
                | BindingKind::LoopElement
        ) && !self.text_only
    }

    /// An entry of the carrick#3794 class: a declaration in a block, in a
    /// function written inside a body, or a function declared in a body.
    /// The table holds them, and a reader that has not opened them refuses
    /// them at its choke point (the procedures walk's `binding`) until its
    /// own step does. The text reader (T2) and the value readers
    /// ([`Self::values_read`], T3) read them.
    pub(super) fn scoped_entry(&self) -> bool {
        !matches!(self.declared, Declared::Module | Declared::Body(_))
            || self.kind == BindingKind::Function
    }
}

/// The scope that owns a binding table entry (carrick#3794).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Declared {
    /// Declared at module scope.
    #[default]
    Module,
    /// Declared in a block at module scope (`if (…) { const x = … }`).
    ModuleBlock,
    /// A top-level local of the definition keyed in [`FileIr::functions`].
    /// A parameter its initialiser reads is that definition's, read at its
    /// callers.
    Body(String),
    /// Declared in a block inside the definition keyed in
    /// [`FileIr::functions`].
    Block(String),
    /// A local of a function no definition key names: a callback, a nested
    /// function, a constructor default. A parameter its initialiser reads is
    /// that function's, which no caller index keys.
    Nested,
}

impl Declared {
    /// The definition whose body holds the declaration, at any block depth.
    pub(super) fn function(&self) -> Option<&str> {
        match self {
            Self::Body(key) | Self::Block(key) => Some(key),
            Self::Module | Self::ModuleBlock | Self::Nested => None,
        }
    }

    /// Declared at module scope, outside every block and function.
    pub(super) fn module_scope(&self) -> bool {
        matches!(self, Self::Module)
    }
}

/// How a binding is declared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum BindingKind {
    #[default]
    Const,
    Let,
    Var,
    /// A TypeScript enum: `text` holds its members.
    Enum,
    /// A `static` property of a class declared at module scope, keyed by the
    /// property key's line and name (carrick#3504 S2b-6): `text` is its
    /// initialiser as text, `None` where the class or property may change
    /// after it is declared.
    StaticField,
    /// A getter of a class declared at module scope, keyed by the key's line
    /// and name (carrick#3504 S2b-7): `text` is the one value its body
    /// returns, `None` where the body is anything else or a subclass, a
    /// write or an escape may change what the member reads.
    Getter,
    /// A function declared in a body (carrick#3794): `init` is the function
    /// itself, [`ValueAt::Function`] at where its node starts.
    Function,
    /// A name a `for…of` or `for…in` head binds (carrick#2093): `text` is
    /// its [`ValueAt::Each`]. Only the text reader reads it.
    LoopElement,
}

impl From<VarDeclKind> for BindingKind {
    fn from(kind: VarDeclKind) -> Self {
        match kind {
            VarDeclKind::Const => Self::Const,
            VarDeclKind::Let => Self::Let,
            VarDeclKind::Var => Self::Var,
        }
    }
}

/// A function's own `let`, `var` or `const` declared once in its body
/// (carrick#3504 S1b, S2), with its initialiser read in the body's scope:
/// the binding table takes it under the function's key, with the census's
/// writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LocalBinding {
    pub(super) key: BindingKey,
    /// The 1-based line its name is declared on.
    pub(super) line: u32,
    pub(super) init: Vec<ValueAt>,
    pub(super) kind: BindingKind,
    /// What the initialiser states as text (carrick#3504 S2).
    pub(super) text: Option<ValueAt>,
    /// The body writes the name again: the value readers read it (S1b).
    /// Otherwise the scope holds it and only the text reader needs it here.
    pub(super) reassigned: bool,
    /// As [`ModuleBinding::plain`].
    pub(super) plain: bool,
    /// Declared in a block of the body, not at its top level: the call
    /// walker's declarator visit pushes it, [`Reader::body`] never does.
    pub(super) block: bool,
    /// A parameter's default, kept as a binding for the text reader
    /// ([`ParamValues::defaulted_names`]). Only a definition's is in the
    /// table: a nested function's parameter has no function of its own, and
    /// [`param_bindings`] would mark every defaulted callback parameter as
    /// colliding with it.
    pub(super) defaulted: bool,
    /// Which writes reach each read (carrick#3679 S8, [`flow::reaching`]):
    /// a `let` the body declares once at its top level and writes again,
    /// where the flow places every write. [`module_bindings`] checks it
    /// against the census before the table keeps it.
    pub(super) flow: Option<flow::WrittenReads>,
    /// As [`ModuleBinding::elements`].
    pub(super) elements: Option<Vec<ValueAt>>,
    /// As [`ModuleBinding::list_frozen`].
    pub(super) list_frozen: bool,
    /// As [`ModuleBinding::element_tests`].
    pub(super) element_tests: BTreeMap<u32, Vec<ElementTest>>,
}

/// A placed assignment `name = value`, `name ??= value` or `name ||= value`
/// written directly in a body (not in a function written inside it), with
/// what the value may hold read in that body's scope.
#[derive(Debug, Clone)]
pub(super) struct BindingWrite {
    /// Where the assignment starts.
    pub(super) at: u32,
    pub(super) values: Vec<ValueAt>,
    /// What the value states as text (carrick#3504 S2b-4): the text reader
    /// reads a written `let` as its initialiser and each write.
    pub(super) text: ValueAt,
}

/// One write `this.<field> = value` in an instance member of a class
/// (carrick#3504 S4c), with what the value may hold read in that member's
/// scope. A class property's initialiser is one too, at the property's
/// start.
#[derive(Debug, Clone)]
pub(super) struct FieldWrite {
    pub(super) field: String,
    /// Where the write starts (discovery numbering): the key
    /// `ClassThis::writes` holds it by.
    pub(super) at: u32,
    pub(super) values: Vec<ValueAt>,
}

/// Every write of every binding in a module, by binding (the one write
/// census, section 2.4). Syntax alone: it places where each plain
/// assignment starts and marks every other form of write.
#[derive(Default)]
struct WriteCensus {
    writes: HashMap<BindingKey, Vec<u32>>,
    /// Where each `name += "text"` starts ([`is_text_append`]): a write no
    /// reader but the send side's flow places, so every other reader sees
    /// the binding as unplaceable ([`Self::is_unplaceable`]).
    appends: HashMap<BindingKey, Vec<u32>>,
    unplaceable: HashSet<BindingKey>,
    declared: HashMap<BindingKey, usize>,
    /// `with` or a direct `eval` may write any binding.
    opaque: bool,
    /// How many times a binding is named, its declaration's own name
    /// included (carrick#3504 S2, the escape census).
    references: HashMap<BindingKey, usize>,
    /// How many of those are the object of an entry read (`R.a`, `R[k]`).
    entry_reads: HashMap<BindingKey, usize>,
    /// An entry of the binding is written, updated, deleted or called as a
    /// method (`R.a = x`, `R.a++`, `delete R.a`, `R.list.push(x)`): the
    /// object it holds may change.
    entry_escapes: HashSet<BindingKey>,
    /// How many of the references are `new C(…)` (carrick#3504 S2b-6).
    constructions: HashMap<BindingKey, usize>,
    /// How many of the references are `class D extends C`.
    extensions: HashMap<BindingKey, usize>,
    /// The key of every member something writes, updates or deletes
    /// anywhere in the module (`X.P = v`, `this.P++`, `delete X.P`, a
    /// pattern target): a static field with such a key may change.
    written_keys: HashSet<String>,
    /// A member with a computed key is written: any static field may change.
    written_computed: bool,
    /// Every class that extends a named class (carrick#3504 S2b-7): its own
    /// name (`None` for a class expression), what it extends and the plain
    /// keys of its members. A subclass may redeclare a getter.
    class_edges: Vec<ClassEdge>,
    /// The name of the class declaration whose body is being visited.
    next_class_name: Option<BindingKey>,
    /// How many of the references are the object of a member read, directly
    /// or through a fallback, a condition or a wrapper (`client.get`,
    /// `(a ?? client).get`): the binding's value is only read through a
    /// member (carrick#2448).
    member_bases: HashMap<BindingKey, usize>,
    /// An entry of the binding, however nested, is assigned, updated or
    /// deleted, through the binding or through a fallback of it
    /// (`(a ?? client).get = f`).
    written_through: HashSet<BindingKey>,
    /// Where each call or construction that is handed the binding as an
    /// argument starts (carrick#3504 S5a).
    handed: HashMap<BindingKey, Vec<u32>>,
    /// Where each reference starts that only tests the binding (`if (c)`,
    /// `!c`, `c && …`) or is a function's `return c` (carrick#3670, ruling
    /// R5): neither hands the object to anything a factory's returned
    /// object is not handed to.
    tested_or_returned: HashMap<BindingKey, HashSet<u32>>,
    /// How many of the references are the list a `for…of` loops over
    /// (`for (const x of LIST)`, carrick#2093).
    loop_lists: HashMap<BindingKey, usize>,
    /// Each binding the module exports by name as its default
    /// (`export default services`): one of its references, which publishes
    /// the binding as `export const` does.
    exported_default: HashSet<BindingKey>,
    /// A member of the binding that changes an array in place is read
    /// (`LIST.push`, `LIST?.sort`, `LIST['splice']`): the list may change.
    list_mutated: HashSet<BindingKey>,
}

/// The members that change an array in place: what a loop over a list
/// reads as the list being changed (carrick#2093). The value resolver owns
/// this set; the sidecar's loop reader keeps a copy until it retires
/// (carrick#3188).
const ARRAY_MUTATORS: [&str; 9] = [
    "push",
    "pop",
    "shift",
    "unshift",
    "splice",
    "sort",
    "reverse",
    "fill",
    "copyWithin",
];

/// A class that extends a named class.
struct ClassEdge {
    name: Option<BindingKey>,
    extends: BindingKey,
    keys: HashSet<String>,
}

/// Every binding a pattern writes.
#[derive(Default)]
struct PatternNames(Vec<BindingKey>);

impl Visit for PatternNames {
    fn visit_binding_ident(&mut self, binding: &BindingIdent) {
        self.0.push(ident_key(&binding.id));
    }
}

/// The name a wrapped assignment target writes (`(s)`, `s!`, `s as T`),
/// when the wrappers hold a bare name and no member.
struct WrappedName(Option<BindingKey>);

impl Visit for WrappedName {
    fn visit_ident(&mut self, ident: &Ident) {
        self.0.get_or_insert_with(|| ident_key(ident));
    }
    fn visit_member_expr(&mut self, _: &MemberExpr) {}
    fn visit_ts_type(&mut self, _: &TsType) {}
}

impl WriteCensus {
    fn mark(&mut self, pat: &impl VisitWith<PatternNames>) {
        let mut names = PatternNames::default();
        pat.visit_with(&mut names);
        self.unplaceable.extend(names.0);
    }

    /// Notes that an entry of the binding at the root of `expr` may change.
    fn escape(&mut self, expr: &Expr) {
        if let Some(key) = entry_root(expr) {
            self.entry_escapes.insert(key);
        }
    }

    /// Whether the module only ever reads the object `key` holds through
    /// its entries, and no importer or other holder can change it
    /// (carrick#3504 S2): the binding is not exported, nothing writes it or
    /// one of its entries, and every reference but its declaration is an
    /// entry read. An entry passed on (`f(R.a)`) is a string leaf to the
    /// text reader: no callee can change it.
    fn entries_kept(&self, key: &BindingKey, exported: bool) -> bool {
        let count = |counts: &HashMap<BindingKey, usize>| counts.get(key).copied().unwrap_or(0);
        !exported
            && !self.is_unplaceable(key)
            && !self.writes.contains_key(key)
            && !self.entry_escapes.contains(key)
            && count(&self.references) == count(&self.entry_reads) + 1
    }

    /// [`Self::entries_kept`], except that the binding may also be handed to
    /// calls as an argument (`create(opts)`): the caller judges those calls
    /// ([`ModuleBinding::handed`]).
    fn entries_handed(&self, key: &BindingKey, exported: bool) -> bool {
        let count = |counts: &HashMap<BindingKey, usize>| counts.get(key).copied().unwrap_or(0);
        let handed = self.handed.get(key).map_or(0, Vec::len);
        handed > 0
            && !exported
            && !self.is_unplaceable(key)
            && !self.writes.contains_key(key)
            && !self.entry_escapes.contains(key)
            && count(&self.references) == count(&self.entry_reads) + handed + 1
    }

    /// Notes the names a call or construction at `at` is handed as
    /// arguments.
    fn hand_on(&mut self, at: u32, args: &[ExprOrSpread]) {
        for arg in args {
            if arg.spread.is_some() {
                continue;
            }
            if let Expr::Ident(ident) = crate::graphql_document_sites::unwrap_expression(&arg.expr)
            {
                self.handed.entry(ident_key(ident)).or_default().push(at);
            }
        }
    }

    /// Notes that the member `expr` names (if it is one) is written.
    fn write_member(&mut self, expr: &Expr) {
        let mut expr = expr;
        loop {
            match expr {
                Expr::Paren(paren) => expr = &paren.expr,
                Expr::TsNonNull(inner) => expr = &inner.expr,
                Expr::TsAs(inner) => expr = &inner.expr,
                _ => break,
            }
        }
        if let Expr::Member(member) = expr {
            match &member.prop {
                MemberProp::Ident(prop) => {
                    self.written_keys.insert(prop.sym.to_string());
                }
                MemberProp::PrivateName(_) => {}
                MemberProp::Computed(_) => self.written_computed = true,
            }
        }
    }

    /// Whether nothing in the module changes the static field `key` of the
    /// class `class` after its declaration (carrick#3504 S2b-6): the class
    /// is not exported, nothing writes it or one of its entries, and every
    /// reference to it is an entry read, a construction or an `extends`; and
    /// no member with that key is written anywhere (`D.P = v` on a subclass,
    /// `this.P = v` in a static method).
    fn static_field_kept(&self, class: &BindingKey, key: &str, exported: bool) -> bool {
        let count = |counts: &HashMap<BindingKey, usize>| counts.get(class).copied().unwrap_or(0);
        !exported
            && !self.is_unplaceable(class)
            && !self.writes.contains_key(class)
            && !self.entry_escapes.contains(class)
            && !self.written_computed
            && !self.written_keys.contains(key)
            && count(&self.references)
                == count(&self.entry_reads)
                    + count(&self.constructions)
                    + count(&self.extensions)
                    + 1
    }

    /// Whether the getter `key` of the class `class` returns the same value
    /// wherever it is read (carrick#3504 S2b-7): the class is kept exactly as
    /// a static field's is, and no class extending it, however far down,
    /// declares a member with that key. A class expression extending it has
    /// no name to follow, so its subclasses are unknown.
    fn getter_kept(&self, class: &BindingKey, key: &str, exported: bool) -> bool {
        if !self.static_field_kept(class, key, exported) {
            return false;
        }
        let mut frontier = vec![class.clone()];
        let mut seen = HashSet::new();
        while let Some(parent) = frontier.pop() {
            if !seen.insert(parent.clone()) {
                continue;
            }
            for edge in self
                .class_edges
                .iter()
                .filter(|edge| edge.extends == parent)
            {
                match &edge.name {
                    Some(name) if !edge.keys.contains(key) => frontier.push(name.clone()),
                    _ => return false,
                }
            }
        }
        true
    }

    /// A write the readers cannot place: a compound or `&&=` assignment,
    /// an update, a destructuring target, a loop head, a second
    /// declaration, or `with` or `eval` in the module (soundness rule 1).
    fn is_unplaceable(&self, key: &BindingKey) -> bool {
        self.opaque
            || self.unplaceable.contains(key)
            || self.appends.contains_key(key)
            || self.declared.get(key).copied().unwrap_or(0) > 1
    }

    /// What the census places for every binding, kept for a reader of one
    /// the binding table does not hold ([`PlacedWrites`]).
    fn placed_writes(&self) -> PlacedWrites {
        PlacedWrites {
            writes: self.writes.clone(),
            appends: self.appends.clone(),
            unplaceable: self
                .unplaceable
                .iter()
                .chain(
                    self.declared
                        .iter()
                        .filter(|(_, count)| **count > 1)
                        .map(|(key, _)| key),
                )
                .cloned()
                .collect(),
            opaque: self.opaque,
        }
    }
}

/// The write census's verdict on every binding of a module, by binding
/// (section 2.4), kept beside the binding table: a local of a function
/// written in place (a handler passed to the call that runs it) is in no
/// table entry, and a guard comparing it reads its writes here (carrick#3504
/// S7b-1).
#[derive(Debug, Clone, Default)]
pub(super) struct PlacedWrites {
    writes: HashMap<BindingKey, Vec<u32>>,
    /// Where each text append (`name += "text"`) starts.
    appends: HashMap<BindingKey, Vec<u32>>,
    /// Written in a form no reader states, or declared twice. An appended
    /// name is not in it for that alone ([`Self::of_written`]).
    unplaceable: HashSet<BindingKey>,
    /// `with` or a direct `eval` may write any binding.
    opaque: bool,
}

impl PlacedWrites {
    /// Where each plain assignment to `key` starts, when every write of it
    /// is one ([`WriteCensus::is_unplaceable`]); `None` otherwise, a text
    /// append included.
    pub(super) fn of(&self, key: &BindingKey) -> Option<&[u32]> {
        if self.opaque || self.unplaceable.contains(key) || self.appends.contains_key(key) {
            return None;
        }
        Some(self.writes.get(key).map_or(&[], Vec::as_slice))
    }

    /// Where each plain assignment and each text append to `key` starts:
    /// what the send side's flow reads ([`flow::reaching`]), for the census
    /// check ([`super::alternatives::Alternation::census_checked`]). `None`
    /// when the module is opaque, the name is declared twice or it is
    /// written in any other form.
    pub(super) fn of_written(&self, key: &BindingKey) -> Option<BTreeSet<u32>> {
        if self.opaque || self.unplaceable.contains(key) {
            return None;
        }
        Some(
            self.writes
                .get(key)
                .into_iter()
                .chain(self.appends.get(key))
                .flatten()
                .copied()
                .collect(),
        )
    }
}

impl WriteCensus {
    /// Whether the module only ever reads the object `key` holds through a
    /// member, and never changes it (carrick#2448, soundness rule 2.3.3):
    /// nothing assigns the name or an entry of it, deletes one, or hands the
    /// object on, spreads it or exports it. Calling a member is a read.
    /// `references` is the uses plus the one declaration (or import
    /// specifier) that names it. A module that exports or imports the
    /// binding is judged here for its own half; the importers' half is
    /// [`Resolver`]'s.
    fn object_kept(&self, key: &BindingKey) -> bool {
        let count = |counts: &HashMap<BindingKey, usize>| counts.get(key).copied().unwrap_or(0);
        !self.is_unplaceable(key)
            && !self.writes.contains_key(key)
            && !self.written_through.contains(key)
            && count(&self.references) == count(&self.member_bases) + 1
    }

    /// Whether the object a module binding holds is each value placed in it
    /// (carrick#3670, ruling R5): besides its declaration and member reads,
    /// its only references are plain writes the census places, truthiness
    /// tests and `return <name>`, and nothing is written through it. A
    /// returned binding reaches its holders as a factory's returned literal
    /// does, which [`Resolver::objects_of`] already reads. A binding handed
    /// to a call stays refused (carrick#3504 S5a).
    fn object_held(&self, key: &BindingKey) -> bool {
        let count = |counts: &HashMap<BindingKey, usize>| counts.get(key).copied().unwrap_or(0);
        let writes = self.writes.get(key).map_or(0, Vec::len);
        let tested = self.tested_or_returned.get(key).map_or(0, HashSet::len);
        !self.is_unplaceable(key)
            && !self.written_through.contains(key)
            && count(&self.references)
                == count(&self.member_bases)
                    + writes
                    + tested
                    + usize::from(self.exported_default.contains(key))
                    + 1
    }

    /// Whether the module never changes the list `key` holds (carrick#2093):
    /// nothing writes the name or an entry of it, no member that changes an
    /// array in place is read off it, and every reference but its
    /// declaration is a member read or the list of a `for…of`. A list
    /// handed to a call, spread, returned or exported by name is refused:
    /// whoever holds it may change it. An importer's half is the reader's.
    fn list_kept(&self, key: &BindingKey) -> bool {
        let count = |counts: &HashMap<BindingKey, usize>| counts.get(key).copied().unwrap_or(0);
        !self.is_unplaceable(key)
            && !self.writes.contains_key(key)
            && !self.written_through.contains(key)
            && !self.list_mutated.contains(key)
            && count(&self.references) == count(&self.member_bases) + count(&self.loop_lists) + 1
    }

    /// [`Self::list_kept`], and nothing can reach an element but the one
    /// loop over the list (carrick#4266): its only reference besides its
    /// declaration is one `for…of`. A member read (`LIST[0]`, `LIST.find`)
    /// may hand an element on, and a second loop may change one through its
    /// head; the head of the one loop is the reader's to judge
    /// ([`ModuleBinding::entries_kept`]).
    fn elements_kept(&self, key: &BindingKey) -> bool {
        let count = |counts: &HashMap<BindingKey, usize>| counts.get(key).copied().unwrap_or(0);
        self.list_kept(key) && count(&self.loop_lists) == 1 && count(&self.references) == 2
    }

    /// Notes each binding `expr` only tests for truthiness: a name, or
    /// either side of `&&`, `||` or `??` or the operand of `!`, in a test.
    fn test_use(&mut self, expr: &Expr) {
        match expr {
            Expr::Ident(ident) => {
                self.tested_or_returned
                    .entry(ident_key(ident))
                    .or_default()
                    .insert(ident.span.lo.0);
            }
            Expr::Paren(inner) => self.test_use(&inner.expr),
            Expr::Unary(unary) if unary.op == UnaryOp::Bang => self.test_use(&unary.arg),
            Expr::Bin(bin)
                if matches!(
                    bin.op,
                    BinaryOp::NullishCoalescing | BinaryOp::LogicalOr | BinaryOp::LogicalAnd
                ) =>
            {
                self.test_use(&bin.left);
                self.test_use(&bin.right);
            }
            _ => {}
        }
    }

    /// Notes that an entry of each binding at the root of `expr` is
    /// written.
    fn write_through(&mut self, expr: &Expr) {
        let mut roots = Vec::new();
        member_leaves(expr, true, &mut roots);
        self.written_through.extend(roots);
    }
}

/// The bindings an expression may be, as the object of a member read: a name,
/// either side of a fallback, either branch of a condition, through parens,
/// non-null marks and type assertions. With `through_members` a member read
/// is followed to its object too (`a.b.c` is rooted at `a`).
fn member_leaves(expr: &Expr, through_members: bool, out: &mut Vec<BindingKey>) {
    match expr {
        Expr::Ident(ident) => out.push(ident_key(ident)),
        Expr::Paren(inner) => member_leaves(&inner.expr, through_members, out),
        Expr::TsAs(inner) => member_leaves(&inner.expr, through_members, out),
        Expr::TsSatisfies(inner) => member_leaves(&inner.expr, through_members, out),
        Expr::TsConstAssertion(inner) => member_leaves(&inner.expr, through_members, out),
        Expr::TsTypeAssertion(inner) => member_leaves(&inner.expr, through_members, out),
        Expr::TsNonNull(inner) => member_leaves(&inner.expr, through_members, out),
        Expr::Bin(bin)
            if matches!(
                bin.op,
                BinaryOp::NullishCoalescing | BinaryOp::LogicalOr | BinaryOp::LogicalAnd
            ) =>
        {
            member_leaves(&bin.left, through_members, out);
            member_leaves(&bin.right, through_members, out);
        }
        Expr::Cond(cond) => {
            member_leaves(&cond.cons, through_members, out);
            member_leaves(&cond.alt, through_members, out);
        }
        Expr::Member(member) if through_members => member_leaves(&member.obj, through_members, out),
        Expr::OptChain(chain) if through_members => {
            if let OptChainBase::Member(member) = &*chain.base {
                member_leaves(&member.obj, through_members, out);
            }
        }
        _ => {}
    }
}

/// The binding at the root of an entry chain: `R` in `R.a`, `R.a.b`,
/// `R.list[0]`, `(R.a)!`.
fn entry_root(expr: &Expr) -> Option<BindingKey> {
    match expr {
        Expr::Member(member) => member_root(member),
        Expr::Paren(paren) => entry_root(&paren.expr),
        Expr::TsNonNull(inner) => entry_root(&inner.expr),
        _ => None,
    }
}

/// [`entry_root`] of a member read.
fn member_root(member: &MemberExpr) -> Option<BindingKey> {
    match &*member.obj {
        Expr::Ident(ident) => Some(ident_key(ident)),
        other => entry_root(other),
    }
}

/// The assignment operators whose right side is a value the binding holds:
/// `=`, and `??=` and `||=`, which keep the earlier value or take the new
/// one (carrick#3504 S2b-4). `&&=`, `+=` and the other compound forms
/// compute a value no reader states.
pub(super) fn is_placed_assign(op: AssignOp) -> bool {
    matches!(
        op,
        AssignOp::Assign | AssignOp::NullishAssign | AssignOp::OrAssign
    )
}

/// `+=` whose right side is a string or template literal: string
/// concatenation whatever the target holds, so the send side's flow reads it
/// as the ways that reach the target followed by that text (carrick#3679
/// S8). `page += 2` and `url += suffix` are not.
pub(super) fn is_text_append(assign: &AssignExpr) -> bool {
    assign.op == AssignOp::AddAssign
        && matches!(
            crate::graphql_document_sites::unwrap_expression(&assign.right),
            Expr::Lit(Lit::Str(_)) | Expr::Tpl(_)
        )
}

/// The object pattern of a destructuring assignment target when every
/// property is a plain key bound to a plain name with no default
/// (carrick#3504 S2b-5).
pub(super) fn plain_object_target(target: &AssignTargetPat) -> Option<&ObjectPat> {
    let AssignTargetPat::Object(object) = target else {
        return None;
    };
    let members = pattern_members(object);
    (members.len() == object.props.len() && members.iter().all(|member| member.default.is_none()))
        .then_some(object)
}

impl Visit for WriteCensus {
    fn visit_assign_expr(&mut self, assign: &AssignExpr) {
        match &assign.left {
            AssignTarget::Simple(SimpleAssignTarget::Ident(binding)) => {
                let key = ident_key(&binding.id);
                if is_placed_assign(assign.op) {
                    self.writes.entry(key).or_default().push(assign.span.lo.0);
                } else if is_text_append(assign) {
                    self.appends.entry(key).or_default().push(assign.span.lo.0);
                } else {
                    self.unplaceable.insert(key);
                }
            }
            // `({ a, k: b } = obj)`: one placed write per plain key, at the
            // property's start (carrick#3504 S2b-5). Any other target
            // (array, nested, rest, computed key, default) is unplaceable.
            AssignTarget::Pat(pat) => match plain_object_target(pat) {
                Some(object) => {
                    for member in pattern_members(object) {
                        self.writes
                            .entry(ident_key(&member.bound.id))
                            .or_default()
                            .push(member.span.lo.0);
                    }
                }
                None => self.mark(pat),
            },
            // `R.a = x`: an entry of `R` changes.
            AssignTarget::Simple(SimpleAssignTarget::Member(member)) => {
                if let Some(key) = member_root(member) {
                    self.entry_escapes.insert(key);
                }
                self.write_member(&Expr::Member(member.clone()));
                self.write_through(&member.obj);
            }
            // `(s) = …`, `s! = …`, `(s as T) = …`: the binding is written in
            // a form no reader places. A member target writes a property,
            // not the binding.
            AssignTarget::Simple(
                SimpleAssignTarget::Paren(_)
                | SimpleAssignTarget::TsAs(_)
                | SimpleAssignTarget::TsSatisfies(_)
                | SimpleAssignTarget::TsNonNull(_)
                | SimpleAssignTarget::TsTypeAssertion(_)
                | SimpleAssignTarget::TsInstantiation(_),
            ) => {
                let mut names = WrappedName(None);
                assign.left.visit_with(&mut names);
                if let Some(key) = names.0 {
                    self.unplaceable.insert(key);
                }
            }
            _ => {}
        }
        assign.visit_children_with(self);
    }

    fn visit_update_expr(&mut self, update: &UpdateExpr) {
        if let Expr::Ident(ident) = crate::graphql_document_sites::unwrap_expression(&update.arg) {
            self.unplaceable.insert(ident_key(ident));
        }
        if let Expr::Member(member) = crate::graphql_document_sites::unwrap_expression(&update.arg)
        {
            self.write_through(&member.obj);
        }
        self.escape(&update.arg);
        self.write_member(&update.arg);
        update.visit_children_with(self);
    }

    fn visit_new_expr(&mut self, new: &NewExpr) {
        if let Expr::Ident(ident) = &*new.callee {
            *self.constructions.entry(ident_key(ident)).or_default() += 1;
        }
        self.hand_on(new.span.lo.0, new.args.as_deref().unwrap_or_default());
        new.visit_children_with(self);
    }

    fn visit_class_decl(&mut self, decl: &ClassDecl) {
        self.next_class_name = Some(ident_key(&decl.ident));
        decl.visit_children_with(self);
    }

    fn visit_class(&mut self, class: &Class) {
        let name = self.next_class_name.take();
        if let Some(Expr::Ident(ident)) = class.super_class.as_deref() {
            *self.extensions.entry(ident_key(ident)).or_default() += 1;
            self.class_edges.push(ClassEdge {
                name,
                extends: ident_key(ident),
                keys: class.body.iter().filter_map(member_key).collect(),
            });
        }
        class.visit_children_with(self);
    }

    fn visit_pat(&mut self, pat: &Pat) {
        // `[X.P] = …`, `({ a: X.P } = …)`, `for (X.P of …)`.
        if let Pat::Expr(expr) = pat {
            self.write_member(expr);
        }
        pat.visit_children_with(self);
    }

    fn visit_unary_expr(&mut self, unary: &UnaryExpr) {
        if unary.op == UnaryOp::Bang {
            self.test_use(&unary.arg);
        }
        if unary.op == UnaryOp::Delete {
            self.escape(&unary.arg);
            self.write_member(&unary.arg);
            if let Expr::Member(member) =
                crate::graphql_document_sites::unwrap_expression(&unary.arg)
            {
                self.write_through(&member.obj);
            }
        }
        unary.visit_children_with(self);
    }

    fn visit_member_expr(&mut self, member: &MemberExpr) {
        if let Expr::Ident(ident) = &*member.obj {
            *self.entry_reads.entry(ident_key(ident)).or_default() += 1;
        }
        let mut bases = Vec::new();
        member_leaves(&member.obj, false, &mut bases);
        let mutator = match &member.prop {
            MemberProp::Ident(prop) => ARRAY_MUTATORS.contains(&prop.sym.as_ref()),
            MemberProp::Computed(computed) => !matches!(
                crate::graphql_document_sites::unwrap_expression(&computed.expr),
                Expr::Lit(Lit::Num(_))
            ),
            MemberProp::PrivateName(_) => false,
        };
        for base in bases {
            if mutator {
                self.list_mutated.insert(base.clone());
            }
            *self.member_bases.entry(base).or_default() += 1;
        }
        member.visit_children_with(self);
    }

    fn visit_export_default_expr(&mut self, export: &ExportDefaultExpr) {
        if let Expr::Ident(name) = crate::request_summary::unwrap_value(&export.expr) {
            self.exported_default.insert(ident_key(name));
        }
        export.visit_children_with(self);
    }

    fn visit_for_of_stmt(&mut self, stmt: &ForOfStmt) {
        if let Expr::Ident(list) = crate::request_summary::unwrap_value(&stmt.right) {
            *self.loop_lists.entry(ident_key(list)).or_default() += 1;
        }
        stmt.visit_children_with(self);
    }

    fn visit_ident(&mut self, ident: &Ident) {
        *self.references.entry(ident_key(ident)).or_default() += 1;
    }

    fn visit_for_head(&mut self, head: &ForHead) {
        if let ForHead::Pat(pat) = head {
            self.mark(&**pat);
        }
        head.visit_children_with(self);
    }

    fn visit_var_declarator(&mut self, declarator: &VarDeclarator) {
        let mut names = PatternNames::default();
        declarator.name.visit_with(&mut names);
        for name in names.0 {
            *self.declared.entry(name).or_default() += 1;
        }
        // `const { a } = OBJ` reads keys of `OBJ`, as `OBJ.a` does
        // (carrick#3504 S2b-3).
        if let (Pat::Object(_), Some(init)) = (&declarator.name, &declarator.init)
            && let Expr::Ident(source) = crate::graphql_document_sites::unwrap_expression(init)
        {
            *self.entry_reads.entry(ident_key(source)).or_default() += 1;
        }
        declarator.visit_children_with(self);
    }

    fn visit_with_stmt(&mut self, with: &WithStmt) {
        self.opaque = true;
        with.visit_children_with(self);
    }

    fn visit_call_expr(&mut self, call: &CallExpr) {
        self.hand_on(call.span.lo.0, &call.args);
        if let Callee::Expr(callee) = &call.callee {
            if matches!(&**callee, Expr::Ident(ident) if ident.sym == "eval") {
                self.opaque = true;
            }
            // `R.list.push(x)`, `R.reverse()`: a method called on an entry
            // may change the object. An entry passed as an argument is not
            // counted: the text reader reads only string entries, which no
            // callee can change.
            self.escape(callee);
            // `Object.defineProperty(o, 'k', …)` writes a member in a form
            // no reader places (carrick#3504 S2b-7).
            if let Expr::Member(member) = &**callee
                && let MemberProp::Ident(prop) = &member.prop
                && matches!(
                    &*prop.sym,
                    "defineProperty" | "defineProperties" | "setPrototypeOf"
                )
            {
                self.written_computed = true;
            }
        }
        call.visit_children_with(self);
    }

    fn visit_if_stmt(&mut self, stmt: &IfStmt) {
        self.test_use(&stmt.test);
        stmt.visit_children_with(self);
    }

    fn visit_while_stmt(&mut self, stmt: &WhileStmt) {
        self.test_use(&stmt.test);
        stmt.visit_children_with(self);
    }

    fn visit_do_while_stmt(&mut self, stmt: &DoWhileStmt) {
        self.test_use(&stmt.test);
        stmt.visit_children_with(self);
    }

    fn visit_for_stmt(&mut self, stmt: &ForStmt) {
        if let Some(test) = &stmt.test {
            self.test_use(test);
        }
        stmt.visit_children_with(self);
    }

    fn visit_cond_expr(&mut self, cond: &CondExpr) {
        self.test_use(&cond.test);
        cond.visit_children_with(self);
    }

    // `c && x` is `x` or a falsy `c`: no object is handed on through `c`.
    fn visit_bin_expr(&mut self, bin: &BinExpr) {
        if bin.op == BinaryOp::LogicalAnd {
            self.test_use(&bin.left);
        }
        bin.visit_children_with(self);
    }

    // `return c` hands the object to the function's callers, as a factory's
    // returned literal is handed (carrick#3670, ruling R5).
    fn visit_return_stmt(&mut self, stmt: &ReturnStmt) {
        if let Some(arg) = &stmt.arg {
            let mut arg: &Expr = arg;
            while let Expr::Paren(inner) = arg {
                arg = &inner.expr;
            }
            if let Expr::Ident(ident) = arg {
                self.tested_or_returned
                    .entry(ident_key(ident))
                    .or_default()
                    .insert(ident.span.lo.0);
            }
        }
        stmt.visit_children_with(self);
    }

    fn visit_ts_type(&mut self, _: &TsType) {}
}

/// What [`module_bindings`] returns: each binding by its line and name, the
/// imports the module only reads a member of and never changes, and where a
/// receiver is written through (carrick#3504 S5b), and the write census's
/// verdict on every binding ([`PlacedWrites`], carrick#3504 S7b-1).
pub(super) type ModuleBindings = (
    HashMap<(u32, String), ModuleBinding>,
    HashSet<String>,
    HashSet<(u32, u32)>,
    PlacedWrites,
);

/// Each module-scope binding a plain name declares, with its initialiser
/// read in module scope and every write the census finds (carrick#3504 S1),
/// each function's own `let` its body writes again, under the function's key
/// (S1b), and what each states as text (S2): every plain-name local a top
/// level definition's own body declares once, and every enum at any depth.
/// A declaration in a block, a local of a function written inside a body
/// and a function declared in a body are in the table too ([`Declared`],
/// carrick#3794), refused by every reader until its own step opens them
/// ([`ModuleBinding::scoped_entry`]). Two bindings declared on one line with
/// one name are each unplaceable: no row says which one a use means. The
/// census's own verdict comes back beside the table ([`PlacedWrites`]).
pub(super) fn module_bindings(
    module: &Module,
    source_map: &Lrc<SourceMap>,
    reader: &Reader<'_>,
    scope: &Scope<'_>,
    functions: &HashMap<String, FnIr>,
    module_level: &FnIr,
    constructor_defaults: &[FnIr],
) -> ModuleBindings {
    let mut census = WriteCensus::default();
    module.visit_with(&mut census);
    // Each import this module only reads a member of, and never changes: a
    // module that imports a binding judges its half of whether the
    // declaring module's object is kept (carrick#2448).
    let mut kept_imports: HashSet<String> = HashSet::new();
    for item in &module.body {
        if let ModuleItem::ModuleDecl(ModuleDecl::Import(import)) = item {
            for specifier in &import.specifiers {
                let local = match specifier {
                    ImportSpecifier::Named(named) => &named.local,
                    ImportSpecifier::Default(default) => &default.local,
                    ImportSpecifier::Namespace(_) => continue,
                };
                if census.object_kept(&ident_key(local)) {
                    kept_imports.insert(local.sym.to_string());
                }
            }
        }
    }
    // Discovery numbering is the extract's own: spans need no shift.
    let identity = |lo: u32| lo;
    let mut out: HashMap<(u32, String), ModuleBinding> = HashMap::new();
    for item in &module.body {
        if let Some((class, exported)) = module_class_decl(item) {
            static_fields(class, exported, &census, source_map, &mut out);
            continue;
        }
        let Some(var) = module_var_decl(item) else {
            continue;
        };
        let exported = matches!(item, ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(_)));
        for declarator in &var.decls {
            // `const { a, b: name } = init`: each plain key is a binding of
            // its own (carrick#3504 S2b-3). The text reader reads its text;
            // the value entry is the member read, held for the value
            // readers that take destructured bindings later (S4).
            if let (Pat::Object(pattern), Some(init)) =
                (&declarator.name, declarator.init.as_deref())
            {
                for member in pattern_members(pattern) {
                    let key = ident_key(&member.bound.id);
                    let line = source_map.lookup_char_pos(member.bound.id.span.lo).line as u32;
                    let read = member.read(init);
                    let binding = ModuleBinding {
                        declared: Declared::Module,
                        init: reader.value_of(&read, scope, &guards::Bound::default()),
                        writes: census.writes.get(&key).cloned().unwrap_or_default(),
                        unplaceable: census.is_unplaceable(&key),
                        kind: var.kind.into(),
                        text: Some(member.text(init, &identity)),
                        entries_kept: false,
                        entries_handed: false,
                        handed: Vec::new(),
                        exported: false,
                        text_only: true,
                        destructured: true,
                        object_kept: false,
                        plain: false,
                        // Module-level writes may run in any function, in
                        // any order (carrick#3679 S8 P7).
                        reads: BTreeMap::new(),
                        elements: None,
                        list_frozen: false,
                        list_kept: false,
                        element_tests: BTreeMap::new(),
                        elements_kept: false,
                    };
                    out.insert((line, member.bound.id.sym.to_string()), binding);
                }
                continue;
            }
            let Pat::Ident(ident) = &declarator.name else {
                continue;
            };
            let key = ident_key(&ident.id);
            let line = source_map.lookup_char_pos(ident.id.span.lo).line as u32;
            let init = declarator.init.as_deref();
            let exported = exported || census.exported_default.contains(&key);
            let binding = ModuleBinding {
                declared: Declared::Module,
                init: init
                    .map(|init| reader.value_of(init, scope, &guards::Bound::default()))
                    .unwrap_or_default(),
                writes: census.writes.get(&key).cloned().unwrap_or_default(),
                unplaceable: census.is_unplaceable(&key),
                kind: var.kind.into(),
                text: init.map(|init| text_of(init, &identity)),
                entries_kept: census.entries_kept(&key, exported),
                entries_handed: census.entries_handed(&key, exported),
                handed: census.handed.get(&key).cloned().unwrap_or_default(),
                exported,
                text_only: false,
                destructured: false,
                object_kept: census.object_held(&key),
                plain: true,
                reads: BTreeMap::new(),
                elements: init
                    .filter(|_| var.kind == VarDeclKind::Const)
                    .and_then(|init| text::list_of(init, &identity)),
                list_frozen: init.is_some_and(text::written_as_const),
                list_kept: census.list_kept(&key),
                element_tests: BTreeMap::new(),
                elements_kept: census.elements_kept(&key),
            };
            out.insert((line, ident.id.sym.to_string()), binding);
        }
    }
    let mut enums = Enums {
        source_map,
        found: Vec::new(),
    };
    module.visit_with(&mut enums);
    for (at, text) in enums.found {
        out.entry(at).or_insert_with(|| ModuleBinding {
            kind: BindingKind::Enum,
            text: Some(text),
            ..ModuleBinding::default()
        });
    }
    // Every function the file writes, each under the scope that owns its
    // locals (carrick#3794): a definition's own, then every function written
    // inside it, a module's blocks and the functions written there, and the
    // constructors' defaults.
    let mut keys: Vec<&String> = functions.keys().collect();
    keys.sort();
    let mut scoped: Vec<(&FnIr, Owner<'_>)> = keys
        .into_iter()
        .map(|key| (&functions[key], Owner::Definition(key.as_str())))
        .collect();
    scoped.push((module_level, Owner::Module));
    scoped.extend(constructor_defaults.iter().map(|ir| (ir, Owner::Detached)));
    for (ir, owner) in scoped {
        let mut taken = |local: &LocalBinding, declared: Declared| {
            // A loop head is written by each iteration (the census marks
            // it), and a `const` head is never written otherwise: only a
            // module that may write anything makes it unplaceable.
            let unplaceable = if local.kind == BindingKind::LoopElement {
                census.opaque
            } else {
                census.is_unplaceable(&local.key)
            };
            let binding = ModuleBinding {
                declared,
                init: local.init.clone(),
                writes: census.writes.get(&local.key).cloned().unwrap_or_default(),
                unplaceable,
                kind: local.kind,
                text: local.text.clone(),
                entries_kept: census.entries_kept(&local.key, false),
                entries_handed: census.entries_handed(&local.key, false),
                handed: census.handed.get(&local.key).cloned().unwrap_or_default(),
                exported: false,
                // The scope holds a body's own locals, not a function declared
                // in it: the value readers read that one here (carrick#3794).
                text_only: !local.block && !local.reassigned && local.kind != BindingKind::Function,
                destructured: false,
                object_kept: false,
                plain: local.plain,
                reads: flow_checked(local, &census),
                elements: local
                    .elements
                    .clone()
                    .filter(|_| local.kind == BindingKind::Const),
                list_frozen: local.list_frozen,
                list_kept: census.list_kept(&local.key),
                element_tests: local.element_tests.clone(),
                elements_kept: census.elements_kept(&local.key),
            };
            match out.entry((local.line, local.key.0.clone())) {
                std::collections::hash_map::Entry::Occupied(mut held) => {
                    held.get_mut().unplaceable = true;
                }
                std::collections::hash_map::Entry::Vacant(free) => {
                    free.insert(binding);
                }
            }
        };
        for local in &ir.local_bindings {
            let declared = match (owner, local.block) {
                (Owner::Definition(key), false) => Declared::Body(key.to_string()),
                (Owner::Definition(key), true) => Declared::Block(key.to_string()),
                (Owner::Module, true) => Declared::ModuleBlock,
                // A module has no top-level body of its own.
                (Owner::Module, false) => continue,
                (Owner::Detached, _) if local.defaulted => continue,
                (Owner::Detached, _) => Declared::Nested,
            };
            taken(local, declared);
        }
        let mut inner: Vec<&FnIr> = Vec::new();
        collect_written(ir, &mut inner);
        for ir in inner {
            for local in ir.local_bindings.iter().filter(|local| !local.defaulted) {
                taken(local, Declared::Nested);
            }
        }
    }
    (
        out,
        kept_imports,
        written_through_at(module, &census),
        census.placed_writes(),
    )
}

/// The flow's ways at each read of `local`, where the write census agrees
/// with it (D6, carrick#3679 S8): the census places every write of the
/// binding, the module has no `with` or `eval`, and the census's writes are
/// the flow's. Otherwise none, and every reader keeps the census's set.
fn flow_checked(local: &LocalBinding, census: &WriteCensus) -> BTreeMap<u32, Vec<flow::WayAt>> {
    let Some(found) = &local.flow else {
        return BTreeMap::new();
    };
    let mut placed: Vec<u32> = census.writes.get(&local.key).cloned().unwrap_or_default();
    let mut seen = found.writes.clone();
    placed.sort_unstable();
    seen.sort_unstable();
    if census.is_unplaceable(&local.key) || placed != seen {
        return BTreeMap::new();
    }
    found.reads.clone()
}

/// Whose locals a [`FnIr`] of [`module_bindings`]' walk holds.
#[derive(Clone, Copy)]
enum Owner<'a> {
    /// The definition keyed in [`FileIr::functions`].
    Definition(&'a str),
    /// The module's own statements.
    Module,
    /// A function no definition key names.
    Detached,
}

/// Every function written inside `ir`, at any depth: handed to a call, held
/// in a local, an object's method or a parameter's default
/// ([`param_bindings`]' walk).
fn collect_written<'f>(ir: &'f FnIr, out: &mut Vec<&'f FnIr>) {
    for inner in ir
        .nested
        .iter()
        .chain(&ir.detached)
        .chain(&ir.param_functions)
    {
        out.push(inner);
        collect_written(inner, out);
    }
}

/// The parameter table (carrick#3504 B10-1a): every plain name any function
/// of the file binds as a parameter, by the 1-based line the name is declared
/// on and the name, as a compiler row names a declaration (the key
/// [`module_bindings`] uses). A parameter is not a binding of that table:
/// every value reader of it would need to refuse it, and a parameter that
/// shares a line and name with a local would mark that local unplaceable.
///
/// `function` is the definition the parameter belongs to. A function written
/// as an argument of a call in a definition's, the module's or a keyed
/// detached body is read under its [`written_key`], the key the caller index
/// lists the calls that run it under (carrick#3814 slice 1). Any other
/// function written inside a body, deeper in or held in a local, has none,
/// and neither does a detached function: the caller index keys definitions
/// and those written keys only. A
/// function the module-level code writes outside any call keeps where it
/// starts (`owner_start`), and [`FileIr::place_definitions`] keys it by the
/// definition starting there, as the caller index does (carrick#2793). `written`
/// is the write census's verdict ([`PlacedWrites`]). A parameter collides with
/// another parameter, or with a `bindings` entry that is not its own default's
/// ([`ParamValues::defaulted_names`]) read as one binding.
pub(super) fn param_bindings(
    functions: &HashMap<String, FnIr>,
    module_level: &FnIr,
    constructor_defaults: &[FnIr],
    bindings: &HashMap<(u32, String), ModuleBinding>,
    writes: &PlacedWrites,
) -> HashMap<(u32, String), ParamAt> {
    type Found<'f> = Vec<(&'f ParamName, Option<String>, Option<u32>)>;
    /// The [`written_key`] of the function `body.nested[index]`, where
    /// `body` is one the caller index walks first (a definition's, the
    /// module's, or a detached one keyed as its own) and the function is
    /// written as an argument of one of its calls (carrick#3814 slice 1).
    fn written_in_call(body: &FnIr, index: usize, inner: &FnIr) -> Option<String> {
        let site = inner.site.as_ref()?;
        body.calls
            .iter()
            .chain(&body.optional_calls)
            .any(|call| {
                call.args
                    .iter()
                    .any(|arg| matches!(arg, Value::Callback(at) if *at == index))
            })
            .then(|| written_key(site.lo))
    }
    fn visit<'f>(
        ir: &'f FnIr,
        function: Option<String>,
        owner_start: Option<u32>,
        first: bool,
        out: &mut Found<'f>,
    ) {
        out.extend(
            ir.param_names
                .iter()
                .map(|name| (name, function.clone(), owner_start)),
        );
        for (index, inner) in ir.nested.iter().enumerate() {
            let written = first.then(|| written_in_call(ir, index, inner)).flatten();
            visit(inner, written, None, false, out);
        }
        for inner in ir.detached.iter().chain(&ir.param_functions) {
            visit(inner, None, None, false, out);
        }
    }
    let mut found: Found<'_> = Vec::new();
    let mut keys: Vec<&String> = functions.keys().collect();
    keys.sort();
    for key in keys {
        visit(&functions[key], Some(key.clone()), None, true, &mut found);
    }
    // A function the module-level code writes outside any call keeps where
    // it starts, the caller index's key for it (carrick#2793): what a
    // definition starting there is keyed by once the file is placed.
    found.extend(
        module_level
            .param_names
            .iter()
            .map(|name| (name, None, None)),
    );
    for (index, inner) in module_level.nested.iter().enumerate() {
        let written = written_in_call(module_level, index, inner);
        visit(inner, written, None, false, &mut found);
    }
    for inner in &module_level.detached {
        let start = inner.site.as_ref().map(|site| site.lo);
        visit(inner, None, start, start.is_some(), &mut found);
    }
    for inner in &module_level.param_functions {
        visit(inner, None, None, false, &mut found);
    }
    for ir in constructor_defaults {
        visit(ir, None, None, false, &mut found);
    }
    let mut shared: HashMap<(u32, &str), usize> = HashMap::new();
    for (name, _, _) in &found {
        *shared.entry((name.line, name.key.0.as_str())).or_default() += 1;
    }
    let mut out: HashMap<(u32, String), ParamAt> = HashMap::new();
    for (name, function, owner_start) in found {
        let at = (name.line, name.key.0.clone());
        let own = function.as_deref().is_some_and(|function| {
            bindings.get(&at).is_some_and(|binding| {
                binding.declared.function() == Some(function)
                    && !binding.unplaceable
                    && functions.get(function).is_some_and(|ir| {
                        ir.local_bindings
                            .iter()
                            .any(|local| local.key == name.key && local.line == name.line)
                    })
            })
        });
        let param = ParamAt {
            function,
            index: name.index,
            keys: name.keys.clone(),
            written: !matches!(writes.of(&name.key), Some([])),
            collides: shared[&(name.line, name.key.0.as_str())] > 1
                || (bindings.contains_key(&at) && !own),
            owner_start,
        };
        out.entry(at).or_insert(param);
    }
    out
}

/// Where every name of a binding the module writes through starts, as
/// `(lo, hi)` in discovery numbering (carrick#3504 S5b): the census's
/// `written_through`, read at a use by its span. A walk root's receiver is a
/// parameter no module binding row holds, so the use's span is how its
/// reader asks whether the instance's entries are written.
fn written_through_at(module: &Module, census: &WriteCensus) -> HashSet<(u32, u32)> {
    struct Names<'c> {
        census: &'c WriteCensus,
        at: HashSet<(u32, u32)>,
    }
    impl Visit for Names<'_> {
        fn visit_ident(&mut self, ident: &Ident) {
            if self.census.written_through.contains(&ident_key(ident)) {
                self.at.insert((ident.span.lo.0, ident.span.hi.0));
            }
        }
        fn visit_ts_type(&mut self, _: &TsType) {}
    }
    if census.written_through.is_empty() {
        return HashSet::new();
    }
    let mut names = Names {
        census,
        at: HashSet::new(),
    };
    module.visit_with(&mut names);
    names.at
}

/// The class a module item declares, and whether it is exported inline.
fn module_class_decl(item: &ModuleItem) -> Option<(&ClassDecl, bool)> {
    match item {
        ModuleItem::Stmt(Stmt::Decl(Decl::Class(class))) => Some((class, false)),
        ModuleItem::ModuleDecl(ModuleDecl::ExportDecl(export)) => match &export.decl {
            Decl::Class(class) => Some((class, true)),
            _ => None,
        },
        _ => None,
    }
}

/// The plain key a class member declares, whatever its kind.
fn member_key(member: &ClassMember) -> Option<String> {
    match member {
        ClassMember::ClassProp(prop) => plain_key(&prop.key),
        ClassMember::Method(method) => plain_key(&method.key),
        _ => None,
    }
    .map(str::to_string)
}

/// A plain (identifier) key a class member names.
fn plain_key(key: &PropName) -> Option<&str> {
    match key {
        PropName::Ident(ident) => Some(&ident.sym),
        _ => None,
    }
}

/// Each `static` property with a plain key and an initialiser the class
/// declares, as a [`BindingKind::StaticField`] entry keyed by the key's line
/// and name (carrick#3504 S2b-6). Its text is set only where nothing changes
/// the field after the declaration ([`WriteCensus::static_field_kept`]), the
/// property is the only static member with its key, and the class has no
/// decorator, static block or accessor; else the entry has no text.
fn static_fields(
    class: &ClassDecl,
    exported: bool,
    census: &WriteCensus,
    source_map: &Lrc<SourceMap>,
    out: &mut HashMap<(u32, String), ModuleBinding>,
) {
    let class_key = ident_key(&class.ident);
    let body = &class.class;
    let plain = body.decorators.is_empty()
        && !body.body.iter().any(|member| {
            matches!(
                member,
                ClassMember::StaticBlock(_) | ClassMember::AutoAccessor(_)
            )
        });
    let static_members_named = |name: &str| {
        body.body
            .iter()
            .filter(|member| match member {
                ClassMember::ClassProp(prop) => {
                    prop.is_static && plain_key(&prop.key) == Some(name)
                }
                ClassMember::Method(method) => {
                    method.is_static && plain_key(&method.key) == Some(name)
                }
                _ => false,
            })
            .count()
    };
    for member in &body.body {
        if let ClassMember::Method(method) = member {
            getter(
                method, body, plain, &class_key, exported, census, source_map, out,
            );
            continue;
        }
        let ClassMember::ClassProp(prop) = member else {
            continue;
        };
        let (true, Some(name), Some(value)) = (prop.is_static, plain_key(&prop.key), &prop.value)
        else {
            continue;
        };
        let line = source_map.lookup_char_pos(prop.key.span().lo).line as u32;
        let kept = plain
            && !prop.declare
            && prop.decorators.is_empty()
            && static_members_named(name) == 1
            && census.static_field_kept(&class_key, name, exported);
        out.insert(
            (line, name.to_string()),
            ModuleBinding {
                kind: BindingKind::StaticField,
                text: kept.then(|| text_of(value, &|lo| lo)),
                ..ModuleBinding::default()
            },
        );
    }
}

/// How many members of one side of the class (`static` or instance) have the
/// plain key `name`, of any kind.
fn same_side_members_named(class: &Class, is_static: bool, name: &str) -> usize {
    class
        .body
        .iter()
        .filter(|member| match member {
            ClassMember::ClassProp(prop) => {
                prop.is_static == is_static && plain_key(&prop.key) == Some(name)
            }
            ClassMember::Method(method) => {
                method.is_static == is_static && plain_key(&method.key) == Some(name)
            }
            _ => false,
        })
        .count()
}

/// A getter with a plain key as a [`BindingKind::Getter`] entry keyed by the
/// key's line and name (carrick#3504 S2b-7). Its text is set only where the
/// body is the one statement `return <value>`, the getter is the only member
/// of its kind with its key, and the class is kept
/// ([`WriteCensus::getter_kept`]); else the entry has no text.
#[allow(clippy::too_many_arguments)]
fn getter(
    method: &ClassMethod,
    class: &Class,
    plain: bool,
    class_key: &BindingKey,
    exported: bool,
    census: &WriteCensus,
    source_map: &Lrc<SourceMap>,
    out: &mut HashMap<(u32, String), ModuleBinding>,
) {
    let (MethodKind::Getter, Some(name)) = (method.kind, plain_key(&method.key)) else {
        return;
    };
    let line = source_map.lookup_char_pos(method.key.span().lo).line as u32;
    let returned = method
        .function
        .body
        .as_ref()
        .and_then(|body| match body.stmts.as_slice() {
            [Stmt::Return(ReturnStmt { arg: Some(arg), .. })] => Some(arg),
            _ => None,
        });
    let kept = plain
        && method.function.decorators.is_empty()
        && !method.is_override
        && same_side_members_named(class, method.is_static, name) == 1
        && census.getter_kept(class_key, name, exported);
    out.insert(
        (line, name.to_string()),
        ModuleBinding {
            kind: BindingKind::Getter,
            text: returned.filter(|_| kept).map(|arg| text_of(arg, &|lo| lo)),
            ..ModuleBinding::default()
        },
    );
}

/// Every enum a module declares, at any depth, by the line and name of its
/// id, with its members as text.
struct Enums<'m> {
    source_map: &'m Lrc<SourceMap>,
    found: Vec<((u32, String), ValueAt)>,
}

impl Visit for Enums<'_> {
    fn visit_ts_enum_decl(&mut self, decl: &TsEnumDecl) {
        let line = self.source_map.lookup_char_pos(decl.id.span.lo).line as u32;
        self.found.push((
            (line, decl.id.sym.to_string()),
            text::enum_text(decl, &|lo| lo),
        ));
        decl.visit_children_with(self);
    }
}

/// One value a callee, an argument, a parameter's default or a `return` may
/// hold, read where it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ValueAt {
    /// A parameter, `depth` functions out from the body that reads it (0: its
    /// own), at `keys` inside it: a caller decides what it holds.
    Param {
        depth: u8,
        index: usize,
        keys: Vec<String>,
    },
    /// A name or a member read here, by its span (discovery numbering): the
    /// compiler's row there says what it holds. `holds` is what the receiver
    /// walk reads a name as ([`Holds`]); every other reader ignores it.
    Read {
        lo: u32,
        hi: u32,
        member: bool,
        holds: Holds,
    },
    /// `this.<field>` (spanning `lo..hi`) in a member of the class whose
    /// span starts at `class`, a field its constructor sets from a parameter
    /// (carrick#2452): what each construction of the class passes there.
    /// Read as the member it is where the class is not read through its
    /// constructions.
    Field {
        lo: u32,
        hi: u32,
        class: u32,
        field: String,
    },
    /// What the call spanning `lo..hi` returns. A call of a member
    /// (`f.bind(x)`) carries the member read's span and what its object may
    /// hold, for a member the language's own library declares to return its
    /// object (carrick#2432 slice A2). `out`: how many functions the body
    /// that reads the value is inside the one the call is written in
    /// (carrick#3504 S0b): a parameter that body's maker call passes is
    /// that many functions further out.
    ///
    /// `made` is the instance the call builds where a maker or an own
    /// factory makes it ([`Reader::written_instance`]): the receiver walk
    /// ends there. Every other reader ignores it.
    Returned {
        lo: u32,
        hi: u32,
        out: u8,
        member: Option<Box<MemberCall>>,
        made: Option<Box<ClientRef>>,
        /// Where the functions start that a callee written as a name held in
        /// a local (`const make = (m) => …`) holds: the call row names such
        /// a function by a key no file keys (carrick#2448 T2).
        local: Vec<u32>,
    },
    /// A `new` of a maker ([`Reader::written_instance`]) spanning `lo..hi`:
    /// the instance it builds, which only the receiver walk reads. Every
    /// other reader reads it as [`Self::Unread`]; any other `new` is one.
    New {
        lo: u32,
        hi: u32,
        made: Box<ClientRef>,
    },
    /// Any other `new <name>(first, …)` spanning `lo..hi`, its callee
    /// written as a name and its first argument no spread: what the first
    /// argument may hold (carrick#3504 S7b-2). Only the guards read it, as
    /// the value the construction is read through (`new URL(req.url, base)`)
    /// where the compiler's row at `lo..hi` names the language library's
    /// declaration ([`super::guards`]); every other reader treats it as
    /// [`Self::Unread`].
    Constructed {
        lo: u32,
        hi: u32,
        name: String,
        first: Vec<ValueAt>,
    },
    /// The value at `key` of an object, read where a member `object.key` is
    /// held as a value and `object` is no parameter (carrick#2448, #3504
    /// S4b-2): what `object` may hold, each an object literal an in-repo
    /// factory returns or a module binding holds. A call's callee carries it
    /// ([`CallIr::callee_key`]), and so does an alias (`const g = d.a`).
    /// Discovery reads it where the row names no definition, and the value
    /// walk where the member's own row names none ([`Resolver::key_values`]).
    /// Not [`Self::Member`], which is the text reader's.
    KeyOf {
        lo: u32,
        hi: u32,
        object: Vec<ValueAt>,
        /// The key as the text lowering states it: a [`Self::Lit`] for
        /// `.name` and `['name']`, else what a computed key states (a
        /// `const`'s name), read by the text reader.
        key: Box<ValueAt>,
    },
    /// `import("<specifier>")` spanning `lo..hi`, its specifier a string
    /// literal: the namespace of the module it loads, which a key of it
    /// reads an export of ([`Resolver::key_values`]). Every other reader
    /// treats it as [`Self::Unread`].
    Loaded { lo: u32, hi: u32, specifier: String },
    /// A function written here, by where its node starts.
    Function(u32),
    /// An object literal: each key's values, and whether a spread or a
    /// computed key may put any other key in it. `entries` is the
    /// procedures walk's alone; every other reader reads `fields`.
    ///
    /// `spreads` holds what each spread may hold, in source order, where a
    /// spread is the only way a key `fields` lacks may enter (no computed
    /// key, method or accessor, every spread read within the cap); `None`
    /// otherwise. [`Self::at`] reads a key `fields` lacks from them (ruling
    /// R-SP, carrick#2448, #3504).
    Object {
        fields: BTreeMap<String, Vec<ValueAt>>,
        open: bool,
        entries: ObjectEntries,
        spreads: Option<Vec<Vec<ValueAt>>>,
    },
    /// Text a name states (carrick#3504 S2, [`text::text_of`]): only the
    /// text reader ([`Resolver::text_values`]) reads the variants below.
    /// Discovery's lowering never produces them, and every other reader
    /// treats them as [`Self::Unread`].
    ///
    /// A string literal's text.
    Lit(String),
    /// Parts joined: a template's quasis and expressions, or `a + b`.
    Concat(Vec<ValueAt>),
    /// A member read, `object.key`, spanning `lo..hi` (the key is a
    /// [`Self::Lit`] for `.name`, else what the computed key states).
    Member {
        lo: u32,
        hi: u32,
        object: Box<ValueAt>,
        key: Box<ValueAt>,
    },
    /// `object.method(args)` spanning `lo..hi`, for `join`, `concat`,
    /// `replace` and `replaceAll` (and `raw` for ``String.raw`…` ``, whose
    /// object is the template's raw text): the text reader applies it only
    /// where the compiler's row says it is the language library's.
    BuiltIn {
        lo: u32,
        hi: u32,
        method: String,
        object: Box<ValueAt>,
        args: Vec<ValueAt>,
    },
    /// A choice the code writes in place (`c ? a : b`, `a ?? b`, `a || b`),
    /// spanning `lo..hi` (carrick#3504 B10-2a1): every branch is a value the
    /// name may take, never collapsed. The span is where the request
    /// summaries' reading of the whole choice is kept
    /// ([`FileIr::arg_pieces`]); no reader of its value reads it.
    Alt {
        lo: u32,
        hi: u32,
        branches: Vec<ValueAt>,
        /// Written `a ?? b`: `b` is held only where `a` may be nullish, so a
        /// left the compiler types as one non-nullable text is the whole
        /// value (carrick#3835).
        nullish: bool,
    },
    /// An object literal's entries in source order; a key may be computed.
    Entries(Vec<(ValueAt, ValueAt)>),
    /// An array literal's elements, the object of a `join`.
    Elements(Vec<ValueAt>),
    /// A name a `for…of` head binds (carrick#2093): each element of `list`
    /// in turn (an array literal written in place as [`Self::Elements`], or
    /// the list's name as [`Self::Read`]; [`Self::Unread`] for a list no
    /// reader states), at the tuple position `at` or the object key `key`
    /// the pattern reads. `loop_at` is where the loop statement starts: two
    /// names read through one loop take one element together.
    Each {
        list: Box<ValueAt>,
        at: Option<usize>,
        key: Option<String>,
        loop_at: u32,
    },
    /// An expression the names lowering does not read (a call of no
    /// built-in, a tag other than `String.raw`, any other form), spanning
    /// `lo..hi` (carrick#3504 B10-2a1): what the request summaries read
    /// there is kept by that span ([`FileIr::arg_pieces`]). Every reader
    /// reads it as [`Self::Unread`].
    Unstated { lo: u32, hi: u32 },
    /// Anything else.
    Unread,
}

/// How many object literals deep the procedures walk reads a router's keys
/// (carrick#3538 M3): its walk's own cap, past [`MAX_VALUE_DEPTH`].
pub(super) const MAX_PROCEDURE_DEPTH: usize = 32;

/// An object literal's properties in source order, as the procedures walk
/// reads a router's keys (carrick#3538): each key or spread with the line
/// its property starts on, whether a later property may set it again, and
/// its values where [`ValueAt::Object`]'s `fields` does not hold them.
///
/// It is the procedures walk's alone, so it never tells two values apart:
/// two objects with the same fields are one value to every other reader,
/// as they were before it existed.
#[derive(Debug, Clone, Default)]
pub(super) struct ObjectEntries {
    /// The literal's span (discovery numbering).
    pub(super) lo: u32,
    pub(super) hi: u32,
    /// The key-value, shorthand and spread properties; a method or an
    /// accessor is none, though it may set a key again.
    pub(super) props: Vec<ObjectEntry>,
}

impl PartialEq for ObjectEntries {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for ObjectEntries {}

impl ObjectEntries {
    /// The same entries with `f` applied to each value they hold.
    fn map(&self, f: impl Fn(&ValueAt) -> ValueAt) -> Self {
        Self {
            props: self
                .props
                .iter()
                .map(|entry| ObjectEntry {
                    values: entry
                        .values
                        .as_ref()
                        .map(|values| values.iter().map(&f).collect()),
                    ..entry.clone()
                })
                .collect(),
            ..self.clone()
        }
    }
}

/// One property of an [`ObjectEntries`].
#[derive(Debug, Clone)]
pub(super) struct ObjectEntry {
    /// The key as written; `None` for a spread or a computed key.
    pub(super) key: Option<String>,
    /// The 1-based line the property starts on.
    pub(super) line: u32,
    /// A later spread, computed key, method or accessor may set the key
    /// again.
    pub(super) widened: bool,
    /// The values, where `fields` does not hold them: a spread, a computed
    /// key, a key set again later, or one past [`MAX_VALUE_DEPTH`]. `None`:
    /// `fields` under the key holds them.
    pub(super) values: Option<Vec<ValueAt>>,
}

impl ObjectEntry {
    /// What the property may hold, read from `fields` where it holds them.
    pub(super) fn values<'v>(
        &'v self,
        fields: &'v BTreeMap<String, Vec<ValueAt>>,
    ) -> &'v [ValueAt] {
        match (&self.values, &self.key) {
            (Some(values), _) => values,
            (None, Some(key)) => fields.get(key).map_or(&[], Vec::as_slice),
            (None, None) => &[],
        }
    }
}

/// Whether `prop` may set a key the object writes before it: a spread, a
/// computed key, or an accessor or method.
fn widens(prop: &PropOrSpread) -> bool {
    match prop {
        PropOrSpread::Spread(_) => true,
        PropOrSpread::Prop(prop) => match &**prop {
            Prop::KeyValue(entry) => prop_name(&entry.key).is_none(),
            Prop::Shorthand(_) => false,
            _ => true,
        },
    }
}

/// The key `prop` puts in [`ValueAt::Object`]'s `fields`, if any.
fn sets_key(prop: &PropOrSpread) -> Option<String> {
    let PropOrSpread::Prop(prop) = prop else {
        return None;
    };
    match &**prop {
        Prop::KeyValue(entry) => prop_name(&entry.key),
        Prop::Shorthand(ident) => Some(ident.sym.to_string()),
        Prop::Method(method) => prop_name(&method.key),
        _ => None,
    }
}

/// What the receiver walk reads a name as, decided where the name is read
/// (carrick#3504 S3a). Only the walk reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Holds {
    /// A member read, a parameter, a name a function declares, or a name no
    /// declaration the module states binds: no instance the walk names.
    #[default]
    Nothing,
    /// An import, or a binding the module declares (a `const`, a `let` other
    /// than a lazy client a getter builds, a destructured key, a module
    /// instance a scope below declares again): the declaration the
    /// compiler's row names is read for the instance it holds.
    Declared,
    /// The library instance the scope holds in the name ([`Scope::receiver`]):
    /// a maker's or an own factory's.
    Made(Box<ClientRef>),
}

/// A call of a member, `object.method(…)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MemberCall {
    /// The member read `object.method`, by its span (discovery numbering).
    pub(super) lo: u32,
    pub(super) hi: u32,
    /// How many arguments the call passes.
    pub(super) args: usize,
    /// What the object may hold.
    pub(super) object: Vec<ValueAt>,
}

impl ValueAt {
    /// The same value, as a function written inside the one that reads it
    /// reads it: each parameter is one function further out.
    pub(super) fn enclosed(&self) -> Self {
        match self {
            Self::Param { depth, index, keys } => Self::Param {
                depth: depth.saturating_add(1),
                index: *index,
                keys: keys.clone(),
            },
            Self::Object {
                fields,
                open,
                entries,
                spreads,
            } => Self::Object {
                fields: fields
                    .iter()
                    .map(|(key, values)| (key.clone(), values.iter().map(Self::enclosed).collect()))
                    .collect(),
                open: *open,
                entries: entries.map(Self::enclosed),
                spreads: spreads.as_ref().map(|spreads| {
                    spreads
                        .iter()
                        .map(|values| values.iter().map(Self::enclosed).collect())
                        .collect()
                }),
            },
            Self::Returned {
                lo,
                hi,
                out,
                member,
                made,
                local,
            } => Self::Returned {
                lo: *lo,
                hi: *hi,
                out: out.saturating_add(1),
                member: member.as_ref().map(|call| {
                    Box::new(MemberCall {
                        object: call.object.iter().map(Self::enclosed).collect(),
                        ..(**call).clone()
                    })
                }),
                made: made.clone(),
                local: local.clone(),
            },
            Self::Constructed {
                lo,
                hi,
                name,
                first,
            } => Self::Constructed {
                lo: *lo,
                hi: *hi,
                name: name.clone(),
                first: first.iter().map(Self::enclosed).collect(),
            },
            other => other.clone(),
        }
    }

    /// The same value with every parameter unread: a parameter of a member
    /// other than the constructor is filled by that member's callers, which
    /// a field's reader does not follow.
    pub(super) fn unparameterised(&self) -> Self {
        match self {
            Self::Param { .. } => Self::Unread,
            Self::Object {
                fields,
                open,
                entries,
                spreads,
            } => Self::Object {
                fields: fields
                    .iter()
                    .map(|(key, values)| {
                        (
                            key.clone(),
                            values.iter().map(Self::unparameterised).collect(),
                        )
                    })
                    .collect(),
                open: *open,
                entries: entries.map(Self::unparameterised),
                spreads: spreads.as_ref().map(|spreads| {
                    spreads
                        .iter()
                        .map(|values| values.iter().map(Self::unparameterised).collect())
                        .collect()
                }),
            },
            Self::Returned {
                lo,
                hi,
                out,
                member,
                made,
                local,
            } => Self::Returned {
                lo: *lo,
                hi: *hi,
                out: *out,
                member: member.as_ref().map(|call| {
                    Box::new(MemberCall {
                        object: call.object.iter().map(Self::unparameterised).collect(),
                        ..(**call).clone()
                    })
                }),
                made: made.clone(),
                local: local.clone(),
            },
            other => other.clone(),
        }
    }

    /// The values at `keys` inside this one, read where it is written. `None`
    /// when a closed object literal holds nothing under a key, or when every
    /// spread of one that only spreads open it writes nothing there: the
    /// caller wrote nothing there.
    pub(super) fn at(&self, path: &[String]) -> Option<Vec<ValueAt>> {
        let Some((key, rest)) = path.split_first() else {
            return Some(vec![self.clone()]);
        };
        match self {
            Self::Param { depth, index, keys } => Some(vec![Self::Param {
                depth: *depth,
                index: *index,
                keys: keys.iter().chain(path).cloned().collect(),
            }]),
            Self::Object {
                fields,
                open,
                spreads,
                ..
            } => match fields.get(key) {
                Some(values) => {
                    let mut out = Vec::new();
                    for value in values {
                        out.extend(value.at(rest).unwrap_or_else(|| vec![Self::Unread]));
                    }
                    Some(out)
                }
                // A key only a spread may write (ruling R-SP): what each
                // spread's source holds there, each read as a key of that
                // source is (a parameter's at its callers, a name's at the
                // objects it holds). Absent only where no source writes it;
                // a source read as nothing keeps it unread.
                None if *open => match spreads {
                    Some(spreads) => {
                        let mut out = Vec::new();
                        for values in spreads {
                            if values.is_empty() {
                                out.push(Self::Unread);
                            }
                            for value in values {
                                out.extend(value.at(path).unwrap_or_default());
                            }
                        }
                        (!out.is_empty()).then_some(out)
                    }
                    None => Some(vec![Self::Unread]),
                },
                None => None,
            },
            // A key of a factory call or of a name (`runWith(make())`,
            // `deps = make()`): the key of each object the call returns or
            // the binding holds, read as a callee's key is
            // ([`Resolver::key_values`], carrick#3670). The term carries the
            // value's own span, where no member row is, so its reader goes
            // straight to the objects.
            Self::Returned { lo, hi, .. }
            | Self::Read {
                lo,
                hi,
                member: false,
                ..
            } if rest.is_empty() => Some(vec![Self::KeyOf {
                lo: *lo,
                hi: *hi,
                object: vec![self.clone()],
                key: Box::new(Self::Lit(key.clone())),
            }]),
            // A deeper key, or a key of a value read elsewhere: no span of
            // its own to read a row at.
            _ => Some(vec![Self::Unread]),
        }
    }

    /// Whether [`Self::at`] reads `path` through a spread and lands on a
    /// parameter (ruling R-SP): the spread source is the parameter itself
    /// (`{ ...args }`) or an object that writes the key from one
    /// (`{ ...base }`, `base = { log }`, `log` a parameter). The key's value
    /// is then left to the parameter's callers, where before the rule it
    /// read as unread ([`unread_where_spread_unfilled`]).
    pub(super) fn spread_param_at(&self, path: &[String]) -> bool {
        self.param_through_spread(path, false)
    }

    /// [`Self::spread_param_at`], `through` set once the read has passed a
    /// spread.
    fn param_through_spread(&self, path: &[String], through: bool) -> bool {
        if matches!(self, Self::Param { .. }) {
            return through;
        }
        let Some((key, rest)) = path.split_first() else {
            return false;
        };
        let Self::Object {
            fields,
            open,
            spreads,
            ..
        } = self
        else {
            return false;
        };
        match fields.get(key) {
            Some(values) => values
                .iter()
                .any(|value| value.param_through_spread(rest, through)),
            None if *open => spreads
                .iter()
                .flatten()
                .flatten()
                .any(|value| value.param_through_spread(path, true)),
            None => false,
        }
    }
}

/// What the receiver walk reads the name `ident` as, where the scope holds
/// no value for it ([`Holds`]): the instance the scope holds in it, else a
/// binding the module declares or imports, else nothing (a parameter, or a
/// name a function declares).
fn name_holds(ident: &Ident, scope: &Scope<'_>) -> Holds {
    if scope.param_index(ident).is_some() {
        return Holds::Nothing;
    }
    if let Some(client) = scope.receiver(ident)
        && client.instance.is_some()
    {
        return Holds::Made(Box::new(client.clone()));
    }
    let key = ident_key(ident);
    let name = ident.sym.as_ref();
    if scope.locals.contains_key(&key) || scope.local_receivers.contains_key(&key) {
        return Holds::Nothing;
    }
    let module = &scope.module;
    let declared = module.imports.contains(name)
        // A dropped `const` reads as declared by name, as before; a dropped
        // import only at a use that names no declaration below (carrick#3559).
        || module
            .dropped
            .get(name)
            .is_some_and(|dropped| !dropped.import || module.declared_below.binding_count(&key) == 0)
        || module.destructured.contains(name)
        || module.consts.contains_key(&key)
        // A module `let` (carrick#3489 W5) other than a lazy client a getter
        // builds (carrick#1790): no call is read through that one.
        || (module.lets.contains(&key) && !module.lazy_clients.contains_key(&key));
    if declared {
        Holds::Declared
    } else {
        Holds::Nothing
    }
}

/// One name a function's parameter binds, with where it is declared
/// (carrick#3504 B10-1a): [`param_bindings`] keys the parameter table by it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParamName {
    pub(super) key: BindingKey,
    /// The 1-based line the name is declared on, as a compiler row names a
    /// declaration.
    pub(super) line: u32,
    /// The parameter's position.
    pub(super) index: usize,
    /// The keys down a destructured parameter to the name; empty for a whole
    /// parameter.
    pub(super) keys: Vec<String>,
}

/// What a parameter table entry says about a declaration (carrick#3504
/// B10-1a): the parameter a compiler row's declaration names, by line and
/// name. Kept beside the binding table and never in it, so no value reader
/// sees a parameter as a binding. The text reader reads a parameter through
/// its callers from it ([`Resolver::texts_through_callers`], B10-1b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParamAt {
    /// The definition the parameter belongs to, by its key in
    /// [`FileIr::functions`], or the definition a detached module-level
    /// function is keyed as ([`Self::owner_start`]), or the [`written_key`]
    /// of a function written as an argument of a call in a body the caller
    /// index walks first (carrick#3814 slice 1); `None` for any other
    /// function written inside a body (a callback deeper in, or a lambda held
    /// in a local), which no caller index keys.
    pub(super) function: Option<String>,
    pub(super) index: usize,
    pub(super) keys: Vec<String>,
    /// The module writes the name again, in a form no reader places, or may
    /// (`with`, a direct `eval`): it holds nothing it was handed.
    pub(super) written: bool,
    /// Another parameter, or a binding the table holds for another name
    /// declaration, shares its line and name: no row says which one a use
    /// means.
    pub(super) collides: bool,
    /// Where a function the module-level code writes outside any call
    /// starts (`site.lo`, discovery numbering), for a parameter of one
    /// (carrick#3504 B10-2a1): a member of an exported object the module
    /// writes through (`itemsApi.replace`, carrick#2793). The table is built
    /// before the file knows its definitions; [`FileIr::place_definitions`]
    /// then keys such a parameter by the definition starting there, as the
    /// caller index keys the function.
    pub(super) owner_start: Option<u32>,
}

/// Each key of a destructured parameter, with the parameter's position and
/// the key (`{ send = fetch }`, `{ fetch: fetchImpl }`), and each default a
/// parameter or one of its keys is given, read in the function's own scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ParamValues {
    pub(super) held: HashMap<BindingKey, Vec<ValueAt>>,
    /// `(position, keys, the default's values)`.
    pub(super) defaults: Vec<(usize, Vec<String>, Vec<ValueAt>)>,
    /// `(position, keys, the default's text)` of each parameter, or key of a
    /// destructured one, with a default: what a call that omits the position
    /// states ([`text_of`], carrick#3504 S2b-2). Empty `keys` is the whole
    /// parameter's.
    pub(super) default_texts: Vec<(usize, Vec<String>, ValueAt)>,
    /// Every plain name the parameters bind, whether whole, defaulted, a
    /// destructured plain key or a defaulted key (carrick#3504 B10-1a). A
    /// rest, a nested pattern and a computed key bind none a reader names.
    pub(super) names: Vec<ParamName>,
    /// Each name a parameter binds with a default (`at = "/x"`, `{ at =
    /// "/x" }`) that the body never writes, for the text reader
    /// (carrick#3191): a choice of what a caller hands in, which the reader
    /// does not state, and the default.
    pub(super) defaulted_names: Vec<LocalBinding>,
}

/// The key a member read states: `.name` or `['name']`.
pub(super) fn static_key(member: &MemberExpr) -> Option<String> {
    match &member.prop {
        MemberProp::Ident(prop) => Some(prop.sym.to_string()),
        MemberProp::Computed(computed) => match &*computed.expr {
            Expr::Lit(Lit::Str(text)) => Some(text.value.to_string_lossy().into_owned()),
            _ => None,
        },
        MemberProp::PrivateName(_) => None,
    }
}

/// The value at the key a member read states, `object.key`, over what
/// `object` may hold (carrick#2448, #3504 S4b-2): the one lowering a call's
/// callee ([`Resolver::callee_key`]) and a member held as a value share.
/// `None` when `object` is empty or holds parameters alone (their callers
/// decide), or the key is not written; the caller reads the member as
/// itself. The caller has ruled out `this.<field>`.
fn key_over(member: &MemberExpr, object: Vec<ValueAt>) -> Option<ValueAt> {
    let key = match (&member.prop, static_key(member)) {
        (_, Some(name)) => ValueAt::Lit(name),
        (MemberProp::Computed(computed), None) => text::text_of(&computed.expr, &|lo| lo),
        _ => return None,
    };
    if object.is_empty()
        || object
            .iter()
            .all(|value| matches!(value, ValueAt::Param { .. }))
    {
        return None;
    }
    Some(ValueAt::KeyOf {
        lo: member.span.lo.0,
        hi: member.span.hi.0,
        object,
        key: Box::new(key),
    })
}

impl Reader<'_> {
    /// What `expr` may hold, each side of a fallback (`a ?? b`, `a || b`)
    /// one value.
    pub(super) fn value_of(
        &self,
        expr: &Expr,
        scope: &Scope<'_>,
        bound: &guards::Bound,
    ) -> Vec<ValueAt> {
        self.values_in(expr, scope, bound, 0, MAX_VALUE_DEPTH)
    }

    /// What `expr` may hold, read at most `cap` levels deep. Every reader
    /// reads [`MAX_VALUE_DEPTH`]; only an object literal's entries past it
    /// read on to [`MAX_PROCEDURE_DEPTH`], for the procedures walk alone
    /// ([`ObjectEntries`], carrick#3538 M3).
    fn values_in(
        &self,
        expr: &Expr,
        scope: &Scope<'_>,
        bound: &guards::Bound,
        depth: usize,
        cap: usize,
    ) -> Vec<ValueAt> {
        if depth > cap {
            return vec![ValueAt::Unread];
        }
        let expr = crate::graphql_document_sites::unwrap_expression(expr);
        match expr {
            Expr::Ident(ident) => {
                if let Some(held) = scope.held.get(&ident_key(ident)) {
                    return held.clone();
                }
                match self.subject(expr, scope, bound).parameter() {
                    Some((depth, index, keys)) => vec![ValueAt::Param { depth, index, keys }],
                    None => vec![ValueAt::Read {
                        lo: ident.span.lo.0,
                        hi: ident.span.hi.0,
                        member: false,
                        holds: name_holds(ident, scope),
                    }],
                }
            }
            // `await createApp()`: what the awaited expression holds.
            Expr::Await(awaited) => self.values_in(&awaited.arg, scope, bound, depth + 1, cap),
            // `new Queue(…)`: the instance a maker builds. Any other `new`
            // of a name is what its first argument holds, which only the
            // guards read (carrick#3504 S7b-2).
            Expr::New(new) => match self.written_instance(expr, scope) {
                Some(made) => vec![ValueAt::New {
                    lo: new.span.lo.0,
                    hi: new.span.hi.0,
                    made: Box::new(made),
                }],
                None => match (&*new.callee, new.args.as_deref().and_then(<[_]>::first)) {
                    (Expr::Ident(callee), Some(first)) if first.spread.is_none() => {
                        vec![ValueAt::Constructed {
                            lo: new.span.lo.0,
                            hi: new.span.hi.0,
                            name: callee.sym.to_string(),
                            first: self.values_in(&first.expr, scope, bound, depth + 1, cap),
                        }]
                    }
                    _ => vec![ValueAt::Unread],
                },
            },
            Expr::Member(member) => {
                // A field of the class the member is written in. One its
                // constructor sets from a parameter is what each
                // construction passes there; any other is read as the member
                // it is ([`Resolver::field_values`] answers `None`), and the
                // receiver walk reads what the class writes to it.
                if matches!(
                    crate::graphql_document_sites::unwrap_expression(&member.obj),
                    Expr::This(_)
                ) && let Some(fields) = scope.fields
                    && let Some(field) = this_field(member)
                {
                    return vec![ValueAt::Field {
                        lo: member.span.lo.0,
                        hi: member.span.hi.0,
                        class: fields.class,
                        field,
                    }];
                }
                if !matches!(
                    crate::graphql_document_sites::unwrap_expression(&member.obj),
                    Expr::This(_)
                ) {
                    let base = self.values_in(&member.obj, scope, bound, depth + 1, cap);
                    if let Some(key) = static_key(member)
                        && !base.is_empty()
                        && base
                            .iter()
                            .all(|value| matches!(value, ValueAt::Param { .. }))
                    {
                        return base
                            .iter()
                            .filter_map(|value| value.at(std::slice::from_ref(&key)))
                            .flatten()
                            .collect();
                    }
                    // The value at a key of an object (carrick#3504 S4b-2).
                    if let Some(read) = key_over(member, base) {
                        return vec![read];
                    }
                }
                vec![ValueAt::Read {
                    lo: member.span.lo.0,
                    hi: member.span.hi.0,
                    member: true,
                    holds: Holds::Nothing,
                }]
            }
            Expr::Bin(bin)
                if matches!(bin.op, BinaryOp::NullishCoalescing | BinaryOp::LogicalOr) =>
            {
                let mut out = self.values_in(&bin.left, scope, bound, depth + 1, cap);
                out.extend(self.values_in(&bin.right, scope, bound, depth + 1, cap));
                out
            }
            // `a && b` is `b` or a falsy `a`, and no reader acts on a falsy
            // value (never a document, a client or a URL): only `b` is read.
            Expr::Bin(bin) if bin.op == BinaryOp::LogicalAnd => {
                self.values_in(&bin.right, scope, bound, depth + 1, cap)
            }
            // `options?.client`: the member read, as `options.client` is
            // (carrick#2448).
            Expr::OptChain(chain) => match &*chain.base {
                OptChainBase::Member(member) => {
                    self.values_in(&Expr::Member(member.clone()), scope, bound, depth + 1, cap)
                }
                OptChainBase::Call(_) => vec![ValueAt::Unread],
            },
            Expr::Arrow(arrow) => vec![ValueAt::Function(arrow.span.lo.0)],
            Expr::Fn(function) => vec![ValueAt::Function(function.function.span.lo.0)],
            // `import("./m")`: the module's namespace.
            Expr::Call(call) if matches!(call.callee, Callee::Import(_)) => {
                match call
                    .args
                    .first()
                    .filter(|arg| arg.spread.is_none())
                    .and_then(|arg| match &*arg.expr {
                        Expr::Lit(Lit::Str(text)) => {
                            Some(text.value.to_string_lossy().into_owned())
                        }
                        _ => None,
                    }) {
                    Some(specifier) => vec![ValueAt::Loaded {
                        lo: call.span.lo.0,
                        hi: call.span.hi.0,
                        specifier,
                    }],
                    None => vec![ValueAt::Unread],
                }
            }
            Expr::Call(call) if matches!(call.callee, Callee::Expr(_)) => {
                let member = match &call.callee {
                    Callee::Expr(callee) => {
                        match crate::graphql_document_sites::unwrap_expression(callee) {
                            Expr::Member(member) if matches!(member.prop, MemberProp::Ident(_)) => {
                                Some(Box::new(MemberCall {
                                    lo: member.span.lo.0,
                                    hi: member.span.hi.0,
                                    args: call.args.len(),
                                    object: self.values_in(
                                        &member.obj,
                                        scope,
                                        bound,
                                        depth + 1,
                                        cap,
                                    ),
                                }))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let local = match &call.callee {
                    Callee::Expr(callee) => {
                        match crate::graphql_document_sites::unwrap_expression(callee) {
                            Expr::Ident(name) => scope
                                .held
                                .get(&ident_key(name))
                                .into_iter()
                                .flatten()
                                .filter_map(|value| match value {
                                    ValueAt::Function(start) => Some(*start),
                                    _ => None,
                                })
                                .collect(),
                            _ => Vec::new(),
                        }
                    }
                    _ => Vec::new(),
                };
                vec![ValueAt::Returned {
                    lo: call.span.lo.0,
                    hi: call.span.hi.0,
                    out: 0,
                    member,
                    made: self.written_instance(expr, scope).map(Box::new),
                    local,
                }]
            }
            Expr::Object(object) => {
                let mut fields: BTreeMap<String, Vec<ValueAt>> = BTreeMap::new();
                let mut open = false;
                // The props in source order, for the procedures walk
                // (carrick#3538): a value `fields` holds is read there, and
                // only what it does not hold is lowered again here.
                let mut entries = ObjectEntries {
                    lo: object.span.lo.0,
                    hi: object.span.hi.0,
                    props: Vec::new(),
                };
                let mut widened = vec![false; object.props.len()];
                let mut wide = false;
                for (index, prop) in object.props.iter().enumerate().rev() {
                    widened[index] = wide;
                    wide |= widens(prop);
                }
                // The last property that sets each key: the one `fields`
                // holds.
                let mut last: HashMap<String, usize> = HashMap::new();
                for (index, prop) in object.props.iter().enumerate() {
                    if let Some(key) = sets_key(prop) {
                        last.insert(key, index);
                    }
                }
                // A value past the cap is unread for every reader but the
                // procedures walk, which reads on to its own cap (M3).
                let deep = |value: &Expr| {
                    if cap < MAX_PROCEDURE_DEPTH {
                        self.values_in(value, scope, bound, depth + 1, MAX_PROCEDURE_DEPTH)
                    } else {
                        vec![ValueAt::Unread]
                    }
                };
                let over = depth + 1 > cap;
                // What each spread holds, while spreads alone open the
                // object and each is read within the cap (ruling R-SP).
                let mut spreads: Option<Vec<Vec<ValueAt>>> = (!over).then(Vec::new);
                for (index, prop) in object.props.iter().enumerate() {
                    let line = self.source_map.lookup_char_pos(prop.span().lo).line as u32;
                    let entry = |key: Option<String>, values: Option<Vec<ValueAt>>| ObjectEntry {
                        key,
                        line,
                        widened: widened[index],
                        values,
                    };
                    let PropOrSpread::Prop(prop) = prop else {
                        open = true;
                        if let PropOrSpread::Spread(spread) = prop {
                            let values = if over {
                                deep(spread.expr.as_ref())
                            } else {
                                self.values_in(&spread.expr, scope, bound, depth + 1, cap)
                            };
                            if let Some(spreads) = spreads.as_mut() {
                                spreads.push(values.clone());
                            }
                            entries.props.push(entry(None, Some(values)));
                        }
                        continue;
                    };
                    let (key, value): (Option<String>, std::borrow::Cow<'_, Expr>) = match &**prop {
                        Prop::KeyValue(kv) => {
                            (prop_name(&kv.key), std::borrow::Cow::Borrowed(&*kv.value))
                        }
                        Prop::Shorthand(ident) => (
                            Some(ident.sym.to_string()),
                            std::borrow::Cow::Owned(Expr::Ident(ident.clone())),
                        ),
                        Prop::Method(method) => {
                            match prop_name(&method.key) {
                                Some(key) => {
                                    fields.insert(
                                        key,
                                        vec![ValueAt::Function(method.function.span.lo.0)],
                                    );
                                }
                                None => {
                                    open = true;
                                    spreads = None;
                                }
                            }
                            continue;
                        }
                        _ => {
                            open = true;
                            spreads = None;
                            continue;
                        }
                    };
                    let held = key
                        .as_ref()
                        .is_some_and(|key| last.get(key) == Some(&index));
                    let values = if over {
                        vec![ValueAt::Unread]
                    } else {
                        self.values_in(value.as_ref(), scope, bound, depth + 1, cap)
                    };
                    match (&key, held) {
                        // `fields` holds it: read there, unless the cap cut
                        // it short.
                        (Some(key), true) => {
                            fields.insert(key.clone(), values);
                            let values = over.then(|| deep(value.as_ref()));
                            entries.props.push(entry(Some(key.clone()), values));
                        }
                        // A key set again later.
                        (Some(key), false) => {
                            let values = if over { deep(value.as_ref()) } else { values };
                            entries.props.push(entry(Some(key.clone()), Some(values)));
                        }
                        // A computed key.
                        (None, _) => {
                            open = true;
                            spreads = None;
                            let values = if over { deep(value.as_ref()) } else { values };
                            entries.props.push(entry(None, Some(values)));
                        }
                    }
                }
                vec![ValueAt::Object {
                    fields,
                    open,
                    entries,
                    spreads: spreads.filter(|_| open),
                }]
            }
            _ => vec![ValueAt::Unread],
        }
    }

    /// What each argument may hold, by position. A spread is an empty entry
    /// and ends the list: it moves every position from it on.
    pub(super) fn arg_values(
        &self,
        args: &[ExprOrSpread],
        scope: &Scope<'_>,
        bound: &guards::Bound,
    ) -> Vec<Vec<ValueAt>> {
        let mut out = Vec::new();
        for arg in args {
            if arg.spread.is_some() {
                out.push(Vec::new());
                break;
            }
            out.push(self.value_of(&arg.expr, scope, bound));
        }
        out
    }

    /// What each argument after the first spread may hold, which
    /// [`Self::arg_values`] ends before: a spread is an empty entry. Empty
    /// for a call with no spread.
    pub(super) fn rest_values(
        &self,
        args: &[ExprOrSpread],
        scope: &Scope<'_>,
        bound: &guards::Bound,
    ) -> Vec<Vec<ValueAt>> {
        let Some(first) = args.iter().position(|arg| arg.spread.is_some()) else {
            return Vec::new();
        };
        args.iter()
            .skip(first + 1)
            .map(|arg| match arg.spread {
                Some(_) => Vec::new(),
                None => self.value_of(&arg.expr, scope, bound),
            })
            .collect()
    }

    /// What a call's callee may hold, when it is a value: a parameter, a key
    /// of one, a local holding another value, or each side of a fallback.
    /// Empty for a callee read as itself (a function's name, a member of an
    /// object the module declares, `this.<member>`): the rows' call target
    /// says what that reaches.
    pub(super) fn callee_values(
        &self,
        callee: &Expr,
        scope: &Scope<'_>,
        bound: &guards::Bound,
    ) -> Vec<ValueAt> {
        let span = crate::graphql_document_sites::unwrap_expression(callee).span();
        let values = self.value_of(callee, scope, bound);
        let itself = |value: &ValueAt| matches!(value, ValueAt::Read { lo, hi, .. } | ValueAt::KeyOf { lo, hi, .. } if *lo == span.lo.0 && *hi == span.hi.0);
        if values.iter().all(itself) {
            return Vec::new();
        }
        values
    }

    /// A call written as `f.call(…)` or `f.apply(…)`: what `f` may hold and,
    /// for `apply`, the elements of the array it hands on (carrick#3504
    /// S4d). Undecided: only the compiler's row says the member is the
    /// language's ([`super::RequestSummaryInputs::read_language_calls`]).
    pub(super) fn language_call(
        &self,
        callee: &Expr,
        args: &[ExprOrSpread],
        scope: &Scope<'_>,
        bound: &guards::Bound,
    ) -> Option<Box<super::LanguageCall>> {
        let Expr::Member(member) = crate::graphql_document_sites::unwrap_expression(callee) else {
            return None;
        };
        let MemberProp::Ident(prop) = &member.prop else {
            return None;
        };
        let applied = match prop.sym.as_ref() {
            "call" => None,
            "apply" => Some(self.applied(args.get(1), scope, bound)),
            _ => return None,
        };
        Some(Box::new(super::LanguageCall {
            callee: self.value_of(&member.obj, scope, bound),
            applied,
            decided: false,
        }))
    }

    /// What `apply`'s second argument hands on by position: each element of
    /// an array literal written there, unread from a spread or a hole on.
    fn applied(
        &self,
        arg: Option<&ExprOrSpread>,
        scope: &Scope<'_>,
        bound: &guards::Bound,
    ) -> super::Applied {
        let elements = match arg {
            Some(ExprOrSpread { spread: None, expr }) => {
                match crate::graphql_document_sites::unwrap_expression(expr) {
                    Expr::Array(array) => Some(&array.elems),
                    _ => None,
                }
            }
            _ => None,
        };
        // No argument at all hands nothing: every position is unwritten.
        if arg.is_none() {
            return super::Applied::default();
        }
        let Some(elements) = elements else {
            return super::Applied {
                args: Vec::new(),
                open_from: Some(0),
                arg_values: vec![Vec::new()],
                arg_texts: vec![None],
            };
        };
        let mut out = super::Applied::default();
        for element in elements {
            let Some(ExprOrSpread { spread: None, expr }) = element else {
                out.open_from = Some(out.args.len());
                out.arg_values.push(Vec::new());
                out.arg_texts.push(None);
                break;
            };
            out.args.push(
                match crate::graphql_document_sites::unwrap_expression(expr) {
                    // A function written in place is no text.
                    Expr::Arrow(_) | Expr::Fn(_) => Value::Str(vec![Piece::Unknown]),
                    expr => self.recording(|| self.eval(expr, scope)),
                },
            );
            out.arg_values.push(self.value_of(expr, scope, bound));
            out.arg_texts.push(Some(text_of(expr, &|lo| lo)));
        }
        out
    }

    /// The member a call's callee reads, `object.key`, when `object` holds
    /// no parameter alone and the key is written: the key of whatever the
    /// object may hold (carrick#2448). Read by discovery where the compiler's
    /// row for the call names no definition.
    pub(super) fn callee_key(
        &self,
        callee: &Expr,
        scope: &Scope<'_>,
        bound: &guards::Bound,
    ) -> Option<ValueAt> {
        let member = match crate::graphql_document_sites::unwrap_expression(callee) {
            Expr::Member(member) => member,
            _ => return None,
        };
        if matches!(
            crate::graphql_document_sites::unwrap_expression(&member.obj),
            Expr::This(_)
        ) {
            return None;
        }
        key_over(
            member,
            self.values_in(&member.obj, scope, bound, 1, MAX_VALUE_DEPTH),
        )
    }

    /// The functions written as a parameter's default (`doFetch = (url, init)
    /// => fetch(url, init)`), positional or at a destructured key, read the
    /// way [`Self::param_values`] records them as [`ValueAt::Function`]. No
    /// body states them (carrick#2813), so the value walk finds them here.
    pub(super) fn param_functions<'p>(
        &self,
        params: impl IntoIterator<Item = &'p Pat>,
        fields: Option<&ClassFields>,
        module: &ModuleScope,
        captured: &Captured,
    ) -> Vec<FnIr> {
        let mut out = Vec::new();
        let mut read = |expr: &Expr| match expr {
            Expr::Arrow(arrow) => out.push(self.arrow(arrow, fields, module, captured)),
            Expr::Fn(function) => {
                out.push(self.function(&function.function, fields, module, captured));
            }
            _ => {}
        };
        for pat in params {
            let pattern = match pat {
                Pat::Assign(assign) => {
                    if matches!(&*assign.left, Pat::Ident(_)) {
                        read(&assign.right);
                    }
                    &*assign.left
                }
                other => other,
            };
            let Pat::Object(object) = pattern else {
                continue;
            };
            for prop in &object.props {
                match prop {
                    ObjectPatProp::Assign(assign) => {
                        if let Some(default) = assign.value.as_deref() {
                            read(default);
                        }
                    }
                    ObjectPatProp::KeyValue(kv) => {
                        if let Pat::Assign(assign) = &*kv.value
                            && matches!(&*assign.left, Pat::Ident(_))
                            && prop_name(&kv.key).is_some()
                        {
                            read(&assign.right);
                        }
                    }
                    ObjectPatProp::Rest(_) => {}
                }
            }
        }
        out
    }

    /// The keys each destructured parameter holds and the defaults the
    /// parameters are given, read in `scope` (the function's own, its
    /// parameters read). A binding the body assigns again holds nothing it
    /// was handed.
    pub(super) fn param_values<'p>(
        &self,
        params: impl IntoIterator<Item = &'p Pat>,
        scope: &Scope<'_>,
    ) -> ParamValues {
        let mut out = ParamValues::default();
        let bound = guards::Bound::default();
        let identity = |lo: u32| lo;
        let defaulted = |binding: &Ident, default: &Expr| {
            (!scope.reassigned.contains(binding.sym.as_ref())).then(|| LocalBinding {
                key: ident_key(binding),
                line: self.source_map.lookup_char_pos(binding.span.lo).line as u32,
                init: Vec::new(),
                kind: BindingKind::Const,
                // The choice spans the parameter and its default as written
                // (`name = "/x"`).
                text: Some(ValueAt::Alt {
                    lo: binding.span.lo.0,
                    hi: default.span().hi.0,
                    branches: vec![ValueAt::Unread, text_of(default, &identity)],
                    nullish: false,
                }),
                reassigned: false,
                plain: false,
                block: false,
                defaulted: true,
                flow: None,
                elements: None,
                list_frozen: false,
                element_tests: BTreeMap::new(),
            })
        };
        let named = |binding: &Ident, index: usize, keys: Vec<String>| ParamName {
            key: ident_key(binding),
            line: self.source_map.lookup_char_pos(binding.span.lo).line as u32,
            index,
            keys,
        };
        for (index, pat) in params.into_iter().enumerate() {
            let pattern = match pat {
                Pat::Assign(assign) => {
                    if let Pat::Ident(binding) = &*assign.left {
                        out.defaults.push((
                            index,
                            Vec::new(),
                            self.value_of(&assign.right, scope, &bound),
                        ));
                        out.default_texts.push((
                            index,
                            Vec::new(),
                            text_of(&assign.right, &identity),
                        ));
                        out.defaulted_names
                            .extend(defaulted(&binding.id, &assign.right));
                        out.names.push(named(&binding.id, index, Vec::new()));
                    }
                    &*assign.left
                }
                other => {
                    if let Pat::Ident(binding) = other {
                        out.names.push(named(&binding.id, index, Vec::new()));
                    }
                    other
                }
            };
            let Pat::Object(object) = pattern else {
                continue;
            };
            for prop in &object.props {
                let (binding, key, default) = match prop {
                    ObjectPatProp::Assign(assign) => (
                        &assign.key.id,
                        assign.key.id.sym.to_string(),
                        assign.value.as_deref(),
                    ),
                    ObjectPatProp::KeyValue(kv) => {
                        let Some(key) = prop_name(&kv.key) else {
                            continue;
                        };
                        match &*kv.value {
                            Pat::Ident(binding) => (&binding.id, key, None),
                            Pat::Assign(assign) => match &*assign.left {
                                Pat::Ident(binding) => (&binding.id, key, Some(&*assign.right)),
                                _ => continue,
                            },
                            _ => continue,
                        }
                    }
                    ObjectPatProp::Rest(_) => continue,
                };
                let held = if scope.reassigned.contains(binding.sym.as_ref()) {
                    vec![ValueAt::Unread]
                } else {
                    vec![ValueAt::Param {
                        depth: 0,
                        index,
                        keys: vec![key.clone()],
                    }]
                };
                out.held.insert(ident_key(binding), held);
                out.names.push(named(binding, index, vec![key.clone()]));
                if let Some(default) = default {
                    out.default_texts
                        .push((index, vec![key.clone()], text_of(default, &identity)));
                    out.defaults
                        .push((index, vec![key], self.value_of(default, scope, &bound)));
                    out.defaulted_names.extend(defaulted(binding, default));
                }
            }
        }
        out
    }
}

/// The call that invokes a value, where it is written.
#[derive(Debug, Clone, Copy)]
pub(super) struct Invoke<'a> {
    pub(super) file: &'a Path,
    pub(super) call: &'a CallIr,
    pub(super) construction: bool,
    /// How many leading arguments a `bind` the value was read through has
    /// bound ahead of this call's own (carrick#3504 S4d-b): the call's
    /// argument `i` fills the function's parameter `bound + i`, and the
    /// parameters before `bound` hold the bound arguments, which the
    /// decided step reads (`DiscoverySite::bound`).
    pub(super) bound: usize,
}

/// One value a position may hold, read (carrick#2432). `R` is what the
/// consumer made of a resolved end ([`Follow`]).
#[derive(Debug, Clone)]
pub(super) enum Held<R> {
    /// A parameter of the body it is read in: how many functions out, its
    /// position and keys. The callers of that body decide it.
    Param(u8, usize, Vec<String>),
    /// A function written at a caller, or a parameter of a function written
    /// in the body: what runs it decides, which no caller here states.
    Callback,
    /// An end the consumer followed.
    Reached(R),
    /// The value holds nothing the resolver can read, for this reason
    /// (carrick#3688 U2): the consumer reads it as a hole and decides what
    /// the reason means for the row.
    Stop(Stop),
}

/// Why a name or member the compiler's row reaches no in-repo definition
/// for holds nothing the resolver reads: the row's own hole, a declaration
/// outside the service, else a form the resolver does not read (a package's
/// or the language library's value no consumer labelled).
fn reach_stop(reach: &Reach) -> Stop {
    match reach {
        Reach::Unknown(hole) => Stop::from(*hole),
        Reach::OutsideService(..) => Stop::OutsideService,
        Reach::Function(..) | Reach::NoFunction => Stop::UnreadExpression,
    }
}

/// What a consumer makes of each end the resolver reaches, at the point it
/// reaches it.
pub(super) trait Follow<'a> {
    type Reached: Default;

    /// The name or member read at `lo..hi` in `file`, when the consumer
    /// knows what it is from the compiler's row there (discovery: a
    /// labelled export). `None` reads the row as a definition.
    fn export(
        &mut self,
        file: &'a Path,
        lo: u32,
        hi: u32,
        kind: Kind,
        invoke: Invoke<'a>,
    ) -> Option<Self::Reached>;

    /// The value is the in-repo definition `key` of `target`.
    fn definition(&mut self, target: PathBuf, key: String, invoke: Invoke<'a>) -> Self::Reached;

    /// The value is `function`, written in place in `file`. `maker`: the
    /// call of the factory that returned it, when the function is written
    /// directly in that factory's body (carrick#3504 S0b).
    fn written(
        &mut self,
        file: &'a Path,
        function: &'a FnIr,
        invoke: Invoke<'a>,
        maker: Option<Maker<'a>>,
    ) -> Self::Reached;

    /// `reached` was read through a `bind` that bound arguments ahead of
    /// the call `invoke` (carrick#3504 S4d-b): `bind` is the `bind` call.
    /// The default keeps `reached` as it is.
    fn bound(
        &mut self,
        reached: Self::Reached,
        _invoke: Invoke<'a>,
        _bind: (&'a Path, &CallIr),
    ) -> Self::Reached {
        reached
    }
}

/// The call of an own factory that made the function a value holds
/// (carrick#3504 S0b, rule 2.7's per-caller fan-out through a closure):
/// what fills a parameter of the factory the function reads.
#[derive(Debug, Clone, Copy)]
pub(super) struct Maker<'a> {
    /// The factory call, where it is written.
    pub(super) call: Invoke<'a>,
    /// The factory, with the file it is written in.
    pub(super) factory: (&'a Path, &'a FnIr),
    /// How many functions the body that runs the made function is inside
    /// the one the factory call is written in: a parameter the call passes
    /// is that many further out. `None` where the call is not written in a
    /// body around the one that runs the function: read through a module
    /// binding (written in another function), or returned by another
    /// factory (`return make(o)`, written in that factory). A parameter it
    /// passes is then read as nothing, as before the step.
    pub(super) out: Option<u8>,
}

/// An object literal a value may hold, with the factory call that made it
/// (carrick#2448).
struct ObjectAt<'a, 'v> {
    file: &'a Path,
    fields: &'v BTreeMap<String, Vec<ValueAt>>,
    maker: Option<Maker<'a>>,
}

/// A callee's parameters' defaults, with the file they are read in.
pub(super) type Defaults<'a> = (&'a Path, &'a [(usize, Vec<String>, Vec<ValueAt>)]);

/// Whether `function` is written directly in `factory`'s body, one function
/// in: a parameter it reads one function out is the factory's.
pub(super) fn written_in(factory: &FnIr, function: &FnIr) -> bool {
    factory
        .nested
        .iter()
        .chain(&factory.detached)
        .any(|inner| std::ptr::eq(inner, function))
}

/// Follows a value to the in-repo definition it is, and nothing else
/// (carrick#5288): [`Resolver::hands`] compares that definition with the
/// function a value hop runs.
struct Which;

impl<'a> Follow<'a> for Which {
    type Reached = Option<(PathBuf, String)>;

    fn export(
        &mut self,
        _file: &'a Path,
        _lo: u32,
        _hi: u32,
        _kind: Kind,
        _invoke: Invoke<'a>,
    ) -> Option<Self::Reached> {
        // No label here: the row is read as the definition it names.
        None
    }

    fn definition(&mut self, target: PathBuf, key: String, _invoke: Invoke<'a>) -> Self::Reached {
        Some((target, key))
    }

    fn written(
        &mut self,
        _file: &'a Path,
        _function: &'a FnIr,
        _invoke: Invoke<'a>,
        _maker: Option<Maker<'a>>,
    ) -> Self::Reached {
        None
    }
}

/// What a call of a runner hands the runner's parameter a value hop runs
/// (carrick#5288).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Handing {
    /// The function itself.
    Hands,
    /// A parameter of the body the call is written in: position and keys.
    PassesOn(usize, Vec<String>),
    /// A different function, or a callback.
    Other,
    /// Nothing the resolver reads.
    Unread,
}

pub(super) fn defaults_of<'a>(callee: Option<(&'a Path, &'a FnIr)>) -> Option<Defaults<'a>> {
    callee.map(|(file, callee)| (file, callee.param_defaults.as_slice()))
}

/// The values a key holds, `unfilled` the writes of it read through a
/// spread whose parameter's callers held nothing ([`ValueAt::spread_param_at`]).
/// When nothing else is held, each such write keeps the reading it had
/// before ruling R-SP, unread, one per write as before the rule, rather
/// than stating that nothing binds the key: a function run only through a
/// value, or a method another service calls, has no caller the resolver
/// finds, though one writes the key (carrick#4025).
pub(super) fn unread_where_spread_unfilled<R>(values: &mut Vec<Held<R>>, unfilled: usize) {
    if values.is_empty() {
        values.extend((0..unfilled).map(|_| Held::Stop(Stop::UnreadExpression)));
    }
}

/// Count one write read through a spread (`spread`) whose parameter's
/// callers held nothing (`held` empty). Before ruling R-SP the read stopped
/// at the spread nearest the call, so the unfilled writes counted further
/// up for this one (`unfilled` past `before`) collapse into it.
pub(super) fn note_unfilled<R>(
    unfilled: &mut usize,
    before: usize,
    spread: bool,
    held: &[Held<R>],
) {
    if spread && held.is_empty() {
        *unfilled = before + 1;
    }
}

/// One per service run, built after the compiler rows are read: the one
/// caller index and the constructions, and the guards one query holds.
pub(super) struct Resolver<'a> {
    inputs: &'a RequestSummaryInputs,
    /// The run's other services, in declared order (carrick#2618): a file of
    /// one of them is read with that service's own inputs.
    siblings: &'a [&'a RequestSummaryInputs],
    /// Each function's callers, through what the rows say each call reaches:
    /// what fills a parameter a value is read from (carrick#2432).
    /// Built on first use: the text reader never asks.
    callers: std::cell::OnceCell<super::decided_sites::Calls<'a>>,
    /// Each class of the service read through its constructions, with them
    /// (carrick#2452): what fills a field its constructor sets from a
    /// parameter.
    /// Built on first use: the text reader never asks.
    constructed: std::cell::OnceCell<super::constructions::Constructed<'a>>,
    /// How many own factories' returns the value being read is inside.
    returns_depth: Cell<usize>,
    /// The fields being read through their constructions (carrick#2452): a
    /// construction that passes a field of a class whose field is being
    /// read (`new Fork({ send: this.send })` in a method of `Fork`) adds
    /// nothing.
    fields_reading: RefCell<HashSet<(&'a Path, u32, String)>>,
    /// The step census that sets the decision record's per-query step cap
    /// (D7). It counts and never stops a read.
    census: Cell<Census>,
    /// How many resolver calls are open, and the step count when the
    /// outermost one opened.
    open: Cell<(usize, usize)>,
    /// The open query has read more than [`MAX_QUERY_STEPS`] values: every
    /// read until it closes holds nothing, and it answers so.
    capped: Cell<bool>,
    /// The step cap: [`MAX_QUERY_STEPS`], lowered by tests.
    cap: usize,
    /// The module bindings being read (carrick#3504 S1): a binding written
    /// with its own value adds nothing (soundness rule 7).
    bindings_reading: RefCell<HashSet<(PathBuf, u32, String)>>,
    /// The declarations being read for their text (carrick#3504 S2): a
    /// value that reads itself holds no text.
    texts_reading: RefCell<HashSet<(PathBuf, u32, String)>>,
    /// Whether the open text query reads a parameter as the texts its
    /// callers pass, and as whole texts or as pieces
    /// ([`Self::texts_through_callers`], carrick#3504 B10-1b;
    /// [`Self::pieces_through_callers`], B10-2a2). Off for every other entry
    /// point, which answers a parameter as before.
    callers_mode: Cell<text_reader::CallersRead>,
    /// The exported module bindings some importer may change or hand on,
    /// by declaring file and name; `None`: every one is contested
    /// (carrick#2448). Built on first use.
    contested: std::cell::OnceCell<Option<HashSet<(PathBuf, String)>>>,
    /// The calls, by file and span, a read of a value for held nothing at
    /// one step: a parameter no caller fills there and no default gives, or
    /// a key the value passed there does not write ([`Self::passed_noting`]).
    /// One of the values the call's callee may hold is then nothing the
    /// resolver read, so the ones it did read are not all it holds
    /// (carrick-cloud#4322, [`Self::held_nothing_at`]).
    held_nothing: RefCell<HashSet<(PathBuf, u32, u32)>>,
}

/// What the resolver read (carrick#3504 S0): every value read, how many
/// queries (outermost resolver calls, the ends their consumer followed
/// inside them included), and the most values one query read.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Census {
    pub(super) steps: usize,
    pub(super) queries: usize,
    pub(super) max_query_steps: usize,
    /// The queries that read more than [`MAX_QUERY_STEPS`] values and
    /// answered that they cannot say.
    pub(super) capped_queries: usize,
}

/// One open resolver call; the outermost one closing ends a query.
struct Query<'r, 'a>(&'r Resolver<'a>);

impl Drop for Query<'_, '_> {
    fn drop(&mut self) {
        let (depth, start) = self.0.open.get();
        self.0.open.set((depth - 1, start));
        if depth == 1 {
            let mut census = self.0.census.get();
            census.queries += 1;
            census.max_query_steps = census.max_query_steps.max(census.steps - start);
            if self.0.capped.get() {
                census.capped_queries += 1;
                self.0.capped.set(false);
            }
            self.0.census.set(census);
        }
    }
}

impl<'a> Resolver<'a> {
    pub(super) fn new(
        inputs: &'a RequestSummaryInputs,
        siblings: &'a [&'a RequestSummaryInputs],
    ) -> Self {
        Resolver {
            inputs,
            siblings,
            callers: std::cell::OnceCell::new(),
            constructed: std::cell::OnceCell::new(),
            returns_depth: Cell::new(0),
            fields_reading: RefCell::new(HashSet::new()),
            census: Cell::new(Census::default()),
            open: Cell::new((0, 0)),
            capped: Cell::new(false),
            cap: MAX_QUERY_STEPS,
            bindings_reading: RefCell::new(HashSet::new()),
            texts_reading: RefCell::new(HashSet::new()),
            callers_mode: Cell::new(text_reader::CallersRead::Off),
            contested: std::cell::OnceCell::new(),
            held_nothing: RefCell::new(HashSet::new()),
        }
    }

    /// Whether a read for the call spanning `lo..hi` in `file` held nothing
    /// at some step ([`Self::held_nothing`]).
    pub(super) fn held_nothing_at(&self, file: &Path, lo: u32, hi: u32) -> bool {
        self.held_nothing
            .borrow()
            .contains(&(file.to_path_buf(), lo, hi))
    }

    /// Each function's callers ([`Self::callers`]'s index).
    fn callers(&self) -> &super::decided_sites::Calls<'a> {
        self.callers
            .get_or_init(|| super::decided_sites::Calls::through_reach(self.inputs))
    }

    /// Each class read through its constructions.
    fn constructed(&self) -> &super::constructions::Constructed<'a> {
        self.constructed
            .get_or_init(|| super::constructions::constructed(self.inputs))
    }

    /// The same resolver with a lower step cap.
    #[cfg(test)]
    pub(super) fn with_cap(mut self, cap: usize) -> Self {
        self.cap = cap;
        self
    }

    /// Whether the open query is over the step cap: what it reads now is
    /// not all the value holds, so no consumer keeps it.
    pub(super) fn capping(&self) -> bool {
        self.capped.get()
    }

    /// Counts one value read; `true` once the open query is over the cap.
    fn step(&self) -> bool {
        let mut census = self.census.get();
        census.steps += 1;
        self.census.set(census);
        if census.steps - self.open.get().1 > self.cap {
            self.capped.set(true);
        }
        self.capped.get()
    }

    /// What a resolver call answers: what it read, or, when it is the
    /// outermost call of a query over the cap, one value nothing reads.
    fn settle<R>(&self, out: Vec<Held<R>>) -> Vec<Held<R>> {
        if self.open.get().0 == 1 && self.capped.get() {
            return vec![Held::Stop(Stop::FanOutCap)];
        }
        out
    }

    /// What the resolver has read so far.
    pub(super) fn census(&self) -> Census {
        self.census.get()
    }

    /// Opens a resolver call for the census.
    fn enter(&self) -> Query<'_, 'a> {
        let (depth, start) = self.open.get();
        let start = if depth == 0 {
            self.capped.set(false);
            self.census.get().steps
        } else {
            start
        };
        self.open.set((depth + 1, start));
        Query(self)
    }

    /// The inputs that hold `file`: this service's, else the first sibling's
    /// that does.
    pub(super) fn inputs_for(&self, file: &Path) -> &'a RequestSummaryInputs {
        super::discovery::inputs_holding(self.inputs, self.siblings, file)
    }

    /// The definition `key` of `file`, the file as `inputs` keys it.
    pub(super) fn function(&self, file: &Path, key: &str) -> Option<(&'a Path, &'a FnIr)> {
        let (path, ir) = self.inputs_for(file).files.get_key_value(file)?;
        Some((path.as_path(), ir.functions.get(key)?))
    }

    /// The function written in `file` whose node starts at `start`, at any
    /// depth of any body.
    pub(super) fn written_function(&self, file: &Path, start: u32) -> Option<&'a FnIr> {
        fn find(ir: &FnIr, start: u32) -> Option<&FnIr> {
            if ir.site.as_ref().is_some_and(|site| site.lo == start) {
                return Some(ir);
            }
            ir.nested
                .iter()
                .chain(&ir.detached)
                .chain(&ir.param_functions)
                .find_map(|inner| find(inner, start))
        }
        let ir = self.inputs_for(file).files.get(file)?;
        let mut keys: Vec<&String> = ir.functions.keys().collect();
        keys.sort();
        keys.into_iter()
            .map(|key| &ir.functions[key])
            .chain(std::iter::once(&ir.module_level))
            .chain(&ir.constructor_defaults)
            .find_map(|body| find(body, start))
    }

    /// The call written in `file` whose node starts at `start` (discovery
    /// numbering, as [`ValueAt::Returned`] holds it), at any depth of any
    /// body.
    pub(super) fn written_call(&self, file: &Path, start: u32) -> Option<&'a CallIr> {
        fn find(ir: &FnIr, start: u32) -> Option<&CallIr> {
            ir.read_calls()
                .map(|(call, _)| call)
                .find(|call| call.site.lo == start)
                .or_else(|| {
                    ir.nested
                        .iter()
                        .chain(&ir.detached)
                        .chain(&ir.param_functions)
                        .find_map(|inner| find(inner, start))
                })
        }
        let ir = self.inputs_for(file).files.get(file)?;
        let mut keys: Vec<&String> = ir.functions.keys().collect();
        keys.sort();
        keys.into_iter()
            .map(|key| &ir.functions[key])
            .chain(std::iter::once(&ir.module_level))
            .chain(&ir.constructor_defaults)
            .find_map(|body| find(body, start))
    }

    /// The in-repo definitions the call `call`, written in `file`, runs when
    /// its callee is a destructured module binding the resolver reads (K3:
    /// `const { default: init } = await services[name]()`, `init(app)`):
    /// `None` unless the compiler's row names such a binding and every value
    /// it holds is a definition, so a callee read only in part adds no
    /// caller.
    pub(super) fn binding_definitions(
        &self,
        file: &'a Path,
        call: &'a CallIr,
    ) -> Option<Vec<(PathBuf, String)>> {
        struct Definitions;
        impl<'a> Follow<'a> for Definitions {
            type Reached = Option<(PathBuf, String)>;

            fn export(
                &mut self,
                _: &'a Path,
                _: u32,
                _: u32,
                _: Kind,
                _: Invoke<'a>,
            ) -> Option<Self::Reached> {
                None
            }

            fn definition(&mut self, target: PathBuf, key: String, _: Invoke<'a>) -> Self::Reached {
                Some((target, key))
            }

            fn written(
                &mut self,
                _: &'a Path,
                _: &'a FnIr,
                _: Invoke<'a>,
                _: Option<Maker<'a>>,
            ) -> Self::Reached {
                None
            }
        }
        let invoke = Invoke {
            file,
            call,
            construction: false,
            bound: 0,
        };
        let row = self
            .row_at(file, call.site.lo, call.site.hi, Kind::Call)
            .ok()?;
        let (path, line, symbol) = self.declared_binding(row)?;
        // A destructured key alone: any other binding's value may be one a
        // `bind` shifted the arguments of, which a caller edge cannot say.
        self.inputs_for(path)
            .files
            .get(path)?
            .module_bindings
            .get(&(line, symbol.clone()))
            .filter(|binding| binding.destructured)?;
        let held = self.binding_values(&mut Definitions, path, line, &symbol, invoke)?;
        let mut out = Vec::new();
        for held in held {
            match held {
                Held::Reached(Some(definition)) if !out.contains(&definition) => {
                    out.push(definition);
                }
                Held::Reached(Some(_)) => {}
                _ => return None,
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// What `value`, read in a body of `file`, holds when `invoke` runs it
    /// (carrick#2432): a parameter of that body is left for its callers; a
    /// name or member is what `follow` says its row is, else the in-repo
    /// definition the row names; a function written in place is that
    /// function. `at_caller` reads a function written in place as a
    /// callback, whatever runs it filling it.
    pub(super) fn read_value<F: Follow<'a>>(
        &self,
        follow: &mut F,
        file: &'a Path,
        value: &ValueAt,
        invoke: Invoke<'a>,
        at_caller: bool,
    ) -> Vec<Held<F::Reached>> {
        let _query = self.enter();
        if self.step() {
            return self.settle(Vec::new());
        }
        let out = self.read_in(follow, file, value, invoke, at_caller);
        self.settle(out)
    }

    fn read_in<F: Follow<'a>>(
        &self,
        follow: &mut F,
        file: &'a Path,
        value: &ValueAt,
        invoke: Invoke<'a>,
        at_caller: bool,
    ) -> Vec<Held<F::Reached>> {
        let stop = |reason: Stop| vec![Held::Stop(reason)];
        match value {
            ValueAt::Param { depth, index, keys } => {
                vec![Held::Param(*depth, *index, keys.clone())]
            }
            ValueAt::Field {
                lo,
                hi,
                class,
                field,
            } => match self.field_values(follow, file, *class, field, invoke) {
                Some(held) => held,
                None => {
                    let read = ValueAt::Read {
                        lo: *lo,
                        hi: *hi,
                        member: true,
                        holds: Holds::Nothing,
                    };
                    self.read_value(follow, file, &read, invoke, at_caller)
                }
            },
            ValueAt::Read { lo, hi, member, .. } => {
                let kind = if *member { Kind::Member } else { Kind::Ident };
                if let Some(reached) = follow.export(file, *lo, *hi, kind, invoke) {
                    return vec![Held::Reached(reached)];
                }
                match self.inputs_for(file).row_names(file, *lo, *hi, kind) {
                    Reach::Function(target, key) => {
                        vec![Held::Reached(follow.definition(target, key, invoke))]
                    }
                    // A member no definition answers: what the row says.
                    reach if *member => stop(reach_stop(&reach)),
                    // A name the compiler declares as a module binding is
                    // every value written to it (carrick#3504 S1).
                    reach => self
                        .row_at(file, *lo, *hi, kind)
                        .ok()
                        .and_then(|row| self.declared_binding(row))
                        .and_then(|(path, line, symbol)| {
                            self.binding_values(follow, path, line, &symbol, invoke)
                        })
                        .unwrap_or_else(|| stop(reach_stop(&reach))),
                }
            }
            ValueAt::Returned {
                lo,
                hi,
                out,
                member,
                local,
                ..
            } => {
                // `f.bind(this)` is `f`: the member the compiler's row names
                // as the language library's `bind` returns its object.
                // With arguments bound (`f.bind(this, a)`), they fill the
                // leading parameters ahead of the call's own (carrick#3504
                // S4d-b): read when every one is text no parameter of the
                // function that writes the bind moves, and the bind is the
                // first one the value is read through.
                if let Some(call) = member
                    && self.is_library_bind(file, call.lo, call.hi)
                {
                    let bind = if call.args == 1 {
                        None
                    } else {
                        self.written_call(file, *lo)
                            .filter(|bind| bind.args_are_closed_text())
                            .filter(|_| invoke.bound == 0)
                            .map(|bind| (bind, call.args - 1))
                    };
                    if call.args == 1 || bind.is_some() {
                        let inner = Invoke {
                            bound: bind.map_or(0, |(_, count)| count),
                            ..invoke
                        };
                        let mut out = Vec::new();
                        for object in &call.object {
                            out.extend(self.read_value(follow, file, object, inner, at_caller));
                        }
                        if let Some((bind, _)) = bind {
                            out = out
                                .into_iter()
                                .map(|held| match held {
                                    Held::Reached(reached) => {
                                        Held::Reached(follow.bound(reached, invoke, (file, bind)))
                                    }
                                    other => other,
                                })
                                .collect();
                        }
                        if !out.is_empty() {
                            return out;
                        }
                    }
                }
                // A call result that is no in-repo factory's.
                let Some((factory_file, factory)) = self.factory_of(file, *lo, *hi, local) else {
                    return stop(Stop::UnreadExpression);
                };
                if self.returns_depth.get() >= MAX_VALUES {
                    return stop(Stop::FanOutCap);
                }
                // The factory call itself fills the parameters of the
                // factory a function it returns reads (carrick#3504 S0b).
                let maker = self.maker_of(file, *lo, *out, (factory_file, factory));
                self.returns_depth.set(self.returns_depth.get() + 1);
                let mut held = Vec::new();
                for returned in &factory.returned_values {
                    match returned {
                        // A parameter of the factory: its own call fills it,
                        // and this reads nothing the call passes there.
                        ValueAt::Param { .. } => held.push(Held::Stop(Stop::CallerArgMissing)),
                        // A function the factory's own body writes: one
                        // function in, so its parameters are the factory's.
                        ValueAt::Function(start) => {
                            match self
                                .written_function(factory_file, *start)
                                .filter(|function| written_in(factory, function))
                            {
                                Some(function) => held.push(Held::Reached(follow.written(
                                    factory_file,
                                    function,
                                    invoke,
                                    maker,
                                ))),
                                None => held.extend(self.read_value(
                                    follow,
                                    factory_file,
                                    returned,
                                    invoke,
                                    false,
                                )),
                            }
                        }
                        other => {
                            held.extend(self.read_value(follow, factory_file, other, invoke, false))
                        }
                    }
                }
                self.returns_depth.set(self.returns_depth.get() - 1);
                // A factory that returns nothing.
                if held.is_empty() {
                    stop(Stop::ValueNeverBound)
                } else {
                    held
                }
            }
            ValueAt::Function(_) if at_caller => vec![Held::Callback],
            ValueAt::Function(start) => match self.written_function(file, *start) {
                Some(function) => vec![Held::Reached(follow.written(file, function, invoke, None))],
                None => stop(Stop::NoBody),
            },
            // The value at a key of an object: what the member's own row
            // reaches, as `Read` with `member` reads it, else the key of
            // each object the object may hold (carrick#3504 S4b-2).
            ValueAt::KeyOf { lo, hi, .. } => {
                if let Some(reached) = follow.export(file, *lo, *hi, Kind::Member, invoke) {
                    return vec![Held::Reached(reached)];
                }
                match self.inputs_for(file).row_names(file, *lo, *hi, Kind::Member) {
                    Reach::Function(target, key) => {
                        vec![Held::Reached(follow.definition(target, key, invoke))]
                    }
                    // An object the resolver cannot read the key of.
                    _ => self
                        .key_values(follow, file, value, invoke)
                        .unwrap_or_else(|| stop(Stop::UnreadExpression)),
                }
            }
            // The text variants are the names lowering's: this walk reads
            // none of them (carrick#3504 S2).
            | ValueAt::Object { .. }
            | ValueAt::Lit(_)
            | ValueAt::Concat(_)
            | ValueAt::Member { .. }
            | ValueAt::BuiltIn { .. }
            | ValueAt::Alt { .. }
            | ValueAt::Entries(_)
            | ValueAt::Elements(_)
            | ValueAt::Each { .. }
            // A maker's `new` is the receiver walk's alone, any other the
            // guards' (carrick#3504 S7b-2).
            | ValueAt::New { .. }
            | ValueAt::Constructed { .. }
            | ValueAt::Loaded { .. }
            | ValueAt::Unstated { .. }
            | ValueAt::Unread => stop(Stop::UnreadExpression),
        }
    }

    /// The factory call starting at `lo` in `file`, as the maker of what
    /// `factory` returns ([`Maker`]).
    fn maker_of(
        &self,
        file: &'a Path,
        lo: u32,
        out: u8,
        factory: (&'a Path, &'a FnIr),
    ) -> Option<Maker<'a>> {
        self.written_call(file, lo).map(|call| Maker {
            call: Invoke {
                file,
                call,
                construction: false,
                bound: 0,
            },
            factory,
            out: (self.bindings_reading.borrow().is_empty() && self.returns_depth.get() == 0)
                .then_some(out),
        })
    }

    /// The factory the call spanning `lo..hi` of `file` calls, with the file
    /// it is written in: the definition the row reaches, or the one function
    /// a callee held in a local names (`const make = (m) => …`), which no
    /// file keys (carrick#2448 T2).
    fn factory_of(
        &self,
        file: &'a Path,
        lo: u32,
        hi: u32,
        local: &[u32],
    ) -> Option<(&'a Path, &'a FnIr)> {
        if let Reach::Function(target, key) = self.inputs_for(file).reach(file, lo, hi)
            && let Some(found) = self.function(&target, &key)
        {
            return Some(found);
        }
        let [start] = local else {
            return None;
        };
        let (path, _) = self.inputs_for(file).files.get_key_value(file)?;
        Some((path.as_path(), self.written_function(file, *start)?))
    }

    /// What the key of a [`ValueAt::KeyOf`] callee holds when `invoke` runs
    /// it (carrick#2448): the value at the key of each object literal the
    /// object may hold, an in-repo factory's returned object or a module
    /// binding's, and the key of a parameter's value for its callers to
    /// fill. `None` when some value the object may hold is no object
    /// literal this can read, or one something changes (soundness rule
    /// 2.3.3): the member is then read as itself.
    pub(super) fn key_values<'v, F: Follow<'a>>(
        &self,
        follow: &mut F,
        file: &'a Path,
        value: &'v ValueAt,
        invoke: Invoke<'a>,
    ) -> Option<Vec<Held<F::Reached>>>
    where
        'a: 'v,
    {
        let ValueAt::KeyOf { object, key, .. } = value else {
            return None;
        };
        // The key is one text the code states (a literal, or a `const`).
        let (key, _) = self.one_text(file, key).ok()?;
        let key = &key;
        let _query = self.enter();
        let mut out: Vec<Held<F::Reached>> = Vec::new();
        let mut objects: Vec<ObjectAt<'a, 'v>> = Vec::new();
        let mut modules: Vec<(PathBuf, String)> = Vec::new();
        for held in object {
            // The namespace of a module an `import()` loads, or of each
            // module a registry's thunks load: the export under the key.
            if let Some(loaded) = self.loaded_modules(file, held) {
                modules.extend(loaded);
                continue;
            }
            match held {
                // `options.client.get`: what the callers write at the key.
                ValueAt::Param { depth, index, keys } => {
                    let mut keys = keys.clone();
                    keys.push(key.clone());
                    out.push(Held::Param(*depth, *index, keys));
                }
                other => {
                    if !self.objects_of(file, other, None, &mut objects) {
                        return None;
                    }
                }
            }
        }
        if objects.is_empty() && modules.is_empty() {
            return None;
        }
        for (importer, specifier) in &modules {
            out.extend(self.module_export(follow, importer, specifier, key, invoke));
        }
        // One module binding read twice (`if (c) return c; …; return c`) is
        // one object (carrick#3670): no factory call made it.
        let mut seen: HashSet<*const BTreeMap<String, Vec<ValueAt>>> = HashSet::new();
        objects.retain(|object| object.maker.is_some() || seen.insert(object.fields));
        for object in objects {
            // An object that writes no such key.
            let Some(values) = object.fields.get(key) else {
                out.push(Held::Stop(Stop::ValueNeverBound));
                continue;
            };
            for value in values {
                match value {
                    // A parameter of the factory: its own call fills it,
                    // and this reads nothing the call passes there.
                    ValueAt::Param { .. } => out.push(Held::Stop(Stop::CallerArgMissing)),
                    ValueAt::Function(start) => match self.written_function(object.file, *start) {
                        Some(function) => {
                            let maker = object
                                .maker
                                .filter(|maker| written_in(maker.factory.1, function));
                            out.push(Held::Reached(follow.written(
                                object.file,
                                function,
                                invoke,
                                maker,
                            )));
                        }
                        None => out.push(Held::Stop(Stop::NoBody)),
                    },
                    other => out.extend(self.read_value(follow, object.file, other, invoke, false)),
                }
            }
        }
        Some(self.settle(out))
    }

    /// The modules `value`, read in `file`, may hold the namespace of, each
    /// as the file that loads it and its specifier: an `import()` with a
    /// literal specifier, or the call of a thunk a registry object holds
    /// (`services[name]()`, each entry `() => import("./m")`), the entry its
    /// key names when that is one text, else every entry. `None` when some
    /// value it may hold is none of these (a registry something may change,
    /// a thunk that returns anything else): nothing is guessed.
    fn loaded_modules(&self, file: &'a Path, value: &ValueAt) -> Option<Vec<(PathBuf, String)>> {
        match value {
            ValueAt::Loaded { specifier, .. } => {
                Some(vec![(file.to_path_buf(), specifier.clone())])
            }
            ValueAt::Returned {
                lo,
                member: None,
                local,
                ..
            } if local.is_empty() => {
                let call = self.written_call(file, *lo)?;
                let ValueAt::KeyOf { object, key, .. } = call.callee_key.as_ref()? else {
                    return None;
                };
                let named = self.one_text(file, key).ok().map(|(text, _)| text);
                let mut registries: Vec<ObjectAt<'a, '_>> = Vec::new();
                for held in object {
                    if !self.objects_of(file, held, None, &mut registries) {
                        return None;
                    }
                }
                let mut out = Vec::new();
                for registry in &registries {
                    let entries: Vec<&Vec<ValueAt>> = match &named {
                        Some(name) => vec![registry.fields.get(name)?],
                        None => registry.fields.values().collect(),
                    };
                    for values in entries {
                        for entry in values {
                            let ValueAt::Function(start) = entry else {
                                return None;
                            };
                            let thunk = self.written_function(registry.file, *start)?;
                            if thunk.returned_values.is_empty() {
                                return None;
                            }
                            for returned in &thunk.returned_values {
                                let ValueAt::Loaded { specifier, .. } = returned else {
                                    return None;
                                };
                                out.push((registry.file.to_path_buf(), specifier.clone()));
                            }
                        }
                    }
                }
                (!out.is_empty() && out.len() <= MAX_VALUES).then_some(out)
            }
            _ => None,
        }
    }

    /// What the export `key` of the module `importer` loads by `specifier`
    /// is: the definition a published binding of that name is, else why not.
    fn module_export<F: Follow<'a>>(
        &self,
        follow: &mut F,
        importer: &Path,
        specifier: &str,
        key: &str,
        invoke: Invoke<'a>,
    ) -> Vec<Held<F::Reached>> {
        let Some(ImportedBinding::Module(published)) =
            self.inputs_for(importer).bindings.load(importer, specifier)
        else {
            return vec![Held::Stop(Stop::UnreadExpression)];
        };
        let Some(binding) = published.iter().find(|binding| binding.published == key) else {
            return vec![Held::Stop(Stop::ValueNeverBound)];
        };
        match self.function(&binding.file, &binding.name) {
            Some(_) => vec![Held::Reached(follow.definition(
                binding.file.clone(),
                binding.name.clone(),
                invoke,
            ))],
            None => vec![Held::Stop(Stop::UnreadExpression)],
        }
    }

    /// Each object literal `value`, read in `file`, may hold, pushed to
    /// `out` with the factory call that made it. `false` when it may hold
    /// anything else, or an object something may change.
    fn objects_of<'v>(
        &self,
        file: &'a Path,
        value: &'v ValueAt,
        maker: Option<Maker<'a>>,
        out: &mut Vec<ObjectAt<'a, 'v>>,
    ) -> bool
    where
        'a: 'v,
    {
        if self.step() {
            return false;
        }
        match value {
            // A spread or a computed key may put any key in, over the one
            // written: the written key is not known to be the entry.
            ValueAt::Object { open: true, .. } => false,
            ValueAt::Object { fields, .. } => {
                out.push(ObjectAt {
                    file,
                    fields,
                    maker,
                });
                true
            }
            // A module binding that holds the object, when every module
            // reads only a member of it: its initialiser and each value a
            // plain write places in it (carrick#3670, ruling R5).
            ValueAt::Read {
                lo,
                hi,
                member: false,
                ..
            } => {
                let Some((path, line, symbol)) = self
                    .row_at(file, *lo, *hi, Kind::Ident)
                    .ok()
                    .and_then(|row| self.declared_binding(row))
                else {
                    return false;
                };
                let Some(declaring) = self.inputs.files.get(path) else {
                    return false;
                };
                let Some(binding) = declaring
                    .module_bindings
                    .get(&(line, symbol.clone()))
                    .filter(|binding| binding.values_read())
                else {
                    return false;
                };
                let table_name = declaring
                    .declared_at
                    .get(&symbol)
                    .map_or(symbol.clone(), |(_, name)| name.clone());
                if binding.unplaceable
                    || !binding.object_kept
                    || (binding.init.is_empty() && binding.writes.is_empty())
                    || (binding.exported && self.contested_exports(path, &table_name))
                {
                    return false;
                }
                let reading = (path.to_path_buf(), line, symbol);
                if !self.bindings_reading.borrow_mut().insert(reading.clone()) {
                    return false;
                }
                // `let c;` adds nothing; a write is read where it is placed.
                let held = binding
                    .init
                    .iter()
                    .all(|init| self.objects_of(path, init, None, out))
                    && binding.writes.iter().all(|at| {
                        placed_write(declaring, *at).is_some_and(|(_, write)| {
                            !write.values.is_empty()
                                && write
                                    .values
                                    .iter()
                                    .all(|value| self.objects_of(path, value, None, out))
                        })
                    });
                self.bindings_reading.borrow_mut().remove(&reading);
                held
            }
            // An in-repo factory's returned objects.
            ValueAt::Returned {
                lo,
                hi,
                out: depth,
                local,
                ..
            } => {
                let Some((factory_file, factory)) = self.factory_of(file, *lo, *hi, local) else {
                    return false;
                };
                if self.returns_depth.get() >= MAX_VALUES || factory.returned_values.is_empty() {
                    return false;
                }
                let maker = self.maker_of(file, *lo, *depth, (factory_file, factory));
                self.returns_depth.set(self.returns_depth.get() + 1);
                let held = factory
                    .returned_values
                    .iter()
                    .all(|returned| self.objects_of(factory_file, returned, maker, out));
                self.returns_depth.set(self.returns_depth.get() - 1);
                held
            }
            _ => false,
        }
    }

    /// Whether some module may change, or hand on, the object the exported
    /// binding `name` of `file` holds: an importer that does more than read
    /// a member of it, a namespace import or a load of the module, or any
    /// use no row follows. Without rows every export is contested.
    fn contested_exports(&self, file: &Path, name: &str) -> bool {
        let contested = self.contested.get_or_init(|| {
            let links = self.inputs.links.as_ref()?;
            if links.open() {
                return None;
            }
            let mut out: HashSet<(PathBuf, String)> = HashSet::new();
            for (importer, ir) in &self.inputs.files {
                for local in ir.imported.keys() {
                    match links.get(importer, local) {
                        Some(super::row_links::RowLink::Declared(at, declared))
                            if !ir.kept_imports.contains(local) =>
                        {
                            out.insert((at.clone(), declared.clone()));
                        }
                        Some(super::row_links::RowLink::Module(published)) => out.extend(
                            published
                                .iter()
                                .map(|binding| (binding.file.clone(), binding.name.clone())),
                        ),
                        _ => {}
                    }
                }
                for specifier in &ir.loads {
                    if let Some(ImportedBinding::Module(published)) =
                        self.inputs.bindings.load(importer, specifier)
                    {
                        out.extend(
                            published
                                .iter()
                                .map(|binding| (binding.file.clone(), binding.name.clone())),
                        );
                    }
                }
            }
            Some(out)
        });
        match contested {
            Some(set) => set.contains(&(file.to_path_buf(), name.to_string())),
            None => true,
        }
    }

    /// Whether the member read at `lo..hi` in `file` is a `bind` the
    /// language's own library declares: the compiler's row there names a
    /// declaration in a `lib:` file.
    fn is_library_bind(&self, file: &Path, lo: u32, hi: u32) -> bool {
        let inputs = self.inputs_for(file);
        let (Some(positions), Some(ir)) = (inputs.positions.as_ref(), inputs.files.get(file))
        else {
            return false;
        };
        positions
            .lookup(file, ir.swc_start(lo), ir.swc_start(hi), Kind::Member)
            .ok()
            .is_some_and(|row| {
                row.symbol() == Some("bind")
                    && row
                        .decl_file()
                        .is_some_and(|declared| declared.starts_with("lib:"))
            })
    }

    /// The constructions of the class whose span starts at `class` in
    /// `file`, and where its constructor sets `field` from, when the class
    /// is read through its constructions (carrick#2452). A class no file of
    /// the service constructs, and that nothing refused, comes back with no
    /// constructions: its constructor alone is read (carrick#2808).
    fn field_origin(
        &self,
        file: &'a Path,
        class: u32,
        field: &str,
    ) -> Option<(
        &'a super::constructions::ClassOrigin,
        &'a super::constructions::FieldOrigin,
        Vec<super::decided_sites::Placed<'a>>,
    )> {
        let constructed = self.constructed();
        let built = match constructed.built.get(&(file, class)) {
            Some(built) => built.clone(),
            None if constructed.refused.contains(&(file, class)) => return None,
            None => Vec::new(),
        };
        let origin = self.inputs.files.get(file)?.class_origins.get(&class)?;
        let from = origin.fields.get(field)?;
        Some((origin, from, built))
    }

    /// What `field` of the class whose span starts at `class` in `file` may
    /// hold when `invoke` runs it (carrick#2452): each value the constructor
    /// sets it from, a parameter read at every construction as a call's
    /// argument is, and from the construction's own callers where it hands
    /// its own parameter on. `None` when the class is not read through its
    /// constructions: the member is read as itself.
    pub(super) fn field_values<F: Follow<'a>>(
        &self,
        follow: &mut F,
        file: &'a Path,
        class: u32,
        field: &str,
        invoke: Invoke<'a>,
    ) -> Option<Vec<Held<F::Reached>>> {
        let _query = self.enter();
        let (origin, from, built) = self.field_origin(file, class, field)?;
        let reading = (file, class, field.to_string());
        if !self.fields_reading.borrow_mut().insert(reading.clone()) {
            return Some(Vec::new());
        }
        let defaults: Defaults<'a> = (file, origin.defaults.as_slice());
        let mut out = Vec::new();
        let mut unfilled = 0;
        for value in &from.values {
            match value {
                ValueAt::Param {
                    depth: 0,
                    index,
                    keys,
                } => {
                    // No construction in the service (carrick#2808): the
                    // parameter holds its default, as a function nothing
                    // calls does.
                    if built.is_empty() {
                        out.extend(self.passed(follow, None, *index, keys, Some(defaults), invoke));
                    }
                    for placed in &built {
                        let at = Invoke {
                            file: placed.file,
                            call: placed.call,
                            construction: true,
                            bound: 0,
                        };
                        let mut spread = false;
                        for held in self.passed_noting(
                            follow,
                            Some(at),
                            *index,
                            keys,
                            Some(defaults),
                            invoke,
                            &mut spread,
                        ) {
                            match held {
                                Held::Param(out_depth, index, keys) => {
                                    let before = unfilled;
                                    let held = self.callers_pass_noting(
                                        follow,
                                        (placed.file, placed.key, placed.depth),
                                        (out_depth, index, &keys),
                                        invoke,
                                        &mut Vec::new(),
                                        &mut unfilled,
                                        &mut false,
                                    );
                                    note_unfilled(&mut unfilled, before, spread, &held);
                                    out.extend(held);
                                }
                                other => out.push(other),
                            }
                        }
                    }
                }
                // A parameter of a function the constructor is written in.
                ValueAt::Param { .. } => out.push(Held::Stop(Stop::CallerArgMissing)),
                other => out.extend(self.read_value(follow, file, other, invoke, false)),
            }
        }
        unread_where_spread_unfilled(&mut out, unfilled);
        self.fields_reading.borrow_mut().remove(&reading);
        Some(self.settle(out))
    }

    /// Whether every value `call`'s callee may hold is a field whose class
    /// is not read through its constructions: the callee is read as itself,
    /// as a member is.
    pub(super) fn unbound_fields(&self, file: &'a Path, call: &CallIr) -> bool {
        call.callee_values.iter().all(|value| {
            matches!(value, ValueAt::Field { class, field, .. }
                if self.field_origin(file, *class, field).is_none())
        })
    }

    /// What the call `at` hands its callee's parameter `index` at `keys`:
    /// each value it writes there, read where `at` is written, or the
    /// callee's default where it writes nothing (or there is no call, `at`
    /// `None`). Empty when nothing is handed and there is no default.
    /// `defaults` are the callee's parameters' defaults, read in its file
    /// (a function's [`FnIr::param_defaults`], or a constructor's).
    pub(super) fn passed<F: Follow<'a>>(
        &self,
        follow: &mut F,
        at: Option<Invoke<'a>>,
        index: usize,
        keys: &[String],
        defaults: Option<Defaults<'a>>,
        invoke: Invoke<'a>,
    ) -> Vec<Held<F::Reached>> {
        self.passed_noting(follow, at, index, keys, defaults, invoke, &mut false)
    }

    /// [`Self::passed`], setting `through_spread` when the call writes the
    /// keys only through a spread of a parameter
    /// ([`ValueAt::spread_param_at`]).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn passed_noting<F: Follow<'a>>(
        &self,
        follow: &mut F,
        at: Option<Invoke<'a>>,
        index: usize,
        keys: &[String],
        defaults: Option<Defaults<'a>>,
        invoke: Invoke<'a>,
        through_spread: &mut bool,
    ) -> Vec<Held<F::Reached>> {
        let _query = self.enter();
        let mut written: Vec<ValueAt> = Vec::new();
        let mut defaulted = at.is_none();
        if let Some(at) = at {
            // Shifted past `this` for the language's `call` and `apply`
            // (carrick#3504 S4d).
            let args = at.call.passed_values();
            // Bound arguments fill the leading parameters (carrick#3504
            // S4d-b): their text is the decided step's, this walk reads
            // nothing there, and the call's own arguments follow them.
            let own = index.checked_sub(at.bound);
            // A spread (an empty entry) at or before the position moves it.
            let spread = own.is_some_and(|own| args.iter().take(own + 1).any(Vec::is_empty));
            match own.and_then(|own| args.get(own)) {
                _ if spread || own.is_none() => written.push(ValueAt::Unread),
                Some(values) => {
                    for value in values {
                        *through_spread |= value.spread_param_at(keys);
                        match value.at(keys) {
                            Some(values) => written.extend(values),
                            None => defaulted = true,
                        }
                    }
                }
                None => defaulted = true,
            }
        }
        written.dedup();
        let mut out = Vec::new();
        if let Some(at) = at {
            for value in &written {
                out.extend(self.read_value(follow, at.file, value, invoke, true));
            }
        }
        let before_defaults = out.len();
        if defaulted && let Some((file, defaults)) = defaults {
            for (position, path, values) in defaults {
                if *position != index || !keys.starts_with(path) {
                    continue;
                }
                for value in values {
                    for value in value.at(&keys[path.len()..]).unwrap_or_default() {
                        match value {
                            // A default read from another parameter.
                            ValueAt::Param { .. } => out.push(Held::Stop(Stop::CallerArgMissing)),
                            other => {
                                out.extend(self.read_value(follow, file, &other, invoke, false))
                            }
                        }
                    }
                }
            }
        }
        // Nothing handed and no default (`opts.x` where the call passes no
        // `opts`, or one without `x`), or values that read as nothing: the
        // parameter may hold what no caller here states.
        if out.is_empty() || (defaulted && out.len() == before_defaults) {
            self.held_nothing.borrow_mut().insert((
                invoke.file.to_path_buf(),
                invoke.call.site.lo,
                invoke.call.site.hi,
            ));
        }
        self.settle(out)
    }

    /// The parameter, and the keys inside it, that the call `call` runs as
    /// a function (carrick#5288): `fn(path)` runs parameter `fn`,
    /// `deps.go(path)` runs the key `go` of parameter `deps`. `None` where
    /// the callee is no parameter of the body it is written in, or holds
    /// more than one thing.
    pub(super) fn runs_param(
        &self,
        file: &'a Path,
        call: &'a CallIr,
    ) -> Option<(usize, Vec<String>)> {
        if call.callee_values.is_empty() {
            return call.invokes_param.map(|at| (at, Vec::new()));
        }
        let invoke = Invoke {
            file,
            call,
            construction: false,
            bound: 0,
        };
        let mut found: Option<(usize, Vec<String>)> = None;
        for value in &call.callee_values {
            for held in self.read_value(&mut Which, file, value, invoke, false) {
                let Held::Param(0, at, keys) = held else {
                    return None;
                };
                if found.as_ref().is_some_and(|f| *f != (at, keys.clone())) {
                    return None;
                }
                found = Some((at, keys));
            }
        }
        found
    }

    /// What the call `caller` of the runner `runner` hands its parameter
    /// `at` (position and keys), measured against `function`, the function
    /// a value hop runs through that parameter (carrick#5288). The value
    /// reader's own read of the argument ([`Self::passed`]): a member read,
    /// an object key and a parameter passed on are all read as the
    /// discovery walk reads them.
    pub(super) fn hands(
        &self,
        caller: Invoke<'a>,
        runner: (&Path, &str),
        at: (usize, &[String]),
        function: (&Path, &str),
    ) -> Handing {
        let held = self.passed(
            &mut Which,
            Some(caller),
            at.0,
            at.1,
            defaults_of(self.function(runner.0, runner.1)),
            caller,
        );
        let mut reached = false;
        for value in &held {
            if let Held::Reached(Some((file, key))) = value
                && file == function.0
                && key == function.1
            {
                reached = true;
            }
        }
        if reached {
            return Handing::Hands;
        }
        if let Some((at, keys)) = held.iter().find_map(|value| match value {
            Held::Param(0, at, keys) => Some((*at, keys.clone())),
            _ => None,
        }) {
            return Handing::PassesOn(at, keys);
        }
        if !held.is_empty()
            && held
                .iter()
                .all(|value| matches!(value, Held::Reached(_) | Held::Callback))
        {
            return Handing::Other;
        }
        Handing::Unread
    }

    /// The values the parameter `param` (how many functions out of the body
    /// `at`, its position and keys) holds, read at every caller of the
    /// definition that body is in, and from theirs where a caller passes a
    /// parameter of its own. `passing` holds the definitions on the way: a
    /// cycle that passes the parameter on unchanged adds nothing (the
    /// decision record's soundness rule 7).
    pub(super) fn callers_pass<F: Follow<'a>>(
        &self,
        follow: &mut F,
        at: (&'a Path, Option<&'a str>, u8),
        param: (u8, usize, &[String]),
        invoke: Invoke<'a>,
        passing: &mut Vec<(PathBuf, String)>,
    ) -> Vec<Held<F::Reached>> {
        self.callers_pass_noting(follow, at, param, invoke, passing, &mut 0, &mut false)
    }

    /// [`Self::callers_pass`], counting in `unfilled` the callers' writes
    /// read through a spread of a parameter whose own callers held nothing
    /// ([`unread_where_spread_unfilled`]), for the caller that sees every
    /// value the key may hold to decide. `handed` is set where a definition
    /// on the way has no caller and holds nothing there, but is handed on
    /// as a value to a function of the service
    /// ([`super::decided_sites::Calls::handed_inward`], carrick#4025): the
    /// call that runs it may write the parameter.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn callers_pass_noting<F: Follow<'a>>(
        &self,
        follow: &mut F,
        at: (&'a Path, Option<&'a str>, u8),
        param: (u8, usize, &[String]),
        invoke: Invoke<'a>,
        passing: &mut Vec<(PathBuf, String)>,
        unfilled: &mut usize,
        handed: &mut bool,
    ) -> Vec<Held<F::Reached>> {
        let _query = self.enter();
        let (file, key, depth) = at;
        let (out, index, keys) = param;
        // A parameter of a function written in the body: what runs it
        // fills it.
        if out < depth {
            return vec![Held::Callback];
        }
        // A parameter of a body that is no definition (module level), or
        // of one further out than the definition.
        let Some(key) = key.filter(|_| out == depth) else {
            return vec![Held::Stop(Stop::NoCallerNotExported)];
        };
        let id = (file.to_path_buf(), key.to_string());
        if passing.contains(&id) {
            return Vec::new();
        }
        passing.push(id);
        let callee = defaults_of(self.function(file, key));
        let callers: Vec<_> = self.callers().callers_of(file, key).to_vec();
        let mut values = Vec::new();
        if callers.is_empty() {
            // Nothing calls it: what it holds is its default, if any.
            let defaulted = self.passed(follow, None, index, keys, callee, invoke);
            *handed |= defaulted.is_empty() && self.callers().handed_inward(file, key);
            values.extend(defaulted);
        }
        for caller in callers {
            let at = Invoke {
                file: caller.file,
                call: caller.call,
                construction: false,
                bound: 0,
            };
            let mut spread = false;
            let passed =
                self.passed_noting(follow, Some(at), index, keys, callee, invoke, &mut spread);
            for value in passed {
                match value {
                    Held::Param(out, index, keys) => {
                        let before = *unfilled;
                        let held = self.callers_pass_noting(
                            follow,
                            (caller.file, caller.key, caller.depth),
                            (out, index, &keys),
                            invoke,
                            passing,
                            unfilled,
                            handed,
                        );
                        note_unfilled(unfilled, before, spread, &held);
                        values.extend(held);
                    }
                    other => values.push(other),
                }
            }
        }
        passing.pop();
        self.settle(values)
    }

    /// The compiler row of the kind `kind` at `lo..hi` (discovery numbering)
    /// in `file`.
    fn row_at(
        &self,
        file: &Path,
        lo: u32,
        hi: u32,
        kind: Kind,
    ) -> Result<&'a Row, guards::HoleReason> {
        let inputs = self.inputs_for(file);
        let ir = inputs
            .files
            .get(file)
            .ok_or(guards::HoleReason::RowsMissing)?;
        inputs
            .positions
            .as_ref()
            .ok_or(guards::HoleReason::RowsMissing)?
            .lookup(file, ir.swc_start(lo), ir.swc_start(hi), kind)
    }

    /// The module binding `row` names, when its declaration is one a file
    /// of the run declares at module scope: the file as the inputs key it,
    /// the declaration's line and its name.
    pub(super) fn declared_binding(&self, row: &Row) -> Option<(&'a Path, u32, String)> {
        let (path, ir, line, symbol) = self.declaration_of(row)?;
        ir.module_bindings
            .contains_key(&(line, symbol.clone()))
            .then_some((path, line, symbol))
    }

    /// The parameter `row` names, when its declaration is one a file of the
    /// run declares ([`FileIr::param_bindings`], carrick#3504 B10-1b): the
    /// declaration as [`Self::declared_binding`] names one, and its entry.
    pub(super) fn declared_param(
        &self,
        row: &Row,
    ) -> Option<((&'a Path, u32, String), &'a ParamAt)> {
        let (path, ir, line, symbol) = self.declaration_of(row)?;
        let param = ir.param_bindings.get(&(line, symbol.clone()))?;
        Some(((path, line, symbol), param))
    }

    /// The file of the run that declares what `row` names (as the inputs
    /// key it), with what was read of it, the declaration's line and its
    /// name; `None` for a declaration outside the repo or the run.
    fn declaration_of(&self, row: &Row) -> Option<(&'a Path, &'a FileIr, u32, String)> {
        if !super::discovery::in_repo(row) {
            return None;
        }
        let (decl_file, line, symbol) = (row.decl_file()?, row.decl_line()?, row.symbol()?);
        let declaring = self.inputs.positions.as_ref()?.path_of(decl_file);
        let (path, ir) = self
            .inputs_for(&declaring)
            .files
            .get_key_value(&declaring)?;
        Some((path.as_path(), ir, line, symbol.to_string()))
    }

    /// Which writes of the function's own `let` `symbol`, declared on `line`
    /// of `file`, reach the read of it starting at `read_lo`, and under
    /// which `if` tests ([`flow::reaching`], carrick#3679 S8): one way per
    /// path. `None` where the flow refused the local, the census disagrees
    /// with it, no path reaches the read, or more than [`MAX_VALUES`] ways
    /// do: the reader then keeps the initialiser and every write.
    pub(super) fn written_at(
        &self,
        file: &Path,
        (line, symbol): (u32, &str),
        read_lo: u32,
    ) -> Option<&'a [flow::WayAt]> {
        self.inputs_for(file)
            .files
            .get(file)?
            .module_bindings
            .get(&(line, symbol.to_string()))?
            .reads
            .get(&read_lo)
            .map(Vec::as_slice)
    }

    /// Every value the module binding `symbol`, declared on `line` of `file`,
    /// may hold when `invoke` runs it (carrick#3504 S1, soundness rule 1):
    /// its initialiser and each value an assignment writes, a write of the
    /// writing function's parameter read at that function's callers. A
    /// write the census cannot place, and a parameter no caller fills, add
    /// one value nothing reads, so no consumer agrees on the rest alone.
    /// `None` where `file` declares no such binding.
    pub(super) fn binding_values<F: Follow<'a>>(
        &self,
        follow: &mut F,
        file: &'a Path,
        line: u32,
        symbol: &str,
        invoke: Invoke<'a>,
    ) -> Option<Vec<Held<F::Reached>>> {
        let _query = self.enter();
        let ir = self.inputs_for(file).files.get(file)?;
        let binding = ir
            .module_bindings
            .get(&(line, symbol.to_string()))
            .filter(|binding| binding.values_read() || binding.destructured)?;
        // A nested function's local that holds a parameter of an enclosing
        // function is not read here: that function's callers decide it, as
        // the walk's `lifted` reads it (one function nearer each hop). Only
        // the function's own parameters (depth 0) are `callback_parameter`.
        if binding.declared == Declared::Nested {
            let enclosing =
                |value: &ValueAt| matches!(value, ValueAt::Param { depth, .. } if *depth >= 1);
            let written = binding.writes.iter().filter_map(|at| placed_write(ir, *at));
            if binding.init.iter().any(enclosing)
                || written
                    .into_iter()
                    .any(|(_, write)| write.values.iter().any(enclosing))
            {
                return None;
            }
        }
        let reading = (file.to_path_buf(), line, symbol.to_string());
        if !self.bindings_reading.borrow_mut().insert(reading.clone()) {
            // The read came back to the binding it is in the middle of.
            return Some(vec![Held::Stop(Stop::Recursion)]);
        }
        let mut out = Vec::new();
        // A write no reader states: the binding may hold anything besides
        // the values below.
        if binding.unplaceable {
            out.push(Held::Stop(Stop::Reassigned));
        }
        // A value written in the body of the function `key` of `file`: a
        // parameter of it is what its callers pass there.
        let mut written = |out: &mut Vec<Held<F::Reached>>,
                           value: &ValueAt,
                           key: Option<&'a str>| match (value, key) {
            (
                ValueAt::Param {
                    depth: 0,
                    index,
                    keys,
                },
                Some(key),
            ) => {
                let filled = self.callers_pass(
                    follow,
                    (file, Some(key), 0),
                    (0, *index, keys),
                    invoke,
                    &mut Vec::new(),
                );
                // A parameter no caller fills.
                if filled.is_empty() {
                    out.push(Held::Stop(Stop::NameNeverBound));
                }
                out.extend(filled);
            }
            (ValueAt::Param { .. }, _) => out.push(Held::Stop(Stop::CallerArgMissing)),
            (other, _) => out.extend(self.read_value(follow, file, other, invoke, false)),
        };
        for value in &binding.init {
            // A parameter in a nested function's own local is that
            // function's: no caller index keys it, what runs it fills it.
            if binding.declared == Declared::Nested && matches!(value, ValueAt::Param { .. }) {
                out.push(Held::Stop(Stop::CallbackParameter));
                continue;
            }
            written(&mut out, value, binding.declared.function());
        }
        for at in &binding.writes {
            let Some((key, write)) = placed_write(ir, *at) else {
                out.push(Held::Stop(Stop::Reassigned));
                continue;
            };
            for value in &write.values {
                written(&mut out, value, key);
            }
        }
        self.bindings_reading.borrow_mut().remove(&reading);
        let out = self.settle(out);
        // A destructured key is read only where it names definitions: any
        // other answer is what the rows said of it before.
        if binding.destructured
            && !(out.iter().all(|held| matches!(held, Held::Reached(_))) && !out.is_empty())
        {
            return None;
        }
        Some(out)
    }
}

/// The parameter of `function` a write hands a binding whole, when `values`
/// (what the write's value may hold) is that one parameter: as the
/// function's body reads it, by its own name (`next` in `set(next) { app =
/// next; }`). `None` for a parameter that binds no single name (a
/// destructuring or a rest).
pub(super) fn written_param(function: &FnIr, values: &[ValueAt]) -> Option<Vec<Piece>> {
    let [
        ValueAt::Param {
            depth: 0,
            index,
            keys,
        },
    ] = values
    else {
        return None;
    };
    if !keys.is_empty() {
        return None;
    }
    let name = &function.params.get(*index)?.as_ref()?.key.0;
    Some(vec![Piece::Param(*index, name.clone())])
}

/// The plain assignment starting at `at`, written directly in a definition
/// of `ir` (with its key) or at module level (`None`). `None` for one
/// written inside a function written in a body: what runs that function
/// decides when it writes (an S1 gap; the binding holds nothing readable).
pub(super) fn placed_write(ir: &FileIr, at: u32) -> Option<(Option<&str>, &BindingWrite)> {
    fn find(body: &FnIr, at: u32) -> Option<&BindingWrite> {
        body.binding_writes.iter().find(|write| write.at == at)
    }
    let mut keys: Vec<&String> = ir.functions.keys().collect();
    keys.sort();
    keys.into_iter()
        .find_map(|key| find(&ir.functions[key], at).map(|write| (Some(key.as_str()), write)))
        .or_else(|| find(&ir.module_level, at).map(|write| (None, write)))
}

#[cfg(test)]
mod tests {
    //! The resolver's API on the forms discovery's value walk followed
    //! before the lift (carrick#3504 S0), read with a follower that names
    //! each end, so later steps have a harness. Fixtures:
    //! `discovery-default-function`, `discovery-factory-function` and
    //! `resolve-values` (its README is the answer key).

    use super::super::fixture_walk::walked;
    use super::*;

    /// What the test follower makes of an end.
    #[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord)]
    enum End {
        /// The follower's default, which [`Follow::Reached`] asks for; the
        /// resolver says why it read nothing with [`Held::Stop`] instead.
        #[default]
        Nothing,
        /// An in-repo definition, by its key.
        Definition(String),
        /// A function written in place, by its line.
        Written(u32),
    }

    /// Names each end; knows no labels.
    struct Ends;

    impl<'a> Follow<'a> for Ends {
        type Reached = End;

        fn export(&mut self, _: &'a Path, _: u32, _: u32, _: Kind, _: Invoke<'a>) -> Option<End> {
            None
        }

        fn definition(&mut self, _: PathBuf, key: String, _: Invoke<'a>) -> End {
            End::Definition(key)
        }

        fn written(
            &mut self,
            _: &'a Path,
            function: &'a FnIr,
            _: Invoke<'a>,
            _: Option<Maker<'a>>,
        ) -> End {
            End::Written(function.site.as_ref().map_or(0, |site| site.line))
        }
    }

    /// One value, as a test compares it.
    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
    enum Got {
        Param(u8, usize, Vec<String>),
        Callback,
        End(End),
        Stop(Stop),
    }

    fn got(held: Vec<Held<End>>) -> Vec<Got> {
        let mut out: Vec<Got> = held
            .into_iter()
            .map(|held| match held {
                Held::Param(depth, index, keys) => Got::Param(depth, index, keys),
                Held::Callback => Got::Callback,
                Held::Reached(end) => Got::End(end),
                Held::Stop(reason) => Got::Stop(reason),
            })
            .collect();
        out.sort();
        out
    }

    /// The call at `line` of the file whose path ends with `file` whose
    /// callee is a value (with `keyed`, one whose callee is only a key of an
    /// object, [`CallIr::callee_key`]), with the definition it is written in
    /// and how many functions inside it.
    fn call_at<'a>(
        inputs: &'a RequestSummaryInputs,
        file: &str,
        line: u32,
        keyed: bool,
    ) -> (&'a Path, Option<&'a str>, u8, &'a CallIr) {
        fn find(body: &FnIr, depth: u8, line: u32, keyed: bool) -> Option<(u8, &CallIr)> {
            body.read_calls()
                .map(|(call, _)| call)
                .find(|call| {
                    call.site.line == line
                        && if keyed {
                            call.callee_values.is_empty() && call.callee_key.is_some()
                        } else {
                            !call.callee_values.is_empty()
                        }
                })
                .map(|call| (depth, call))
                .or_else(|| {
                    body.nested
                        .iter()
                        .chain(&body.detached)
                        .find_map(|inner| find(inner, depth + 1, line, keyed))
                })
        }
        let (path, ir) = inputs
            .files
            .iter()
            .find(|(path, _)| path.ends_with(file))
            .unwrap_or_else(|| panic!("{file} is read"));
        ir.functions
            .iter()
            .find_map(|(key, body)| {
                find(body, 0, line, keyed).map(|(depth, call)| (Some(key.as_str()), depth, call))
            })
            .or_else(|| {
                find(&ir.module_level, 0, line, keyed).map(|(depth, call)| (None, depth, call))
            })
            .map(|(key, depth, call)| (path.as_path(), key, depth, call))
            .unwrap_or_else(|| panic!("a call whose callee is a value at {file}:{line}"))
    }

    /// Every value the callee of the call at `file:line` holds: each callee
    /// value read, and each parameter among them read at every caller, as
    /// discovery's walk settles a call's open values.
    fn callee<'a>(
        resolver: &Resolver<'a>,
        inputs: &'a RequestSummaryInputs,
        file: &str,
        line: u32,
    ) -> Vec<Got> {
        let (path, key, depth, call) = call_at(inputs, file, line, false);
        let invoke = Invoke {
            file: path,
            call,
            construction: false,
            bound: 0,
        };
        let mut out = Vec::new();
        for value in &call.callee_values {
            for held in resolver.read_value(&mut Ends, path, value, invoke, false) {
                match held {
                    Held::Param(out_depth, index, keys) => out.extend(resolver.callers_pass(
                        &mut Ends,
                        (path, key, depth),
                        (out_depth, index, &keys),
                        invoke,
                        &mut Vec::new(),
                    )),
                    other => out.push(other),
                }
            }
        }
        got(out)
    }

    /// What the key the callee of the call at `file:line` reads holds, as
    /// discovery reads a callee that is only a key of an object
    /// ([`Resolver::key_values`]); `None` where the object is not read.
    fn key_callee<'a>(
        resolver: &Resolver<'a>,
        inputs: &'a RequestSummaryInputs,
        file: &str,
        line: u32,
    ) -> Option<Vec<Got>> {
        let (path, _, _, call) = call_at(inputs, file, line, true);
        let invoke = Invoke {
            file: path,
            call,
            construction: false,
            bound: 0,
        };
        let key = call.callee_key.as_ref()?;
        resolver.key_values(&mut Ends, path, key, invoke).map(got)
    }

    fn written(line: u32) -> Got {
        Got::End(End::Written(line))
    }

    fn definition(key: &str) -> Got {
        Got::End(End::Definition(key.to_string()))
    }

    /// A parameter holds what each caller passes there, or its default
    /// where a caller passes nothing (positional, destructured, a
    /// constructor parameter a field is set from). A function a caller
    /// passes from a local it wrote is a callback. A name whose row names
    /// no in-repo definition (the global `fetch`) is nothing this follower
    /// can read: discovery's follower reads it as a labelled export.
    #[test]
    fn a_parameter_holds_each_callers_argument_or_its_default() {
        let Some(on) = walked(
            "discovery-default-function",
            "services/web",
            "web",
            &[],
            true,
        ) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        let read = |file: &str, line: u32| callee(&resolver, &on.inputs, file, line);
        assert_eq!(read("arrow.ts", 7), [written(5)], "positional default");
        assert_eq!(
            read("destructured.ts", 7),
            [written(5)],
            "destructured key's default"
        );
        assert_eq!(
            read("ctor.ts", 10),
            [written(6)],
            "field set from a constructor default"
        );
        assert_eq!(
            read("several.ts", 4),
            [Got::Callback, written(3)],
            "one caller passes nothing, the other its own function"
        );
        assert_eq!(
            read("control.ts", 4),
            [Got::Stop(Stop::UnreadExpression)],
            "the global itself"
        );
        // Five queries above opened from outside the resolver; each reads at
        // least the callee value itself.
        let census = resolver.census();
        assert!(census.queries >= 5, "{census:?}");
        assert!(census.max_query_steps >= 1, "{census:?}");
        assert!(census.steps >= census.max_query_steps, "{census:?}");
    }

    /// What an in-repo factory returns is read through its call, and
    /// `f.bind(x)` is `f`: here the bound function is a factory parameter's
    /// key, so it is read at the factory's caller.
    #[test]
    fn a_factory_return_and_a_bound_function_are_read_through() {
        let Some(on) = walked(
            "discovery-factory-function",
            "services/web",
            "web",
            &[],
            true,
        ) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        let read = |file: &str, line: u32| callee(&resolver, &on.inputs, file, line);
        assert_eq!(
            read("items.ts", 5),
            [written(9)],
            "the factory's returned function"
        );
        assert_eq!(
            read("plain.ts", 10),
            [written(2)],
            "a factory that sends nothing"
        );
        assert_eq!(
            read("bound.ts", 10),
            [definition("stub")],
            "`options.fetch.bind(options)`"
        );
    }

    /// `discovery-factory-objects` (carrick#3670), its README the answer
    /// key: the callee `deps.get` of each `run*With`, read at its callers.
    fn factory_objects() -> Option<super::super::fixture_walk::Walked> {
        walked(
            "discovery-factory-objects",
            "services/web",
            "web",
            &[],
            true,
        )
    }

    /// A key of a caller's argument that is a factory call, or of a
    /// parameter's default that is one, is the key of the object the
    /// factory returns (shapes b, d).
    #[test]
    fn a_key_of_a_factory_call_argument_reads_the_object_it_returns() {
        let Some(on) = factory_objects() else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        let read = |file: &str, line: u32| callee(&resolver, &on.inputs, file, line);
        assert_eq!(read("b-literal.ts", 7), [definition("loadB")], "argument");
        assert_eq!(read("d-default.ts", 10), [definition("loadD")], "default");
    }

    /// A module `let` a caching factory writes once and returns holds the
    /// object written to it, read once (shape a, ruling R5).
    #[test]
    fn a_cached_module_binding_reads_the_object_written_to_it() {
        let Some(on) = factory_objects() else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        let read = |file: &str, line: u32| callee(&resolver, &on.inputs, file, line);
        assert_eq!(read("a-cache.ts", 10), [definition("loadA")]);
        assert_eq!(
            key_callee(&resolver, &on.inputs, "f-direct.ts", 11),
            Some(vec![definition("loadF")]),
            "the factory call held in a local (shape f)"
        );
    }

    /// K3 (koa-style mounts): a callee bound by destructuring the awaited
    /// result of a registry thunk (`const { default: init } = await
    /// services[name]()`, each thunk `() => import("./m")`) is the default
    /// export of each module the registry can return, one value per thunk.
    #[test]
    fn a_default_export_reached_through_a_lazy_registry_is_the_callee() {
        let Some(on) = walked("receiver-lazy-registry", ".", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        let (path, ir) = on
            .inputs
            .files
            .iter()
            .find(|(path, _)| path.ends_with("main.ts"))
            .expect("main.ts is read");
        // `init(app)`, the call a module-scope binding is the callee of.
        let call = ir
            .module_level
            .read_calls()
            .map(|(call, _)| call)
            .find(|call| call.site.line == 11)
            .expect("the call of init");
        let invoke = Invoke {
            file: path,
            call,
            construction: false,
            bound: 0,
        };
        let row = resolver
            .row_at(path, call.site.lo, call.site.hi, Kind::Call)
            .expect("a row for the call");
        let (file, line, symbol) = resolver
            .declared_binding(row)
            .expect("init is a module binding");
        let held = resolver
            .binding_values(&mut Ends, file, line, &symbol, invoke)
            .expect("the binding is read");
        assert_eq!(
            got(held),
            [definition("init"), definition("init")],
            "one value per thunk's module"
        );
    }

    /// A factory that returns a module `const` object returns the object the
    /// binding holds (shape c, ruling R5).
    #[test]
    fn a_factory_returning_a_module_object_is_read() {
        let Some(on) = factory_objects() else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            callee(&resolver, &on.inputs, "c-const.ts", 8),
            [definition("loadC")]
        );
    }

    /// A function written in the object a caching factory stores is entered
    /// as a function the factory writes (shape e).
    #[test]
    fn a_function_written_in_a_cached_object_is_entered() {
        let Some(on) = factory_objects() else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            callee(&resolver, &on.inputs, "e-arrow.ts", 10),
            [written(6)]
        );
    }

    /// A function a caller writes in the object it passes is a callback,
    /// as before (shape i); an object literal and a factory returning a
    /// function read as before (g, j).
    #[test]
    fn a_function_written_at_a_caller_stays_injected() {
        let Some(on) = factory_objects() else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        let read = |file: &str, line: u32| callee(&resolver, &on.inputs, file, line);
        assert_eq!(read("i-passed-arrow.ts", 4), [Got::Callback]);
        assert_eq!(read("g-passed.ts", 4), [definition("loadG")]);
        assert_eq!(read("j-fn.ts", 6), [definition("loadJ")]);
    }

    /// A module object the module hands to a call may be changed by the
    /// callee: it is not read (shape h, carrick#3504 S5a's rule).
    #[test]
    fn a_module_object_handed_to_a_call_stays_unread() {
        let Some(on) = factory_objects() else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            callee(&resolver, &on.inputs, "h-passed-const.ts", 5),
            [Got::Stop(Stop::UnreadExpression)]
        );
    }

    /// A closed object a factory returns without the key holds nothing
    /// there.
    #[test]
    fn a_closed_object_without_the_key_reads_nothing() {
        let Some(on) = factory_objects() else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            callee(&resolver, &on.inputs, "k-closed.ts", 7),
            [Got::Stop(Stop::ValueNeverBound)]
        );
    }

    /// A function that passes its own parameter to itself unchanged adds no
    /// value (the decision record's soundness rule 7, pass-through half). A
    /// spread at or before the position makes the caller's value unread
    /// (rule 5). A function nothing calls holds its default.
    #[test]
    fn a_pass_through_cycle_adds_nothing_and_a_spread_is_unread() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        let read = |file: &str, line: u32| callee(&resolver, &on.inputs, file, line);
        assert_eq!(read("cycle.ts", 12), [definition("sendItems")]);
        assert_eq!(
            read("spread.ts", 8),
            [definition("sendGo"), Got::Stop(Stop::UnreadExpression)]
        );
        assert_eq!(read("spread.ts", 20), [definition("sendGo")]);
    }

    /// `a && b` is `b` or a falsy `a`: only `b` is read, and `a` adds no
    /// alternative.
    #[test]
    fn a_short_circuit_and_holds_its_right_side() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            callee(&resolver, &on.inputs, "short_circuit.ts", 6),
            [definition("sendOne")]
        );
    }

    /// The census of the module binding `s` in `source`: how many plain
    /// assignments it places, and whether another write makes it
    /// unplaceable.
    fn census_of(source: &str) -> (usize, bool) {
        let (census, key) = census_over(source, "s");
        let placed = census.writes.get(&key).map_or(0, Vec::len);
        (placed, census.is_unplaceable(&key))
    }

    /// The write census over `source`, with the key of the first binding
    /// named `name` (outermost declared first, as the parser resolves it).
    fn census_over(source: &str, name: &str) -> (WriteCensus, BindingKey) {
        let cm: swc_common::sync::Lrc<swc_common::SourceMap> = Default::default();
        let handler = swc_common::errors::Handler::with_tty_emitter(
            swc_common::errors::ColorConfig::Never,
            false,
            false,
            Some(cm.clone()),
        );
        let module = crate::parser::parse_source(
            Path::new("a.ts"),
            swc_common::FileName::Anon,
            source.to_string(),
            &cm,
            &handler,
            None,
        )
        .unwrap();
        let mut census = WriteCensus::default();
        module.visit_with(&mut census);
        // The binding the module's own (first) declaration of `name` makes
        // is the one with the lowest syntax context among those declared.
        let key = census
            .declared
            .keys()
            .filter(|(declared, _)| declared == name)
            .min_by_key(|(_, ctxt)| ctxt.as_u32())
            .cloned()
            .unwrap_or_else(|| panic!("`{name}` is declared"));
        (census, key)
    }

    /// A text append is placed for the census check alone: every other reader
    /// sees the binding as unplaceable (carrick#3679 S8, the `+=` ruling).
    #[test]
    fn an_append_is_unplaced_for_every_reader_but_the_census_check() {
        let (census, key) = census_over("let u = \"/a\"; if (f) u = \"/b\"; u += \"?x=1\";", "u");
        let placed = census.placed_writes();
        assert!(placed.of(&key).is_none());
        assert!(census.is_unplaceable(&key));
        let writes = census.writes.get(&key).unwrap();
        let appends = census.appends.get(&key).unwrap();
        assert_eq!(writes.len(), 1);
        assert_eq!(appends.len(), 1);
        assert_eq!(
            placed.of_written(&key),
            Some(writes.iter().chain(appends).copied().collect())
        );
        // A right side that is not literal text stays unplaceable for all.
        let (census, key) = census_over("let u = \"/a\"; u += suffix;", "u");
        assert!(census.placed_writes().of_written(&key).is_none());
    }

    /// Whether the module keeps the object `name` holds through its entries
    /// (the census's escape rule, carrick#3504 S2), and whether anything
    /// assigns the name again.
    fn kept_of(source: &str, name: &str) -> (bool, bool) {
        let (census, key) = census_over(source, name);
        let assigned = census.writes.contains_key(&key) || census.is_unplaceable(&key);
        (assigned, census.entries_kept(&key, false))
    }

    /// carrick#3670 (ruling R5): a module binding holds the objects placed in
    /// it when, besides member reads, it is only written in place, tested or
    /// returned. Handing it to a call, aliasing it, writing through it, or a
    /// write no reader places, refuses it.
    #[test]
    fn a_binding_written_tested_and_returned_holds_its_objects() {
        let held = |source: &str| {
            let (census, key) = census_over(source, "c");
            census.object_held(&key)
        };
        for source in [
            "let c; function m() { if (c) return c; c = { get: f }; return c; }",
            "let c; function m() { if (!c) { c = { get: f }; } return c; }",
            "let c; function m() { while (!c) c = { get: f }; return (c); }",
            "const c = { get: f }; function m() { return c; }",
            "const c = { get: f }; function m() { return c && c.get(); }",
            "let c; function m() { if (c ?? d) {} c = { get: f }; return c.get(); }",
        ] {
            assert!(held(source), "{source}");
        }
        for source in [
            "const c = { get: f }; function m() { g(c); return c; }",
            "const c = { get: f }; function m() { return c ?? d; }",
            "const c = { get: f }; const d = c;",
            "const c = { get: f }; function m() { return c ? c : d; }",
            "let c; function m() { c = { get: f }; c.get = g; return c; }",
            "let c; function m() { c += 1; return c; }",
            "const c = { get: f }; export { c };",
            "const c = { get: f }; const m = () => c;",
        ] {
            assert!(!held(source), "{source}");
        }
    }

    /// carrick#3504 S2, the name fold's escape census moved onto the write
    /// census (carrick#3479's cases): a `let` is read only where nothing
    /// assigns it again, in any form; an object's entries only where every
    /// use reads one. The census is keyed by binding: an inner scope that
    /// declares the name again blocks nothing.
    #[test]
    fn a_binding_keeps_its_entries_only_where_nothing_changes_them() {
        assert_eq!(kept_of("let P = 'a'; f(P);", "P"), (false, false));
        for source in [
            "let P = 'a'; P = 'b';",
            "let P = 'a'; P += 'b';",
            "let P = 'a'; P++;",
            "let P = 'a'; [P] = ['b'];",
            "let P = 'a'; ({ P } = { P: 'b' });",
            "let P = 'a'; for (P of ['b']) {}",
        ] {
            assert!(kept_of(source, "P").0, "{source}");
        }
        assert_eq!(
            kept_of("const R = { a: 'x' }; const u = R.a, v = R['a'];", "R"),
            (false, true)
        );
        // Nested writes and mutating calls change an entry too.
        for source in [
            "const R = { a: { b: 'x' } }; R.a.b = 'y';",
            "const R = { a: { b: 1 } }; R.a.b++;",
            "const R = { a: { b: 'x' } }; delete R.a.b;",
            "const R = { a: ['x'] }; R.a.push('y');",
            "const R = ['x']; R.splice(0, 1);",
            "const R = ['x']; R.reverse();",
            "const R = { a: 'x' }; R.a = 'y';",
            "const R = { a: 'x' }; delete R.a;",
            "const R = { a: 'x' }; f(R);",
            "const R = { a: 'x' }; export { R };",
            "const R = { a: 'x' }; g({ R });",
            "const R = { a: 'x' }; eval('1');",
        ] {
            assert!(!kept_of(source, "R").1, "{source}");
        }
        // An entry passed on is a string leaf to the text reader: still
        // read-only.
        assert!(kept_of("const R = { a: 'x' }; f(R.a); g(R['a']);", "R").1);
        // An inner `R` that is written or escapes is another binding.
        assert!(
            kept_of(
                "const R = { a: 'x' }; const u = R.a; \
                 function f() { const R = { a: 'y' }; R.a = 'z'; g(R); }",
                "R"
            )
            .1
        );
        // An exported declaration is never kept.
        let (census, key) = census_over("export const R = { a: 'x' };", "R");
        assert!(!census.entries_kept(&key, true));
    }

    /// carrick#3504 S1 (soundness rule 1): the census places each plain
    /// assignment of a binding, anywhere in the module, and marks every
    /// other form of write, so the binding is never read as its initialiser
    /// alone. A write of a property, or of a name an inner scope declares
    /// again, is no write of the binding.
    #[test]
    fn the_write_census_places_plain_writes_and_marks_every_other_write() {
        assert_eq!(census_of("let s = a;"), (0, false));
        assert_eq!(census_of("let s = a; s = b;"), (1, false));
        assert_eq!(census_of("let s = a; s ??= b; s ||= c;"), (2, false));
        // A plain key of a destructuring assignment is a placed write.
        assert_eq!(census_of("let s = a; ({ s } = o);"), (1, false));
        assert_eq!(census_of("let s = a; ({ k: s, j } = o);"), (1, false));
        assert_eq!(
            census_of("let s = a; function f() { s = b; } const g = () => { s = c; };"),
            (2, false)
        );
        assert_eq!(census_of("let s = a; s.x = b;"), (0, false));
        assert_eq!(census_of("let s = a; function f(s) { s = b; }"), (0, false));
        for source in [
            "let s = a; s &&= b;",
            "let s = a; s += b;",
            "let s = a; s++;",
            "let s = a; [s] = [b];",
            "let s = a; ({ s = 'x' } = o);",
            "let s = a; ({ ...s } = o);",
            "let s = a; ({ k: { s } } = o);",
            "let s = a; for (s of list) {}",
            "let s = a; (s) = b;",
            "let s = a; s! = b;",
            "let s = a; (s as any) = b;",
            "var s = a; var s = b;",
            "let s = a; eval('s = b');",
        ] {
            assert!(census_of(source).1, "{source}");
        }
    }

    /// carrick#3504 S1b: a setter that writes its own parameter to a module
    /// binding (`set(next) { app = next; }`) hands the binding that
    /// parameter, named as the setter's body names it (`next`), not by the
    /// binding's name (`app`).
    #[test]
    fn a_setter_write_names_the_setter_parameter() {
        let Some(on) = walked("receiver-let-routes", ".", "web", &[], false) else {
            return;
        };
        let ir = &on.inputs.files[&on.path("src/s-let.ts")];
        let binding = &ir.module_bindings[&(2, "app".to_string())];
        let [start] = binding.writes.as_slice() else {
            panic!("one write: {:?}", binding.writes);
        };
        let (Some(key), write) = placed_write(ir, *start).expect("the write is placed") else {
            panic!("the write is in a function");
        };
        assert_eq!(
            written_param(&ir.functions[key], &write.values),
            Some(vec![Piece::Param(0, "next".to_string())])
        );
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

    /// carrick#3559 slice B: a module name a scope below declares again is
    /// still the module's at a use that names no such declaration. A dropped
    /// import reads as declared (before: nothing); a dropped `const`, published
    /// or not, reads as declared before and after.
    #[test]
    fn a_dropped_module_name_reads_as_declared_at_a_use_of_the_module_binding() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (name, source) in [
            (
                "src/lib.ts",
                "export const api = { get(p: string) { return p; } };\n",
            ),
            (
                "src/use.ts",
                "import { api } from './lib';\n\
                 export const web = { get(p: string) { return p; } };\n\
                 const mine = { get(p: string) { return p; } };\n\
                 export function a() { return api.get('/a'); }\n\
                 export function b() { return web.get('/b'); }\n\
                 export function c() { return mine.get('/c'); }\n\
                 export function d(api: string, web: string, mine: string) { return [api, web, mine]; }\n",
            ),
        ] {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
            std::fs::write(&path, source).expect("write source");
        }
        let inputs = crate::engine::discover_request_inputs(dir.path());
        let (_, ir) = inputs
            .files
            .iter()
            .find(|(path, _)| path.ends_with("src/use.ts"))
            .expect("the file is read");
        for (function, callee) in [("a", "api.get"), ("b", "web.get"), ("c", "mine.get")] {
            let call = ir.functions[function]
                .read_calls()
                .map(|(call, _)| call)
                .find(|call| call.callee_text == callee)
                .unwrap_or_else(|| panic!("a call of `{callee}`"));
            let [value] = call
                .instance
                .receiver
                .clone()
                .try_into()
                .expect("one value");
            assert!(
                matches!(
                    value,
                    ValueAt::Read {
                        holds: Holds::Declared,
                        ..
                    }
                ),
                "{callee}: {value:?}"
            );
        }
    }

    /// carrick#3504 S3a: the receiver trace reads the value resolver's one
    /// lowering. A maker call and a maker's `new` carry the instance they
    /// build (`made`), as does a name the scope holds one in; a field of the
    /// class is a `Field` even where no constructor parameter sets it (and
    /// discovery still reads it as the member it is); a call of a member
    /// that builds nothing is `Returned` with its member; `await` is read
    /// through; and a local declared once reads as its initialiser.
    #[test]
    fn the_receiver_lowering_reads_what_held_read() {
        let source = "\
import { make, Make } from 'pkg';
declare function getApp(): any;
async function createApp() { return make(); }
const a = make();
const b = new Make();
class C { f = make(); m() { this.f.get('/f'); } n() { this.f(); } }
const r = getApp().basePath('/v2');
a.get('/a');
b.get('/b');
r.get('/r');
async function main() { (await createApp()).get('/w'); const l = a; l.get('/l'); }
function twice(x: boolean) { let w: any = 1; if (x) { w = 2; } w.get('/t'); }
";
        let path = PathBuf::from("src/lowering.ts");
        let inputs = RequestSummaryInputs {
            files: HashMap::from([(
                path.clone(),
                super::super::file_ir_of(&path, source).expect("the source parses"),
            )]),
            ..RequestSummaryInputs::default()
        };
        let ir = &inputs.files[&path];
        let calls = calls_of(ir);
        let receiver = |callee: &str| -> Vec<ValueAt> {
            calls
                .iter()
                .find(|call| call.callee_text == callee)
                .unwrap_or_else(|| panic!("a call of `{callee}`: {calls:#?}"))
                .instance
                .receiver
                .clone()
        };
        let made = |value: &ValueAt| match value {
            ValueAt::Read { holds, .. } => matches!(holds, Holds::Made(_)),
            ValueAt::Returned { made, .. } => made.is_some(),
            ValueAt::New { .. } => true,
            _ => false,
        };
        let init =
            |line: u32, name: &str| ir.module_bindings[&(line, name.to_string())].init.clone();

        // The maker call and the maker's `new` carry what they build.
        let [a_init] = init(4, "a").try_into().expect("one value");
        assert!(
            matches!(a_init, ValueAt::Returned { member: None, .. }) && made(&a_init),
            "{a_init:?}"
        );
        let [b_init] = init(5, "b").try_into().expect("one value");
        assert!(matches!(b_init, ValueAt::New { .. }), "{b_init:?}");
        // A name the module holds an instance in carries it.
        for callee in ["a.get", "b.get"] {
            let [value] = receiver(callee).try_into().expect("one value");
            assert!(
                matches!(value, ValueAt::Read { member: false, .. }) && made(&value),
                "{callee}: {value:?}"
            );
        }
        // A call of a member that builds nothing: the scope it may return.
        let [r_init] = init(7, "r").try_into().expect("one value");
        assert!(
            matches!(
                r_init,
                ValueAt::Returned {
                    member: Some(_),
                    ..
                }
            ) && !made(&r_init),
            "{r_init:?}"
        );
        let [r_value] = receiver("r.get").try_into().expect("one value");
        assert!(
            matches!(
                r_value,
                ValueAt::Read {
                    member: false,
                    holds: Holds::Declared,
                    ..
                }
            ),
            "{r_value:?}"
        );
        // A name a function declares and its scope does not hold names no
        // instance (a local written twice).
        let [twice] = receiver("w.get").try_into().expect("one value");
        assert!(
            matches!(
                twice,
                ValueAt::Read {
                    holds: Holds::Nothing,
                    ..
                }
            ),
            "{twice:?}"
        );
        // A field of the class no constructor parameter sets holds its
        // initialiser (S4c).
        assert!(
            ir.class_origins.values().any(|origin| origin
                .fields
                .get("f")
                .is_some_and(|from| matches!(from.values.as_slice(), [ValueAt::Returned { .. }]))),
            "`f` holds its initialiser"
        );
        assert!(
            matches!(receiver("this.f.get").as_slice(), [ValueAt::Field { field, .. }] if field == "f"),
            "{:?}",
            receiver("this.f.get")
        );
        // This resolver has no constructions to read the class through, so
        // discovery reads that field's call as the member it is.
        let field_call = calls
            .iter()
            .find(|call| call.callee_text == "this.f")
            .expect("a call of `this.f`");
        assert!(Resolver::new(&inputs, &[]).unbound_fields(&path, field_call));
        // `await` is read through to the own factory's call.
        let [awaited] = receiver("(await createApp()).get")
            .try_into()
            .expect("one value");
        assert!(
            matches!(awaited, ValueAt::Returned { member: None, .. }) && made(&awaited),
            "{awaited:?}"
        );
        // A local declared once reads as its initialiser: the module's `a`.
        let [local] = receiver("l.get").try_into().expect("one value");
        assert!(
            matches!(local, ValueAt::Read { member: false, .. }) && made(&local),
            "{local:?}"
        );
    }

    /// carrick#3688 U2: a module binding written in a form no reader places
    /// (a destructuring target) holds its initialiser and one value the
    /// resolver says it cannot read, because the binding is written again.
    #[test]
    fn a_reassigned_binding_says_reassigned() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            callee(&resolver, &on.inputs, "reassigned.ts", 11),
            [definition("sendA"), Got::Stop(Stop::Reassigned)]
        );
        // Both callers spread: each value is unread for the same reason.
        assert_eq!(
            callee(&resolver, &on.inputs, "unread_twice.ts", 4),
            [
                Got::Stop(Stop::UnreadExpression),
                Got::Stop(Stop::UnreadExpression)
            ]
        );
    }

    /// carrick#3504 S1, #3688 U2: a query that reads more values than the
    /// step cap answers one value nothing reads, never the part it read,
    /// and says why (`fan_out_cap`); the census counts it. The next query
    /// starts under the cap again.
    #[test]
    fn a_value_over_the_step_cap_says_fan_out_cap() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]).with_cap(1);
        assert_eq!(
            callee(&resolver, &on.inputs, "cycle.ts", 12),
            [Got::Stop(Stop::FanOutCap)]
        );
        assert_eq!(resolver.census().capped_queries, 1);
        assert_eq!(
            callee(&resolver, &on.inputs, "spread.ts", 20),
            [definition("sendGo")]
        );
        assert_eq!(resolver.census().capped_queries, 1);
        let uncapped = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            callee(&uncapped, &on.inputs, "cycle.ts", 12),
            [definition("sendItems")]
        );
        assert_eq!(uncapped.census().capped_queries, 0);
    }

    /// One parameter of `callers.ts` (fixture `resolve-text`) by its
    /// function (`None` for a function written inside a body) and name, with
    /// the line and name its table entry is keyed by.
    fn param_entry(file: &FileIr, function: Option<&str>, name: &str) -> ((u32, String), ParamAt) {
        let mut found: Vec<((u32, String), ParamAt)> = file
            .param_bindings
            .iter()
            .filter(|((_, symbol), at)| symbol == name && at.function.as_deref() == function)
            .map(|(key, at)| (key.clone(), at.clone()))
            .collect();
        assert_eq!(found.len(), 1, "{function:?} {name}: {found:?}");
        found.remove(0)
    }

    /// [`param_entry`] for a parameter of a function written as an argument
    /// of a call, keyed where it starts (carrick#3814 slice 1).
    fn written_entry(file: &FileIr, name: &str) -> ((u32, String), ParamAt) {
        let mut found: Vec<((u32, String), ParamAt)> = file
            .param_bindings
            .iter()
            .filter(|((_, symbol), at)| {
                symbol == name
                    && at
                        .function
                        .as_deref()
                        .is_some_and(super::super::decided_sites::is_written_key)
            })
            .map(|(key, at)| (key.clone(), at.clone()))
            .collect();
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        found.remove(0)
    }

    /// What the module binding the call at `file:line` names as its callee
    /// holds, as discovery's `binding_callee` reads it: the compiler's call
    /// row names the declaration, and the resolver reads the table entry.
    /// `None` where the row names no binding of the run.
    fn named_callee<'a>(
        resolver: &Resolver<'a>,
        inputs: &'a RequestSummaryInputs,
        file: &str,
        line: u32,
    ) -> Option<Vec<Got>> {
        named_callee_reading(resolver, inputs, file, line, false)
    }

    /// [`named_callee`], with the binding already being read when `reading`
    /// (a read that came back to the binding it is in the middle of).
    fn named_callee_reading<'a>(
        resolver: &Resolver<'a>,
        inputs: &'a RequestSummaryInputs,
        file: &str,
        line: u32,
        reading: bool,
    ) -> Option<Vec<Got>> {
        let (path, ir) = inputs
            .files
            .iter()
            .find(|(path, _)| path.ends_with(file))
            .unwrap_or_else(|| panic!("{file} is read"));
        let found: Vec<&CallIr> = super::row_calls::every_call(&inputs.files)
            .into_iter()
            .filter(|(at, call, _)| *at == path.as_path() && call.site.line == line)
            .map(|(_, call, _)| call)
            .collect();
        let [call] = found.as_slice() else {
            panic!("one call at {file}:{line}: {}", found.len());
        };
        let row = inputs
            .positions
            .as_ref()?
            .lookup(
                path,
                ir.swc_start(call.site.lo),
                ir.swc_start(call.site.hi),
                Kind::Call,
            )
            .ok()?;
        let (declared, decl_line, symbol) = resolver.declared_binding(row)?;
        let invoke = Invoke {
            file: path,
            call,
            construction: false,
            bound: 0,
        };
        if reading {
            resolver.bindings_reading.borrow_mut().insert((
                declared.to_path_buf(),
                decl_line,
                symbol.clone(),
            ));
        }
        resolver
            .binding_values(&mut Ends, declared, decl_line, &symbol, invoke)
            .map(got)
    }

    /// carrick#3794 T3: a client held in a local of a block is reached
    /// through its name, as one held in the body is.
    ///
    /// Proof it ran: `walked` is `None` without the built compiler engine
    /// (the test then returns early); CI builds it first.
    #[test]
    fn a_client_built_in_a_block_is_reached_through_its_name() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            named_callee(&resolver, &on.inputs, "scoped.ts", 16),
            Some(vec![definition("sendBlock")])
        );
    }

    /// carrick#3794 T3: a function declared in a body is reached through its
    /// name, and a call of it reads what it returns.
    ///
    /// Proof it ran: `walked` is `None` without the built compiler engine
    /// (the test then returns early); CI builds it first.
    #[test]
    fn a_function_declared_in_a_body_is_reached_through_its_name() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            named_callee(&resolver, &on.inputs, "scoped.ts", 32),
            Some(vec![written(29)])
        );
        // A call of such a function is not read yet: its returned value is
        // the factory reader's, which keys definitions only. Pinned so a
        // later step names the move.
        assert_eq!(
            callee(&resolver, &on.inputs, "scoped.ts", 25),
            [Got::Stop(Stop::UnreadExpression)]
        );
    }

    /// carrick#3794 T3: a local of a block inside a callback that holds the
    /// callback's own parameter reads `callback_parameter`: no caller index
    /// keys that parameter. The discovery site at the call is pinned too: it
    /// is what a consumer sees.
    ///
    /// Proof it ran: `walked` is `None` without the built compiler engine
    /// (the test then returns early); CI builds it first.
    #[test]
    fn a_nested_local_holding_its_function_s_parameter_reads_callback_parameter() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            named_callee(&resolver, &on.inputs, "scoped.ts", 39),
            Some(vec![Got::Stop(Stop::CallbackParameter)])
        );
        let discovery = super::super::discovery::discover(
            &on.inputs,
            &super::super::discovery::Labels::of(&[]),
            &on.repo,
        );
        let at: Vec<_> = discovery
            .sites
            .iter()
            .filter(|site| site.file.ends_with("scoped.ts") && site.line == 39)
            .collect();
        assert!(
            !at.is_empty(),
            "a site at scoped.ts:39: {:?}",
            discovery.sites
        );
        // Discovery runs the callback's own parameter as a callback, so the
        // site states `injected_callee`: the resolver's `callback_parameter`
        // is the word under it, which no discovery site carries today.
        assert!(
            at.iter()
                .all(|site| site.stop == Some(Stop::InjectedCallee) && site.end.is_none()),
            "{at:?}"
        );
    }

    /// carrick#3794 T3 review: a local of a nested function that holds a
    /// parameter of an ENCLOSING function (depth 1 or more) is not the
    /// callback's own: the enclosing function's callers decide it, so the
    /// binding is not read here and no `callback_parameter` is stated.
    ///
    /// Proof it ran: `walked` is `None` without the built compiler engine
    /// (the test then returns early); CI builds it first.
    #[test]
    fn a_nested_local_holding_an_enclosing_functions_parameter_is_not_the_callbacks() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(named_callee(&resolver, &on.inputs, "scoped.ts", 48), None);
        let discovery = super::super::discovery::discover(
            &on.inputs,
            &super::super::discovery::Labels::of(&[]),
            &on.repo,
        );
        for site in discovery
            .sites
            .iter()
            .filter(|site| site.file.ends_with("scoped.ts") && site.line == 48)
        {
            assert_ne!(site.stop, Some(Stop::CallbackParameter), "{site:?}");
            assert!(!site.also.contains(&Stop::CallbackParameter), "{site:?}");
        }
    }

    /// carrick#3794 T3 review: a binding read that comes back to the binding
    /// it is reading says `recursion`, as a definition does, never an empty
    /// list that reads as `value_never_bound`.
    ///
    /// Proof it ran: `walked` is `None` without the built compiler engine
    /// (the test then returns early); CI builds it first.
    #[test]
    fn a_binding_read_that_comes_back_to_itself_says_recursion() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let resolver = Resolver::new(&on.inputs, &[]);
        assert_eq!(
            named_callee(&resolver, &on.inputs, "scoped.ts", 56),
            Some(vec![written(53)])
        );
        assert_eq!(
            named_callee_reading(&resolver, &on.inputs, "scoped.ts", 56, true),
            Some(vec![Got::Stop(Stop::Recursion)])
        );
    }

    /// carrick#3794 T3, pin: every entry of the class is outside module
    /// scope and holds no object the object reader would take
    /// (`object_kept`). The object reader itself refuses a read of a block
    /// local that holds an object; `const_call` and the receiver walk's
    /// module binding (`decided_sites.rs`, `decided_sites/instances.rs`)
    /// filter on `module_scope()`, asserted on the same entries.
    ///
    /// Proof it ran: `walked` is `None` without the built compiler engine
    /// (the test then returns early); CI builds it first.
    #[test]
    fn the_readers_that_stay_closed_still_refuse_a_scoped_entry() {
        let Some(on) = walked("resolve-values", "services/web", "web", &[], true) else {
            return;
        };
        let path = on.path("services/web/src/scoped.ts");
        let resolver = Resolver::new(&on.inputs, &[]);
        let file = &on.inputs.files[&path];
        let scoped: Vec<_> = file
            .module_bindings
            .values()
            .filter(|binding| binding.scoped_entry())
            .collect();
        assert!(scoped.len() >= 3, "{scoped:?}");
        for binding in scoped {
            assert!(!binding.declared.module_scope(), "{binding:?}");
            assert!(!binding.object_kept, "{binding:?}");
        }
        // The object reader: `again = held`, `held` a block local holding an
        // object, is not read through `held`.
        let (_, again) = file
            .module_bindings
            .iter()
            .find(|((_, symbol), _)| symbol == "again")
            .expect("the binding `again`");
        assert!(again.scoped_entry(), "{again:?}");
        let [init] = again.init.as_slice() else {
            panic!("one initialiser: {again:?}");
        };
        let mut out = Vec::new();
        assert!(!resolver.objects_of(&path, init, None, &mut out));
        assert!(out.is_empty());
    }

    /// carrick#3504 B10-1a: each parameter has an entry of its own, by line
    /// and name, naming its function, position and keys, and the binding
    /// table is unchanged by it.
    ///
    /// Proof it ran: `walked` is `None` without the built compiler engine
    /// (the test then returns early); CI builds it first.
    #[test]
    fn the_parameter_table_names_each_parameter_s_function_position_and_keys() {
        let Some(on) = walked("resolve-text", "services/web", "web", &[], true) else {
            return;
        };
        let path = on.path("services/web/src/callers.ts");
        let file = &on.inputs.files[&path];
        let shape = |function: Option<&str>, name: &str| {
            let (_, at) = param_entry(file, function, name);
            (at.function, at.index, at.keys)
        };
        let owned = |function: &str, index: usize, keys: &[&str]| {
            (
                Some(function.to_string()),
                index,
                keys.iter().map(|key| key.to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(shape(Some("one"), "name"), owned("one", 0, &[]));
        assert_eq!(shape(Some("keyed"), "topic"), owned("keyed", 0, &["topic"]));
        assert_eq!(
            shape(Some("keyedDefault"), "topic"),
            owned("keyedDefault", 0, &["topic"])
        );
        assert_eq!(shape(Some("pair"), "prefix"), owned("pair", 0, &[]));
        assert_eq!(shape(Some("pair"), "name"), owned("pair", 1, &[]));
        assert_eq!(shape(Some("Bus.send"), "topic"), owned("Bus.send", 0, &[]));
        // A callback written at a call is keyed where it starts, the key the
        // caller index lists the calls that run it under (carrick#3814).
        let (_, item) = written_entry(file, "item");
        assert_eq!((item.index, item.keys), (0, Vec::<String>::new()));

        let (_, written) = param_entry(file, Some("written"), "name");
        assert!(written.written, "{written:?}");
        let (_, one) = param_entry(file, Some("one"), "name");
        assert!(!one.written && !one.collides, "{one:?}");
        // A defaulted parameter has an entry in the binding table of its
        // own: it is not another binding on its line.
        let (defaulted_at, defaulted) = param_entry(file, Some("defaulted"), "name");
        assert!(!defaulted.written && !defaulted.collides, "{defaulted:?}");
        assert!(file.module_bindings.contains_key(&defaulted_at));

        // A parameter is no entry of the binding table.
        let (one_at, _) = param_entry(file, Some("one"), "name");
        assert!(!file.module_bindings.contains_key(&one_at));

        // A parameter and a `const` that share a line and a name collide,
        // and the `const` stays placeable.
        let (picked_at, picked) = written_entry(file, "picked");
        assert!(picked.collides, "{picked:?}");
        let binding = file
            .module_bindings
            .get(&picked_at)
            .expect("the const is in the binding table");
        assert!(!binding.unplaceable);
    }

    /// The binding table entries of `file` named `name`.
    fn entries_named<'f>(file: &'f FileIr, name: &str) -> Vec<&'f ModuleBinding> {
        file.module_bindings
            .iter()
            .filter(|((_, symbol), _)| symbol == name)
            .map(|(_, binding)| binding)
            .collect()
    }

    /// carrick#3794 T1: a declaration in a block, in a function written
    /// inside a body and a function declared in a body each has an entry of
    /// its scope's class; a loop head has a loop entry (carrick#2093); a
    /// `catch` binding, a shadowed name and a nested parameter's default
    /// have none.
    ///
    /// Proof it ran: `walked` is `None` without the built compiler engine
    /// (the test then returns early); CI builds it first.
    #[test]
    fn block_and_nested_locals_are_in_the_table_under_their_scope() {
        let Some(on) = walked("resolve-text", "services/web", "web", &[], true) else {
            return;
        };
        let path = on.path("services/web/src/blocks.ts");
        let file = &on.inputs.files[&path];
        let one = |name: &str| -> &ModuleBinding {
            let found = entries_named(file, name);
            assert_eq!(found.len(), 1, "{name}: {found:?}");
            found[0]
        };
        let block = Declared::Block("blocks".to_string());
        for name in ["inIf", "inTry", "inCase", "bare", "inLoop", "moved"] {
            let entry = one(name);
            assert_eq!(entry.declared, block, "{name}");
            assert!(!entry.text_only && !entry.unplaceable, "{name}: {entry:?}");
        }
        assert_eq!(one("atModule").declared, Declared::ModuleBlock);
        for name in ["inCallback", "deeper", "inHandler", "nestedMoved"] {
            assert_eq!(one(name).declared, Declared::Nested, "{name}");
        }
        // A nested function's own top-level local keeps today's rule
        // (`text_only` unless written again); a block's never does.
        assert!(one("inCallback").text_only);
        assert!(!one("deeper").text_only);
        assert!(!one("nestedMoved").text_only);

        // A function declared in a body, at its top level and in a callback.
        let inner = one("inner");
        assert_eq!(inner.kind, BindingKind::Function);
        assert_eq!(inner.declared, Declared::Body("blocks".to_string()));
        assert!(matches!(inner.init.as_slice(), [ValueAt::Function(_)]));
        let in_callback = one("innerInCallback");
        assert_eq!(in_callback.kind, BindingKind::Function);
        assert_eq!(in_callback.declared, Declared::Nested);

        // A write inside a definition's block is placed; one inside a
        // nested function never is.
        let moved = one("moved");
        assert_eq!(moved.writes.len(), 1, "{moved:?}");
        assert!(placed_write(file, moved.writes[0]).is_some());
        let nested_moved = one("nestedMoved");
        assert_eq!(nested_moved.writes.len(), 1, "{nested_moved:?}");
        assert!(placed_write(file, nested_moved.writes[0]).is_none());

        // Declared twice on one line: no row says which one a use means.
        let pair = one("pair");
        assert!(pair.unplaceable, "{pair:?}");

        // A loop head is a loop entry, one per loop that binds the name, in
        // its loop's block (carrick#2093).
        let items = entries_named(file, "item");
        assert_eq!(items.len(), 2, "{items:?}");
        for item in items {
            assert_eq!(item.kind, BindingKind::LoopElement, "{item:?}");
            assert_eq!(item.declared, block, "{item:?}");
            assert!(!item.unplaceable && !item.values_read(), "{item:?}");
            assert!(
                matches!(&item.text, Some(ValueAt::Each { list, at: None, key: None, .. })
                    if matches!(&**list, ValueAt::Elements(items) if items.len() == 1)),
                "{item:?}"
            );
        }
        // No entry: a `catch` binding, a name the body declares twice (a
        // shadow, decision D3) and a nested parameter's default.
        for name in ["err", "same", "n"] {
            assert!(entries_named(file, name).is_empty(), "{name}");
        }
        let default = file
            .param_bindings
            .iter()
            .find(|((_, symbol), _)| symbol == "n")
            .expect("the defaulted parameter has a parameter entry")
            .1;
        // The callback is written at a call: keyed where it starts
        // (carrick#3814 slice 1).
        assert!(
            default
                .function
                .as_deref()
                .is_some_and(super::super::decided_sites::is_written_key),
            "{default:?}"
        );
        assert!(!default.written, "{default:?}");
    }

    /// carrick#3794 T1: an entry the table held before is unchanged beside
    /// the new ones, and every old entry keeps an old class.
    #[test]
    fn an_existing_entry_is_unchanged_beside_a_block_entry() {
        let Some(on) = walked("resolve-text", "services/web", "web", &[], true) else {
            return;
        };
        let path = on.path("services/web/src/callers.ts");
        let file = &on.inputs.files[&path];
        let (picked_at, picked) = written_entry(file, "picked");
        assert!(picked.collides, "{picked:?}");
        let binding = &file.module_bindings[&picked_at];
        assert!(!binding.unplaceable);
        assert_eq!(binding.declared, Declared::Module);
        let (_, one) = param_entry(file, Some("one"), "name");
        assert!(!one.written && !one.collides, "{one:?}");
        // A definition's own local, and a callback's: the table read the
        // first before, and only the second is new.
        let local = on.path("services/web/src/forms.ts");
        let forms = &on.inputs.files[&local];
        let local_join = entries_named(forms, "p_local_join");
        assert!(
            local_join
                .iter()
                .all(|entry| matches!(entry.declared, Declared::Body(_))),
            "{local_join:?}"
        );
        assert!(!local_join.is_empty());
    }

    /// carrick#3504 B10-1a: a call keeps each argument as the text it
    /// states, by position, and a spread ends the list.
    #[test]
    fn each_argument_is_lowered_as_text_where_it_is_written() {
        let Some(on) = walked("resolve-text", "services/web", "web", &[], true) else {
            return;
        };
        let path = on.path("services/web/src/callers.ts");
        let texts = |callee: &str| -> Vec<Vec<Option<ValueAt>>> {
            super::super::row_calls::every_call(&on.inputs.files)
                .into_iter()
                .filter(|(file, call, _)| *file == path && call.callee == callee)
                .map(|(_, call, _)| call.arg_texts.clone())
                .collect()
        };
        let lit = |text: &str| Some(ValueAt::Lit(text.to_string()));
        let two = texts("two");
        assert_eq!(two.len(), 3, "{two:?}");
        assert!(two.contains(&vec![lit("order.created")]), "{two:?}");
        assert!(two.contains(&vec![lit("order.updated")]), "{two:?}");
        assert!(two.contains(&vec![None]), "{two:?}");
        let pair = texts("pair");
        assert!(pair.contains(&vec![lit("a"), lit("x")]), "{pair:?}");
        assert!(pair.contains(&vec![lit("b"), lit("y")]), "{pair:?}");
        let defaulted = texts("defaulted");
        assert!(defaulted.contains(&Vec::new()), "{defaulted:?}");
        assert!(defaulted.contains(&vec![lit("given")]), "{defaulted:?}");
        assert_eq!(
            texts("keyed"),
            [vec![Some(ValueAt::Entries(vec![(
                ValueAt::Lit("topic".to_string()),
                ValueAt::Lit("jobs.run".to_string())
            )]))]]
        );
    }

    /// carrick#3504 B10-1a: the text a destructured key's default states is
    /// kept beside the whole parameter's, with its keys, and the readers that
    /// fill an omitted argument still read only the whole parameter's.
    #[test]
    fn a_destructured_key_s_default_is_kept_as_text() {
        let Some(on) = walked("resolve-text", "services/web", "web", &[], true) else {
            return;
        };
        let path = on.path("services/web/src/callers.ts");
        let file = &on.inputs.files[&path];
        assert_eq!(
            file.functions["keyedDefault"].param_default_texts,
            [(
                0,
                vec!["topic".to_string()],
                ValueAt::Lit("jobs.default".to_string())
            )]
        );
        assert_eq!(
            file.functions["defaulted"].param_default_texts,
            [(0, Vec::new(), ValueAt::Lit("fallback".to_string()))]
        );
        assert!(file.functions["one"].param_default_texts.is_empty());
    }

    /// The first argument of the one call named `callee` in `pieces.ts`
    /// (fixture `resolve-text`), as the text it states, with the file and
    /// the source text a span of it names.
    fn piece_probe(on: &super::super::fixture_walk::Walked, callee: &str) -> ValueAt {
        let path = on.path("services/web/src/pieces.ts");
        let calls: Vec<ValueAt> = super::super::row_calls::every_call(&on.inputs.files)
            .into_iter()
            .filter(|(file, call, _)| *file == path && call.callee == callee)
            .filter_map(|(_, call, _)| call.arg_texts.first().cloned().flatten())
            .collect();
        assert_eq!(calls.len(), 1, "{callee}: {calls:?}");
        calls.into_iter().next().unwrap()
    }

    /// The parts a template term interpolates, in order: every part but
    /// the quasis.
    fn interpolated(term: ValueAt) -> Vec<ValueAt> {
        let ValueAt::Concat(parts) = term else {
            panic!("a template: {term:?}");
        };
        parts
            .into_iter()
            .filter(|part| !matches!(part, ValueAt::Lit(_)))
            .collect()
    }

    /// The source text `pieces.ts` writes at `lo..hi` (discovery numbering).
    fn written_at(on: &super::super::fixture_walk::Walked, lo: u32, hi: u32) -> String {
        let path = on.path("services/web/src/pieces.ts");
        let start = on.inputs.files[&path].source_start;
        let source = std::fs::read_to_string(&path).unwrap();
        source[(lo - start) as usize..(hi - start) as usize].to_string()
    }

    /// carrick#3504 B10-2a1: a choice (`??`, `?:`) and an expression the
    /// names lowering does not read keep their spans in the text term, so a
    /// part of a name is placed where it is written.
    #[test]
    fn text_terms_keep_the_span_of_a_choice_and_of_an_unlowered_expression() {
        let Some(on) = walked("resolve-text", "services/web", "web", &[], true) else {
            return;
        };
        let parts = interpolated(piece_probe(&on, "p_env"));
        let [
            ValueAt::Alt {
                lo, hi, branches, ..
            },
        ] = parts.as_slice()
        else {
            panic!("{parts:?}");
        };
        assert_eq!(
            written_at(&on, *lo, *hi),
            r#"process.env.API_URL ?? "http://localhost""#
        );
        assert_eq!(branches.len(), 2, "{branches:?}");
        let parts = interpolated(piece_probe(&on, "p_built"));
        let [ValueAt::Unstated { lo, hi }] = parts.as_slice() else {
            panic!("{parts:?}");
        };
        assert_eq!(written_at(&on, *lo, *hi), "encodeURIComponent(q)");
    }

    /// carrick#3504 B10-2a1: each part of a call's argument keeps the pieces
    /// the request summaries read it as, by the span its text term names: a
    /// parameter, an environment read with its fallback, a call they do not
    /// read, an imported constant as its text once every module is linked,
    /// and the parts of a local's initialiser, which they read in place.
    #[test]
    fn each_argument_part_keeps_the_pieces_the_summaries_read_there() {
        let Some(on) = walked("resolve-text", "services/web", "web", &[], true) else {
            return;
        };
        let path = on.path("services/web/src/pieces.ts");
        let file = &on.inputs.files[&path];
        let span = |term: &ValueAt| match term {
            ValueAt::Read { lo, hi, .. }
            | ValueAt::Alt { lo, hi, .. }
            | ValueAt::Unstated { lo, hi } => (*lo, *hi),
            other => panic!("no span: {other:?}"),
        };
        let pieces = |term: &ValueAt| {
            file.arg_pieces
                .get(&span(term))
                .cloned()
                .unwrap_or_else(|| panic!("no pieces at {term:?}"))
        };
        // The one part a probe's template interpolates.
        let part = |callee: &str| {
            let parts = interpolated(piece_probe(&on, callee));
            assert_eq!(parts.len(), 1, "{callee}: {parts:?}");
            parts[0].clone()
        };

        assert_eq!(pieces(&part("p_url")), [Piece::Param(0, "id".to_string())]);
        let env = pieces(&part("p_env"));
        assert!(
            matches!(env.as_slice(), [Piece::Opaque {
                end: Root::Env { name, fallback: Some(fallback), .. },
                ..
            }] if name == "API_URL" && fallback == "http://localhost"),
            "{env:?}"
        );
        let built = pieces(&part("p_built"));
        assert!(
            matches!(built.as_slice(), [Piece::Opaque {
                text,
                end: Root::Hole(guards::HoleReason::UnreadExpression),
                ..
            }] if text == "encodeURIComponent(q)"),
            "{built:?}"
        );
        assert_eq!(
            pieces(&part("p_base")),
            [Piece::Lit("https://api.example.test".to_string())]
        );
        // The local is read in place at the call, and each part of its
        // initialiser keeps its own pieces.
        let local = piece_probe(&on, "p_local");
        assert_eq!(
            pieces(&local),
            [
                Piece::Lit("/orders/".to_string()),
                Piece::Param(0, "id".to_string())
            ]
        );
        let initialiser = file
            .module_bindings
            .iter()
            .find(|((_, name), binding)| {
                name == "url" && binding.declared == Declared::Body("local".to_string())
            })
            .and_then(|(_, binding)| binding.text.clone())
            .expect("the local's initialiser");
        let parts = interpolated(initialiser);
        assert_eq!(parts.len(), 1, "{parts:?}");
        assert_eq!(pieces(&parts[0]), [Piece::Param(0, "id".to_string())]);
    }

    /// carrick#3504 B10-2a1, #2793: a member of an object the module-level
    /// code writes (`pieces.ts`, fixture `resolve-text`), which the module
    /// does not read as a function of its own, has its parameters keyed by
    /// the definition the extractor keys it as, as the caller index keys it.
    #[test]
    fn a_module_level_object_member_s_parameter_is_keyed_by_its_definition() {
        let Some(on) = walked("resolve-text", "services/web", "web", &[], true) else {
            return;
        };
        let path = on.path("services/web/src/pieces.ts");
        let file = &on.inputs.files[&path];
        // Detached: no function of the file holds it.
        assert!(!file.functions.contains_key("itemsApi.replace"));
        let (_, id) = param_entry(file, Some("itemsApi.replace"), "id");
        assert_eq!((id.index, id.keys.as_slice()), (0, &[][..]), "{id:?}");
        assert!(!id.collides && !id.written, "{id:?}");
    }
}
