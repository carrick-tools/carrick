//! Methods of our own beside the stock ones, answered on the same session, snapshots and checker.

use std::cell::RefCell;
use std::sync::Arc;

use serde_json::{Value, json};
use tsrs_api::Session;
use tsrs_api::adapter::SessionHandler;
use tsrs_api::checker::lease;
use tsrs_api::session::SnapshotData;
use tsrs_api_transport::{ApiError, Handler, RequestContext, Response};
use tsrs_ast::{Kind, Node, Symbol};
use tsrs_checker::Flags as NodeBuilderFlags;
use tsrs_compiler::Program;
use tsrs_core::P;
use tsrs_core::context::{CheckerLifetime, Context, with_checker_lifetime};
use tsrs_project::Handle;

type R<T> = Result<T, ApiError>;

fn bad(e: impl std::fmt::Display) -> ApiError {
    ApiError::internal(format!("carrick: {e}"))
}

pub struct Own {
    pub stock: SessionHandler,
    pub session: Arc<Session>,
}

impl Handler for Own {
    fn handle_request(&self, cx: &RequestContext, method: &str, params: &[u8]) -> R<Response> {
        let Some(own) = method.strip_prefix("carrick/") else {
            return self.stock.handle_request(cx, method, params);
        };
        let p: Value = serde_json::from_slice(params).map_err(bad)?;
        let at = At::new(&self.session, &p)?;
        match own {
            "typeToTypeNode" => at.type_to_type_node(),
            "printedNames" => Response::json(&at.printed_names()?),
            "implementations" => Response::json(&at.implementations()?),
            _ => Err(bad(format!("no method {own}"))),
        }
    }
}

/// One request's snapshot and program.
struct At<'a> {
    session: &'a Session,
    p: &'a Value,
    data: Arc<SnapshotData>,
    project: Handle,
    program: &'static Program,
}

impl<'a> At<'a> {
    fn new(session: &'a Session, p: &'a Value) -> R<At<'a>> {
        let data = session.snapshot_data(p["snapshot"].as_u64().unwrap_or(0)).map_err(bad)?;
        let project = Handle(p["project"].as_u64().unwrap_or(0));
        let program = data.get_program(project).map_err(bad)?;
        Ok(At { session, p, data, project, program })
    }

    fn node(&self, name: &str) -> R<Option<P<Node>>> {
        match self.p[name].as_str() {
            None | Some("") => Ok(None),
            Some(h) => self.session.resolve_node_handle(self.program, h).map(Some).map_err(bad),
        }
    }

    /// The node the checker writes for a type, and the symbol it wrote each name for. With `byFile`, a module is
    /// written as the file that declares it.
    fn print<T>(&self, read: impl FnOnce(Option<P<Node>>, &dyn Fn(P<Node>) -> Option<P<Symbol>>) -> R<T>) -> R<T> {
        let enclosing = self.node("location")?;
        let _lease = lease::acquire(self.program).map_err(bad)?;
        let ctx = with_checker_lifetime(&Context::background(), CheckerLifetime::API);
        let mut c = self.program.get_type_checker(&ctx);
        let id = self.p["type"].as_u64().unwrap_or(0) as u32;
        let t = self.data.checker_state.registry.resolve_type(self.project, id, Some(c.id)).map_err(bad)?;
        let flags = NodeBuilderFlags::from_bits_retain(self.p["flags"].as_i64().unwrap_or(0) as u32);
        let symbols = P::new(RefCell::new(Default::default()));
        c.no_host_module_specifiers = self.p["byFile"].as_bool().unwrap_or(false);
        let node = c.type_to_type_node(t, enclosing, flags, Some(symbols));
        c.no_host_module_specifiers = false;
        read(node, &|n| symbols.borrow().get(&n).copied())
    }

    fn type_to_type_node(&self) -> R<Response> {
        self.print(|node, _| {
            Ok(Response::Binary(match node {
                Some(n) => tsrs_api_codec::encode_node(n, None).map_err(|e| bad(format!("{e}")))?.0,
                None => vec![],
            }))
        })
    }

    /// `[name, declaration handle or null]` for each identifier of the print, in source order.
    fn printed_names(&self) -> R<Value> {
        self.print(|node, symbol_of| {
            let mut out = vec![];
            let mut stack: Vec<P<Node>> = node.into_iter().collect();
            while let Some(n) = stack.pop() {
                if n.kind() == Kind::Identifier {
                    let decl = symbol_of(n).and_then(|s| s.declarations().first().copied());
                    let at = decl.map(|d| self.session.node_handle_from(d)).transpose().map_err(bad)?;
                    out.push(json!([n.text(), at]));
                }
                let mut kids = vec![];
                n.for_each_child(&mut |k: P<Node>| {
                    kids.push(k);
                    false
                });
                stack.extend(kids.into_iter().rev());
            }
            Ok(Value::Array(out))
        })
    }

    fn implementations(&self) -> R<Value> {
        let name = self.node("name")?.ok_or_else(|| bad("no name"))?;
        let mut top = name;
        while let Some(p) = top.parent() {
            top = p;
        }
        let ctx = with_checker_lifetime(&Context::background(), CheckerLifetime::API);
        let file = self.program.get_source_file(top.as_source_file().file_name());
        let file = file.ok_or_else(|| bad("the name's file is not in the program"))?;
        let found = crate::implementations::implementations(self.program, &ctx, file, name)
            .map_err(bad)?;
        let handles = found.into_iter().map(|n| self.session.node_handle_from(n).map_err(bad));
        Ok(json!(handles.collect::<R<Vec<String>>>()?))
    }
}
