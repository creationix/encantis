//! An analysis of a document's text, for the queries (`Analysis` in
//! serve.ts, which is also the `Source` of complete.ts and the `HintSource`
//! of hints.ts).

use std::rc::Rc;

use encantis_compiler::ast::{Module, Span, Str};
use encantis_compiler::checker::{ProgramCheckResult, TypeCheckResult};
use encantis_compiler::instances::Cache;
use encantis_compiler::meta::MetaOutput;
use indexmap::{IndexMap, IndexSet};

use crate::text::Text;

/// The checker's result for a module: its own, or its program's for it
pub enum Checked {
    Alone(Rc<TypeCheckResult>),
    Program(Rc<ProgramCheckResult>, Str),
}

impl Checked {
    pub fn get(&self) -> &TypeCheckResult {
        match self {
            Checked::Alone(check) => check,
            Checked::Program(program, path) => &program.results[path],
        }
    }
}

// Where the text does not parse, what was left out for the rest to parse
// (see recoverParse), and the declarations of the rest whose analysis can
// differ from the one the text will have once that is written again (see
// untrusted). No place in either is answered for, and the uses of a name
// written in either are not all known.
pub struct RecoveredParts {
    pub left_out: Vec<Span>,
    pub untrusted: Vec<Span>,
    pub unseen_names: IndexSet<String>,
}

pub struct Analysis {
    // The document's text it is of
    pub text: Text,
    pub meta: MetaOutput,
    pub module: Rc<Module>,
    // The checker's result the meta was built from
    pub check: Checked,
    pub recovered: Option<RecoveredParts>,
    // The text of each file of the document's program, by its path, where the
    // document imports other source files
    pub sources: Option<Rc<IndexMap<String, Rc<str>>>>,
    // The tables the editor's questions of the check make, each made once
    // for as long as the analysis is kept (instances::cached_with)
    pub cache: Rc<Cache>,
}

impl Analysis {
    pub fn check(&self) -> &TypeCheckResult {
        self.check.get()
    }
}
