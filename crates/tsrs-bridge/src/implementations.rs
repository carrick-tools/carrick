//! Go-to-implementation from the tsrs language service (`tsrs_ls`), over the
//! bridge's own program.
//!
//! TypeScript 6's action (`implementations.ts`) reads the nodes its
//! find-all-references names in implementation mode, and then every node those
//! name in turn. `tsrs_ls` does the same walk in `provide_symbols_and_entries`
//! (what its `provide_implementations` converts to editor locations). The
//! entries are read here, not the editor's locations, so an answer crosses as
//! the same node location every other declaration does.
//!
//! The service takes the program's checker itself, through the pool's lock: the
//! caller must not hold the checker while it asks (`Engine::implementations`).

use std::sync::Arc;

use tsrs_ast::{Node, SourceFile};
use tsrs_astnav::get_start_of_node;
use tsrs_compiler::Program;
use tsrs_core::context::Context;
use tsrs_core::{P, TextPos};
use tsrs_ls::autoimport::{ProjectID, Registry};
use tsrs_ls::lsconv::{
    Converters, compute_lsp_line_starts, file_name_to_document_uri, new_converters,
};
use tsrs_ls::lsutil::UserPreferences;
use tsrs_ls::sourcemap::ECMALineInfo;
use tsrs_ls::{Host, WorkspaceFolder, new_language_service};
use tsrs_lsproto::PositionEncodingKind;

/// What the language service asks of its editor. References and implementations
/// read the converters and the preferences only: the program holds every file,
/// so nothing is read from disk, and a file or folder lookup answers "none".
struct ProgramHost {
    converters: Arc<Converters>,
    case_sensitive: bool,
}

impl Host for ProgramHost {
    fn use_case_sensitive_file_names(&self) -> bool {
        self.case_sensitive
    }
    fn read_file(&self, _path: &str) -> Option<String> {
        None
    }
    fn converters(&self) -> Arc<Converters> {
        self.converters.clone()
    }
    fn get_preferences(&self, _active_file: &str) -> UserPreferences {
        UserPreferences::default()
    }
    fn get_workspace_folders(&self) -> &[WorkspaceFolder] {
        &[]
    }
    fn get_ecma_line_info(&self, _file_name: &str) -> Option<Arc<ECMALineInfo>> {
        None
    }
    fn auto_import_registry(&self) -> Option<Arc<Registry>> {
        None
    }
    fn read_directory(
        &self,
        _current_dir: &str,
        _path: &str,
        _extensions: &[String],
        _excludes: &[String],
        _includes: &[String],
        _depth: usize,
    ) -> Vec<String> {
        vec![]
    }
    fn get_directories(&self, _path: &str) -> Vec<String> {
        vec![]
    }
    fn directory_exists(&self, _path: &str) -> bool {
        false
    }
    fn file_exists(&self, _path: &str) -> bool {
        false
    }
}

/// The nodes go-to-implementation names for `name`, a declaration's name in
/// `file`, each once, in the order the walk reached them. An entry that names
/// no node is `Err(<signal>)`.
pub fn implementations(
    program: &'static Program,
    ctx: &Context,
    file: P<SourceFile>,
    name: P<Node>,
) -> Result<Vec<P<Node>>, String> {
    // The service is asked by line and character, read from the program's own text.
    let converters = new_converters(PositionEncodingKind::UTF16, move |name| {
        Some(compute_lsp_line_starts(
            program.get_source_file(name)?.text(),
        ))
    });
    let start = get_start_of_node(name, file, false);
    let (position, _) = converters.to_lsp_position(&file, TextPos::source(start));
    let uri = file_name_to_document_uri(file.file_name());
    let service = new_language_service(
        ProjectID::default(),
        program,
        Arc::new(ProgramHost {
            converters,
            case_sensitive: program.use_case_sensitive_file_names(),
        }),
        file.file_name(),
    );
    let Some(found) = service.provide_symbols_and_entries(ctx, &uri, position, false, true) else {
        return Ok(vec![]);
    };
    found
        .symbols_and_entries
        .iter()
        .flat_map(|s| &s.references)
        .map(|entry| {
            entry
                .node()
                .ok_or_else(|| "implementation_without_node".to_string())
        })
        .collect()
}
