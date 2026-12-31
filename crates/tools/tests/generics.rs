//! What this compiler says of functions given at compile time and of generic
//! types that the TypeScript compiler says otherwise
//! (docs/design/rust-compiler.md).

use encantis_core::data::DATA_START;
use encantis_core::diag::Severity;
use encantis_core::wasm::{emit::emit, wat::print};
use encantis_core::{compile, Options};
use encantis_tools::made_calls::call;
use encantis_tools::made_generic::{programs, try_all};
use encantis_tools::run::without_custom_sections;
use encantis_tools::spec::{all_cases, repo_root};

fn said(source: &str) -> Vec<String> {
    let compiled = compile(source, Options { tests: true, ..Options::default() });
    assert!(compiled.module.is_none(), "it is refused");
    compiled.diagnostics.into_iter().filter(|d| d.severity != Severity::Warning).map(|d| d.message).collect()
}

/// A function whose own type is refused says that one error, and nothing
/// where it is given (reference 2.9).
#[test]
fn a_refused_function_that_is_given_says_one_error() {
    let source = "func bad(x: Missing) -> u32 => 1\n\
        func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)\n\
        func use_it() -> u32 => apply(bad, 1)\n";
    assert_eq!(said(source), ["unknown type 'Missing'"]);
}

/// A function in the type of its own parameter is given with the type that
/// it has, in one error.
#[test]
fn a_function_given_in_its_own_signature_is_one_error() {
    let source = "func Tally(comptime K: type, comptime hash: (K) -> u32) -> type => (n: [*]mut u32)\n\
        func own(t: Tally(u32, own)) -> u32 => 1\n";
    assert_eq!(said(source), ["'own' is (Tally(u32, own)) -> u32, but 'Tally' needs hash: (u32) -> u32"]);
}

/// A type parameter where a length is asked is named as it is written.
#[test]
fn a_type_for_a_length_is_named_as_it_is_written() {
    let source = "func Rows(comptime T: type) -> type => (all: *[T]u32)\nfunc f(r: Rows(u32)) -> u32 => 1\n";
    assert_eq!(said(source), ["'T' is a type; a type can only be passed for a comptime parameter, in Rows(u32)"]);
}

/// Types whose lengths ask for each other's sizes in a ring are one error,
/// in the first that is written.
#[test]
fn a_ring_of_sizes_is_one_error() {
    let source = "type A = (x: [sizeof(B)]u8)\ntype B = (x: [sizeof(C)]u8)\ntype C = (x: [sizeof(A)]u8)\n";
    assert_eq!(said(source), ["sizeof: cannot compute size of dynamically sized type"]);
}

/// A type of a function or of a type made a parameter of it changes nothing,
/// and is refused only where some type of the parameter's class is wrong.
/// (`spec --made-generic` tries every program of the repository.)
#[test]
fn a_program_with_a_type_made_a_parameter_is_the_same_program() {
    let every = if cfg!(debug_assertions) { 80 } else { 8 };
    let cases = all_cases(&repo_root()).expect("the spec reads");
    let programs: Vec<_> = programs(&repo_root(), &cases).into_iter().step_by(every).collect();
    let tally = try_all(&programs, 5);
    assert!(tally.wrong.is_empty(), "{}", tally.wrong.join("\n\n"));
    // (it did try some: a debug build has a tenth of them)
    let types = if cfg!(debug_assertions) { 3 } else { 30 };
    assert!(
        tally.accepted > 50 && tally.refused > 200 && tally.types > types,
        "{} accepted, {} refused, {} types",
        tally.accepted,
        tally.refused,
        tally.types
    );
}

/// A call that is given literals behind addresses is the call of the
/// function written by hand: the same bytes, its data in the same order, but
/// for one in a thousand whose data alone lies in another. It is refused
/// where that is, and where the branches of an `if` or the elements of an
/// array do not agree by themselves, which a function with its types written
/// does not ask.
#[test]
fn a_call_with_literals_behind_addresses_is_the_one_by_hand() {
    let build = |source: &str| {
        let compiled = compile(source, Options::default());
        let said = compiled.diagnostics.iter().find(|d| d.severity != Severity::Warning).map(|d| d.message.clone());
        let built = compiled.module.map(|module| (without_custom_sections(&emit(&module)), print(&module)));
        built.ok_or(said.unwrap_or_default())
    };
    // What a module does, but for the addresses it writes out and for the
    // name of the function
    let code = |module: &str| -> String {
        let lines: Vec<&str> = module.lines().filter(|line| !line.trim().starts_with("(data ")).collect();
        let text = lines.join("\n");
        let mut parts = text.split("(i32.const ");
        let mut code = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let (number, rest) = part.split_once(')').unwrap_or((part, ""));
            let address = number.parse::<u32>().is_ok_and(|number| number >= DATA_START as u32);
            code += &format!("({}){rest}", if address { "an address" } else { number });
        }
        match code.split_once("$f<") {
            Some((_, name)) => code.replace(&format!("$f<{}>", name.split('>').next().unwrap_or_default()), "$f"),
            None => code,
        }
    };
    let calls = if cfg!(debug_assertions) { 300 } else { 3000 };
    let (mut same, mut moved, mut by_hand_alone, mut wrong) = (0, 0, 0, Vec::new());
    for index in 0..calls {
        let (generic, by_hand) = call(1, index);
        match (build(&generic), build(&by_hand)) {
            (Ok((found, _)), Ok((expected, _))) if found == expected => same += 1,
            (Ok((_, found)), Ok((_, expected))) if code(&found) == code(&expected) => moved += 1,
            (Err(_), Err(_)) => {}
            (Err(said), Ok(_)) if said.contains("s have different types: ") => by_hand_alone += 1,
            (found, _) => wrong.push(format!("{}\n{generic}\n{by_hand}", found.err().unwrap_or("other bytes".to_string()))),
        }
    }
    wrong.sort_by_key(String::len);
    assert!(wrong.is_empty(), "{} are not the call by hand, as\n{}", wrong.len(), wrong[0]);
    assert!(moved <= calls / 1000, "the data of {moved} lies in another order");
    assert!(same > calls * 2 / 3, "of {calls}, {same} are the same and {by_hand_alone} accepted by hand alone");
}
