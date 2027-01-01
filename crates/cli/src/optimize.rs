//! The optimizer of the `wasm` command: binaryen, run in this process.
//!
//! binaryen is one version, built from its source and linked in
//! (`crates/binaryen`, the cargo feature `binaryen`), so the same source and
//! the same compiler give the same bytes on every machine, and the bytes
//! the editor's binaryen.js of that version gives. `--version` names it.
//! What is run is the released command's plan, call for call.

use std::fmt;

/// `Optimize` (`-O`) is binaryen's `-Oz`. `Release` (`--release`) is the
/// smallest module of several tries, see `RELEASE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Optimize,
    Release,
}

/// Why a module was not optimized, in a sentence for the command line.
#[derive(Debug, PartialEq, Eq)]
pub struct OptimizeError(pub String);

impl fmt::Display for OptimizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What is run over a module to optimize it: binaryen's passes `passes`, if
/// any, once, and then its default pipeline at each of `levels` (an
/// optimize level and a shrink level), repeated at `-Oz` while the module
/// shrinks where `converge`.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub passes: &'static [&'static str],
    pub levels: &'static [(i32, i32)],
    pub converge: bool,
}

/// binaryen's default pipeline at `-Oz`, once: what `wasm-opt -Oz` writes.
pub static OZ: Plan = Plan { passes: &[], levels: &[(2, 2)], converge: false };

/// The tries of a release build: `-Oz`, `-O3` then `-Oz`, and binaryen's
/// `rse` pass once then `-Oz`, each repeated at `-Oz` while the module
/// keeps shrinking (as `wasm-opt --converge` does). The smallest is the
/// build, or the module as it came where none is smaller, since binaryen's
/// rewriting of multi-value code can make a module larger than it was.
/// Ties go to the first.
pub static RELEASE: [Plan; 3] = [
    Plan { passes: &[], levels: &[(2, 2)], converge: true },
    Plan { passes: &[], levels: &[(3, 0), (2, 2)], converge: true },
    Plan { passes: &["rse"], levels: &[(2, 2)], converge: true },
];

/// At most this many more rounds of `-Oz` where a plan converges.
pub const MAX_ROUNDS: usize = 10;

/// A module in an optimizer: binaryen's, or a test's.
pub trait Optimizing {
    /// What is written of it, which is as long as its bytes are
    type Made: AsRef<[u8]>;
    fn run_passes(&mut self, passes: &[&str]);
    fn optimize(&mut self, optimize_level: i32, shrink_level: i32);
    fn write(&mut self) -> Self::Made;
}

/// What a plan makes of a module: its bytes after the plan's levels, or
/// after the last round that made them fewer.
pub fn run_plan<M: Optimizing>(module: &mut M, plan: &Plan) -> M::Made {
    if !plan.passes.is_empty() {
        module.run_passes(plan.passes);
    }
    for &(optimize_level, shrink_level) in plan.levels {
        module.optimize(optimize_level, shrink_level);
    }
    let mut best = module.write();
    for _ in 0..MAX_ROUNDS {
        if !plan.converge {
            break;
        }
        module.optimize(2, 2);
        let next = module.write();
        if next.as_ref().len() >= best.as_ref().len() {
            break;
        }
        best = next;
    }
    best
}

/// The release build of a module: the smallest of what each plan makes of
/// it (`tried`, which reads the module anew for each) and the module as it
/// came, with the plan that made it, `None` for the module as it came.
pub fn release<E>(wasm: &[u8], mut tried: impl FnMut(&'static Plan) -> Result<Vec<u8>, E>) -> Result<(Vec<u8>, Option<&'static Plan>), E> {
    let mut best: Option<(Vec<u8>, Option<&'static Plan>)> = None;
    for plan in &RELEASE {
        let made = tried(plan)?;
        if best.as_ref().is_none_or(|(least, _)| made.len() < least.len()) {
            best = Some((made, Some(plan)));
        }
    }
    Ok(match best {
        Some(best) if best.0.len() <= wasm.len() => best,
        _ => (wasm.to_vec(), None),
    })
}

/// The binaryen this command optimizes with, if it was built with one.
pub fn binaryen_version() -> Option<&'static str> {
    #[cfg(feature = "binaryen")]
    return Some(encantis_binaryen::VERSION);
    #[cfg(not(feature = "binaryen"))]
    None
}

#[cfg(feature = "binaryen")]
impl Optimizing for encantis_binaryen::Module<'_> {
    type Made = Vec<u8>;
    fn run_passes(&mut self, passes: &[&str]) {
        encantis_binaryen::Module::run_passes(self, passes)
    }
    fn optimize(&mut self, optimize_level: i32, shrink_level: i32) {
        encantis_binaryen::Module::optimize(self, optimize_level, shrink_level)
    }
    fn write(&mut self) -> Vec<u8> {
        encantis_binaryen::Module::write(self)
    }
}

