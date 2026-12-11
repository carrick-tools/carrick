//! Go-to-definition without a language service (READY-tsrs-infer T6).
//!
//! TypeScript 6's `getDefinitionAtPosition` (`services/goToDefinition.ts`) for
//! the one query the compiler engine makes, an `Identifier` (ts-morph's
//! `getDefinitionNodes`), answered from the tsrs checker. It returns the
//! declarations in TypeScript 6's order; the facade turns each one into the
//! node ts-morph would hand out (the identifier at the start of its name, then
//! its parent), so what is dropped there is dropped the same way here.
//!
//! A branch that is not ported answers `Err(<signal>)`, never a guess: the
//! whole request then answers on TypeScript 6.
//!
//! Proof: on an eval repo's Deno service, 342 of 342 lookups of one infer gave
//! TypeScript 6's answers (file, span, order) with this port (T6 step 0).

use tsrs_ast::*;
use tsrs_checker::{Checker, ContextFlags};
use tsrs_core::P;

type R<T> = Result<T, String>;

/// The declarations TypeScript 6's `getDefinitionAtPosition` answers for the identifier `node`.
pub fn definitions(c: &mut Checker, node: P<Node>) -> R<Vec<P<Node>>> {
    if node.kind() != Kind::Identifier {
        return Err(format!("definitions_query:{:?}", node.kind()));
    }
    let parent = node.parent();
    if parent.is_some_and(|p| p.kind() == Kind::JSDocOverrideTag) {
        return Err("definitions_unported:jsdoc_override".into());
    }
    if is_jump_statement_target(node) {
        // `getTargetLabel`: the label of the nearest enclosing statement with that name.
        let name = node.text();
        let mut at = parent;
        while let Some(n) = at {
            if n.kind() == Kind::LabeledStatement
                && let Some(label) = n.label()
                && label.text() == name
            {
                return Ok(vec![label]);
            }
            at = n.parent();
        }
        return Ok(vec![]);
    }
    let Some(sym) = symbol(c, node) else {
        // TypeScript 6 answers the index signatures the name reads through (`getDefinitionInfoForIndexSignatures`).
        // Their span starts at `[` or a modifier, never at an identifier, so ts-morph drops every one of them.
        return Ok(vec![]);
    };
    if let Some(called) = signature_declaration(c, node)
        && !(parent.is_some_and(is_jsx_opening_like_element)
            && matches!(
                called.kind(),
                Kind::Constructor
                    | Kind::ConstructorType
                    | Kind::CallSignature
                    | Kind::ConstructSignature
            ))
    {
        let roots = c.get_root_symbols(sym);
        let mut keep_classes = false;
        if roots.iter().any(|s| symbol_matches_signature(*s, called)) {
            if !is_constructor_declaration(called) {
                return Ok(vec![called]);
            }
            keep_classes = true;
        }
        let filter = move |d: P<Node>| {
            d != called && (!keep_classes || is_class_declaration(d) || is_class_expression(d))
        };
        let mut v = from_symbol(sym, node, Some(&filter));
        v.push(called);
        return Ok(v);
    }
    if parent.is_some_and(|p| p.kind() == Kind::ShorthandPropertyAssignment) {
        let mut v: Vec<P<Node>> = c
            .get_shorthand_assignment_value_symbol(sym.value_declaration())
            .map(|s| s.declarations().to_vec())
            .unwrap_or_default();
        v.extend(from_object_literal_element(c, node));
        return Ok(v);
    }
    if let Some(p) = parent
        && is_binding_element(p)
        && p.parent().is_some_and(is_object_binding_pattern)
        && p.property_name().or_else(|| p.name()) == Some(node)
    {
        let name = node.text();
        if name.starts_with("__") {
            return Err("definitions_unported:escaped_name".into());
        }
        let t = c.get_type_at_location(p.parent().expect("checked above"));
        let parts = if t.flags().intersects(tsrs_checker::TypeFlags::Union) {
            t.types().to_vec()
        } else {
            vec![t]
        };
        let mut v = vec![];
        for t in parts {
            if let Some(prop) = c.get_property_of_type(t, name) {
                v.extend(from_symbol(prop, node, None));
            }
        }
        return Ok(v);
    }
    let ole = from_object_literal_element(c, node);
    if !ole.is_empty() {
        return Ok(ole);
    }
    Ok(from_symbol(sym, node, None))
}