/// What a plan makes of a module whose instructions have places.
pub struct Traced {
    pub wasm: Vec<u8>,
    /// The source map of it that binaryen writes: each place is the number
    /// of an instruction of the module as it came, `else` and `end` not
    /// counted, as its line
    pub map: String,
    /// The name that each function it imports and each of its own has in
    /// binaryen: its number in the module as it came, and what binaryen
    /// writes around it
    pub imports: Vec<String>,
    pub functions: Vec<String>,
}

impl AsRef<[u8]> for Traced {
    fn as_ref(&self) -> &[u8] {
        &self.wasm
    }
}

/// A module as text with its instructions' numbers as their places, each on
/// the line before it.
#[cfg(feature = "binaryen")]
fn numbered(wasm: &[u8]) -> Result<String, String> {
    use std::fmt::Write;
    let named = crate::code::functions(wasm)?;
    let mut named = named.iter().flat_map(|function| function.named().map(|instruction| instruction.at as u64)).enumerate().peekable();
    let (mut printed, mut text) = (String::new(), String::new());
    let mut config = wasmprinter::Config::new();
    config.indent_text("");
    for (offset, line) in config.offsets_and_lines(wasm, &mut printed).map_err(|e| e.to_string())? {
        if let Some((n, _)) = named.next_if(|(_, at)| Some(*at) == offset) {
            // (binaryen counts lines from 1)
            let _ = writeln!(text, ";;@ i:{}:0", n + 1);
        }
        text += line;
    }
    match named.next() {
        Some((_, at)) => Err(format!("the instruction at byte {at} has no line in the module's text")),
        None => Ok(text),
    }
}

/// What a plan makes of a module, with the instruction of it that each of
/// what it makes comes from.
#[cfg(feature = "binaryen")]
pub fn trace(wasm: &[u8], plan: &Plan) -> Result<Traced, String> {
    struct Mapped<'s>(encantis_binaryen::Module<'s>);
    impl Optimizing for Mapped<'_> {
        type Made = Traced;
        fn run_passes(&mut self, passes: &[&str]) {
            self.0.run_passes(passes)
        }
        fn optimize(&mut self, optimize_level: i32, shrink_level: i32) {
            self.0.optimize(optimize_level, shrink_level)
        }
        fn write(&mut self) -> Traced {
            let (wasm, map) = self.0.write_mapped();
            let (imports, functions) = self.0.functions();
            Traced { wasm, map, imports, functions }
        }
    }
    let text = numbered(wasm)?;
    let session = encantis_binaryen::Session::start();
    let mut module = Mapped(session.parse(text).ok_or("the module's text has a NUL in it")?);
    Ok(run_plan(&mut module, plan))
}

#[cfg(not(feature = "binaryen"))]
pub fn trace(_wasm: &[u8], _plan: &Plan) -> Result<Traced, String> {
    Err(format!("this {} was built without binaryen", crate::COMMAND))
}

/// The module optimized and the plan that made it, or why not: binaryen is
/// not in this build, does not accept the module, or wrote a module that
/// does not validate. The caller decides whether to fall back to the module
/// as it was.
#[cfg(feature = "binaryen")]
pub fn optimize_by_plan(wasm: &[u8], mode: Mode) -> Result<(Vec<u8>, Option<&'static Plan>), OptimizeError> {
    use encantis_binaryen::Session;

    // binaryen ends the process on bytes it cannot read: only a module is
    // given to it
    let checked = |bytes: &[u8], what: &str| -> Result<(), OptimizeError> {
        crate::validate(bytes).map_err(|why| OptimizeError(format!("{what} is not a WebAssembly 2.0 module: {why}")))
    };
    checked(wasm, "the module")?;
    let session = Session::start();
    let read = |bytes: &[u8], what: &str| {
        session.read(bytes).ok_or_else(|| OptimizeError(format!("{what} does not validate in binaryen (its report is above)")))
    };
    let tried = |plan: &'static Plan| Ok(run_plan(&mut read(wasm, "the module")?, plan));
    let (made, plan) = match mode {
        Mode::Release => release(wasm, tried)?,
        Mode::Optimize => (tried(&OZ)?, Some(&OZ)),
    };
    if plan.is_some() {
        checked(&made, "binaryen's output")?;
        read(&made, "binaryen's output")?;
    }
    Ok((made, plan))
}

#[cfg(not(feature = "binaryen"))]
pub fn optimize_by_plan(_wasm: &[u8], _mode: Mode) -> Result<(Vec<u8>, Option<&'static Plan>), OptimizeError> {
    Err(OptimizeError(format!("this {} was built without binaryen, which optimizes: build it with --features binaryen", crate::COMMAND)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An optimizer whose module is the sizes it will have, one after each
    /// run of the default pipeline.
    struct Sizes {
        sizes: Vec<usize>,
        ran: Vec<String>,
    }

    impl Sizes {
        fn of(sizes: &[usize]) -> Sizes {
            Sizes { sizes: sizes.to_vec(), ran: Vec::new() }
        }
    }

    impl Optimizing for Sizes {
        type Made = Vec<u8>;
        fn run_passes(&mut self, passes: &[&str]) {
            self.ran.push(passes.join(","));
        }
        fn optimize(&mut self, optimize_level: i32, shrink_level: i32) {
            self.ran.push(format!("{optimize_level}/{shrink_level}"));
            if self.sizes.len() > 1 {
                self.sizes.remove(0);
            }
        }
        fn write(&mut self) -> Vec<u8> {
            vec![self.ran.len() as u8; self.sizes[0]]
        }
    }

    #[test]
    fn a_plan_that_does_not_converge_runs_its_levels_once() {
        let mut module = Sizes::of(&[100, 90, 80]);
        assert_eq!(run_plan(&mut module, &OZ).len(), 90);
        assert_eq!(module.ran, ["2/2"]);
    }

    #[test]
    fn a_plan_converges_while_the_module_shrinks_and_keeps_the_round_before() {
        // (the round that made nothing smaller is run, and its bytes are not kept)
        let mut module = Sizes::of(&[100, 90, 80, 80, 70]);
        let made = run_plan(&mut module, &RELEASE[1]);
        assert_eq!(module.ran, ["3/0", "2/2", "2/2"]);
        assert_eq!(made, vec![2; 80]);
        let mut grows = Sizes::of(&[100, 90, 95, 60]);
        assert_eq!(run_plan(&mut grows, &RELEASE[0]), vec![1; 90]);
        assert_eq!(grows.ran, ["2/2", "2/2"]);
    }

    #[test]
    fn a_plan_stops_after_its_rounds() {
        let sizes: Vec<usize> = (0..40).map(|i| 100 - i).collect();
        let mut module = Sizes::of(&sizes);
        let made = run_plan(&mut module, &RELEASE[2]);
        assert_eq!(module.ran.len(), 2 + MAX_ROUNDS);
        assert_eq!(module.ran[0], "rse");
        assert_eq!(made.len(), 100 - 1 - MAX_ROUNDS);
    }

    #[test]
    fn a_release_build_is_the_smallest_try_and_ties_go_to_the_first() {
        let sizes = |a: usize, b: usize, c: usize| {
            move |plan: &'static Plan| -> Result<Vec<u8>, ()> {
                Ok(vec![
                    0;
                    if plan == &RELEASE[0] {
                        a
                    } else if plan == &RELEASE[1] {
                        b
                    } else {
                        c
                    }
                ])
            }
        };
        let wasm = vec![1; 50];
        assert_eq!(release(&wasm, sizes(40, 30, 35)), Ok((vec![0; 30], Some(&RELEASE[1]))));
        assert_eq!(release(&wasm, sizes(30, 30, 30)), Ok((vec![0; 30], Some(&RELEASE[0]))));
        assert_eq!(release(&wasm, sizes(40, 40, 39)), Ok((vec![0; 39], Some(&RELEASE[2]))));
        // (a module of the size it came with is binaryen's, as the first of two is)
        assert_eq!(release(&wasm, sizes(50, 60, 60)), Ok((vec![0; 50], Some(&RELEASE[0]))));
        assert_eq!(release(&wasm, sizes(51, 60, 60)), Ok((wasm.clone(), None)));
        assert_eq!(release(&wasm, |_| Err("no")), Err("no"));
    }
}