/// `getSymbol`: the symbol at the node, through an import or export alias the way go-to-definition skips one.
fn symbol(c: &mut Checker, node: P<Node>) -> Option<P<Symbol>> {
    let sym = c.get_symbol_at_location_exported(node)?;
    if let Some(first) = sym.declarations().first().copied()
        && sym.flags().intersects(SymbolFlags::Alias)
        && skip_alias(node, first)
    {
        let aliased = c.get_aliased_symbol(sym);
        if !aliased.declarations().is_empty() {
            return Some(aliased);
        }
    }
    Some(sym)
}

/// `shouldSkipAlias` for an identifier: always, except a namespace import named from elsewhere.
fn skip_alias(node: P<Node>, decl: P<Node>) -> bool {
    node.parent() == Some(decl) || decl.kind() != Kind::NamespaceImport
}

/// `getAncestorCallLikeExpression`: the call, `new`, tagged template, decorator or JSX element `node` invokes.
fn call_like_of(node: P<Node>) -> Option<P<Node>> {
    let target = find_ancestor(node, |n| !is_right_side_of_property_access(n))?;
    let call = target.parent()?;
    (is_call_like_expression(call) && get_invoked_expression(call) == target).then_some(call)
}

/// `tryGetSignatureDeclaration`: the resolved signature's declaration, when it is a function-like that is not a type.
fn signature_declaration(c: &mut Checker, node: P<Node>) -> Option<P<Node>> {
    let call = call_like_of(node)?;
    let d = c.get_resolved_signature_exported(call).declaration()?;
    (is_function_like(d) && !is_function_type_node(d)).then_some(d)
}

fn symbol_matches_signature(s: P<Symbol>, called: P<Node>) -> bool {
    let cs = called.symbol();
    if cs == Some(s) || cs.and_then(|x| x.parent()) == Some(s) {
        return true;
    }
    let Some(p) = called.parent() else {
        return false;
    };
    if is_assignment_expression(p, false) {
        return true;
    }
    !is_call_like_expression(p) && can_have_symbol(p) && p.symbol() == Some(s)
}

fn is_name_of_function_declaration(node: P<Node>) -> bool {
    node.parent()
        .is_some_and(|p| is_function_like(p) && get_name_of_declaration(p) == Some(node))
}

/// `isAssignmentDeclaration`.
fn is_assignment_declaration(d: P<Node>) -> bool {
    matches!(
        d.kind(),
        Kind::BinaryExpression
            | Kind::PropertyAccessExpression
            | Kind::ElementAccessExpression
            | Kind::Identifier
            | Kind::CallExpression
    )
}

/// `isExpandoDeclaration`: a declaration made by `F.name = value` on a function or class.
fn is_expando_declaration(d: P<Node>) -> bool {
    if !is_assignment_declaration(d) {
        return false;
    }
    let mut at = Some(d);
    while let Some(p) = at {
        if is_assignment_expression(p, false) {
            return get_assignment_declaration_kind(p) == JSDeclarationKind::Property;
        }
        if !is_assignment_declaration(p) {
            return false;
        }
        at = p.parent();
    }
    false
}

/// `getSignatureDefinition`: the declarations with a body, or else the last one.
fn signature_definition(decls: &[P<Node>], constructors: bool) -> Option<Vec<P<Node>>> {
    let ds: Vec<P<Node>> = decls
        .iter()
        .copied()
        .filter(|d| {
            if constructors {
                is_constructor_declaration(*d)
            } else {
                is_function_like(*d)
            }
        })
        .collect();
    let last = *ds.last()?;
    let with_body: Vec<P<Node>> = ds.iter().copied().filter(|d| d.body().is_some()).collect();
    Some(if with_body.is_empty() {
        vec![last]
    } else {
        with_body
    })
}

/// `getDefinitionFromSymbol`.
fn from_symbol(
    s: P<Symbol>,
    node: P<Node>,
    filter: Option<&dyn Fn(P<Node>) -> bool>,
) -> Vec<P<Node>> {
    let filtered: Vec<P<Node>> = s
        .declarations()
        .iter()
        .copied()
        .filter(|d| filter.is_none_or(|f| f(*d)))
        .collect();
    if filter.is_none() {
        let construct = if s.flags().intersects(SymbolFlags::Class)
            && !s
                .flags()
                .intersects(SymbolFlags::Function | SymbolFlags::Variable)
            && is_new_expression_target(node, false, false)
        {
            filtered
                .iter()
                .copied()
                .find(|d| is_class_like(*d))
                .and_then(|cls| signature_definition(cls.members(), true))
        } else {
            None
        };
        let sig = construct.or_else(|| {
            if is_call_or_new_expression_target(node, false, false)
                || is_name_of_function_declaration(node)
            {
                signature_definition(&filtered, false)
            } else {
                None
            }
        });
        if let Some(v) = sig {
            return v;
        }
    }
    let without_expandos: Vec<P<Node>> = filtered
        .iter()
        .copied()
        .filter(|d| !is_expando_declaration(*d))
        .collect();
    if without_expandos.is_empty() {
        filtered
    } else {
        without_expandos
    }
}

/// `getContainingObjectLiteralElement` for an identifier: the property it names in an object literal or JSX attributes.
fn containing_object_literal_element(node: P<Node>) -> Option<P<Node>> {
    let p = node.parent()?;
    (is_object_literal_element(p)
        && p.parent().is_some_and(|g| {
            matches!(
                g.kind(),
                Kind::ObjectLiteralExpression | Kind::JsxAttributes
            )
        })
        && get_name_of_declaration(p) == Some(node))
    .then_some(p)
}

fn is_object_literal_element_like(n: P<Node>) -> bool {
    matches!(
        n.kind(),
        Kind::PropertyAssignment
            | Kind::ShorthandPropertyAssignment
            | Kind::SpreadAssignment
            | Kind::MethodDeclaration
            | Kind::GetAccessor
            | Kind::SetAccessor
    )
}

fn properties_from_contextual_type(
    c: &mut Checker,
    el: P<Node>,
    flags: ContextFlags,
) -> Option<Vec<P<Symbol>>> {
    let ct = c.get_contextual_type_exported(el.parent()?, flags)?;
    let ct = c.get_non_nullable_type(ct);
    Some(c.get_property_symbols_from_contextual_type(el, ct, false))
}

/// `getDefinitionFromObjectLiteralElement`: the property of the literal's contextual type that `node` names
/// (a shorthand `body` in `fetch(url, { body })` answers `RequestInit.body` too).
fn from_object_literal_element(c: &mut Checker, node: P<Node>) -> Vec<P<Node>> {
    let Some(el) = containing_object_literal_element(node) else {
        return vec![];
    };
    let Some(mut props) = properties_from_contextual_type(c, el, ContextFlags::None) else {
        return vec![];
    };
    if props.iter().any(|p| {
        p.value_declaration().is_some_and(|vd| {
            vd.parent().is_some_and(is_object_literal_expression)
                && is_object_literal_element_like(vd)
                && get_name_of_declaration(vd) == Some(node)
        })
    }) && let Some(without) =
        properties_from_contextual_type(c, el, ContextFlags::IgnoreNodeInferences)
        && !without.is_empty()
    {
        props = without;
    }
    props
        .into_iter()
        .flat_map(|p| from_symbol(p, node, None))
        .collect()
}
