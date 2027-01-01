//! What this compiler says of functions given at compile time and of generic
//! types that the TypeScript compiler says otherwise
//! (docs/design/rust-compiler.md).

use encantis_core::data::DATA_START;
use encantis_core::diag::Severity;
use encantis_core::wasm::{emit::emit, wat::print};
use encantis_core::{compile, Options};
use encantis_tools::fuzz::numbergen::judged;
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

/// A generic type that applies itself to a number computed from its own
/// comes to the same type again, and the number is found in what is written
/// first. (The TypeScript compiler follows the type into itself until its
/// stack ends, #1042, which takes longer than a case of the spec may.)
#[test]
fn a_type_applied_to_a_number_of_its_own_is_found_again() {
    let source = "func L(comptime k: u32) -> type => (v: [k]u8, next: ?*L(k % 8))\n\
        func len(comptime n: u32, p: *L(n)) -> u32 => n\n\
        export func f(p: *L(5)) -> u32 => len(p)\n";
    let compiled = compile(source, Options::default());
    let said: Vec<&str> = compiled.diagnostics.iter().filter(|d| d.severity != Severity::Warning).map(|d| d.message.as_str()).collect();
    assert!(said.is_empty() && compiled.module.is_some(), "{said:?}");
    assert!(print(&compiled.module.expect("a module")).contains("i32.const 5"), "the number is the one that is written");
}

/// A type parameter where a length is asked is named as it is written.
#[test]
fn a_type_for_a_length_is_named_as_it_is_written() {
    let source = "func Rows(comptime T: type) -> type => (all: *[T]u32)\nfunc f(r: Rows(u32)) -> u32 => 1\n";
    assert_eq!(said(source), ["'T' is a type; a type can only be passed for a comptime parameter, in Rows(u32)"]);
}

/// The type of a parameter may ask for the type that is given it, by itself
/// or through another, and no number is there to find it with. The TypeScript
/// compiler runs out of stack.
#[test]
fn a_parameter_whose_type_applies_its_own_generic_type_is_one_error() {
    let itself = |name: &str, own: &str| format!("generic type '{name}' contains itself: the type of its parameter '{own}' applies it");
    let source = "func Box(comptime n: u32#(sizeof(Box(1)))) -> type => (value: u32)\nfunc f(p: *Box(1)) -> u32 => p.value\n";
    assert_eq!(said(source), [itself("Box", "n")]);
    let source = "func Box(comptime n: u32#(sizeof(Jar(1)))) -> type => (value: u32)\n\
        func Jar(comptime m: u32) -> type => (value: u32#(sizeof(Box(1))))\n\
        func f(p: *Jar(1)) -> u32 => p.value\n";
    assert_eq!(said(source).len(), 1, "{:?}", said(source));
    let source = "func given(x: *u8) -> u32 => 1\n\
        func Box(comptime n: u32, comptime h: (*Box(1, given)) -> u32) -> type => (value: u32)\n\
        func f(p: *Box(1, given)) -> u32 => p.value\n";
    assert_eq!(said(source), [itself("Box", "h")]);
}

/// What is wrong in the type of a generic's parameter is one error where it
/// is declared, and none of its instances says it again, though the types
/// are all known there and more of it can be said. (The TypeScript compiler
/// says what is wrong with the call.)
#[test]
fn a_signature_that_is_refused_is_one_error() {
    let source = "func three() -> u32 => 3\n\
        func first(comptime T: type, p: *[3.three()]T, x: T) -> T => x\n\
        export func f(p: *[3]u8, q: *[3]u16) -> u32 => first(p, 1:u8) + first(u16, q, 2)\n";
    assert_eq!(said(source), ["array length must be a compile-time constant"]);
}

/// Types whose lengths ask for each other's sizes in a ring are one error,
/// in the first that is written.
#[test]
fn a_ring_of_sizes_is_one_error() {
    let source = "type A = (x: [sizeof(B)]u8)\ntype B = (x: [sizeof(C)]u8)\ntype C = (x: [sizeof(A)]u8)\n";
    assert_eq!(said(source), ["sizeof: cannot compute size of dynamically sized type"]);
}

/// A number that is known is shown as what it is, in a generic as anywhere.
/// The TypeScript compiler shows it as it is written there.
#[test]
fn a_number_that_is_known_is_shown_as_it_is() {
    for (length, shown) in [("65536 >> 4", "4096"), ("n - n", "0"), ("n", "n"), ("n + 1 - 1", "n + 1 - 1")] {
        let source = format!("func f(comptime n: u32, p: *[{length}]u8, i: u32) -> u8 => p[i]");
        let error = format!("runtime index on *[{shown}]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] {{ ... }})");
        assert_eq!(said(&source), [error]);
    }
    let source = "func f(comptime n: u32, p: *[4]u8, i: u32#4, j: u32#9) -> u8 => p[[i, j][n]]";
    let error = "index type u32#9 may exceed *[4]u8 bounds (max index 8 >= 4) \u{2014} narrow the index range to fit, or use '??'";
    assert_eq!(said(source), [error]);
}

/// A length, a bound and the number of a generic type are constants, and
/// each says of a global or a function named there that it is none. The
/// TypeScript compiler says that a global is unknown, wherever it is
/// declared, and of a function another thing for the number of a type.
#[test]
fn a_number_of_a_type_is_no_global_and_no_function() {
    let no_number = "argument 1 of 'Ring' must be a compile-time constant: n is a comptime value parameter";
    let (no_length, no_bound) = ("array length must be a compile-time constant", "range bound must be a compile-time constant");
    for four in ["global four: u32 = 4", "func four() -> u32 => 4"] {
        let source = format!(
            "func Ring(comptime n: u32) -> type => (items: [n]u8)\n\
             func f(r: *Ring(four), p: *[four]u8, i: u32#four) {{}}\n{four}\n"
        );
        assert_eq!(said(&source), [no_number, no_length, no_bound]);
    }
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

/// What this compiler proves for one number a function can be given, the
/// declaration does not refuse, and an instance with another number does.
/// The TypeScript compiler proves none of these, written out either, and
/// refuses the first three where they are declared.
#[test]
fn what_some_number_proves_is_left_to_the_instances() {
    let program = |apart: u32, times: u32, picked: u32, rows: u32| {
        format!(
            "func apart(comptime n: u32, x: u32) -> u32#4 {{ if x + n < 4 {{ return x }} return 0 }}\n\
            func times(comptime n: u32, x: u32, i: u32#4) -> u32#4 {{ if x * n == i {{ return x }} return 0 }}\n\
            func picked(comptime n: u32, v: [2](a: u32, b: u32), p: *[4]u32) -> u32 {{\n\
            let r = v[n]\nif v[0].b < 4 {{ return p[r.b] }}\nreturn 0\n}}\n\
            func rows(comptime n: u32, q: *[n]u8) -> u8 {{ let a = [&[1:u8, 2], q]\nlet b: []u8 = a[0]\nreturn q[b.len] }}\n\
            func all(x: u32, i: u32#4, v: [2](a: u32, b: u32), p: *[4]u32, q: *[{rows}]u8) -> u32 {{\n\
            return apart({apart}, x) + times({times}, x, i) + picked({picked}, v, p) + rows({rows}, q)\n}}\n"
        )
    };
    assert!(compile(&program(0, 1, 0, 3), Options::default()).module.is_some());
    let errors = said(&program(1, 2, 1, 2));
    let of = |error: &String| error.rsplit(", in ").next().unwrap_or_default().to_string();
    assert_eq!(errors.iter().map(of).collect::<Vec<_>>(), ["apart(n = 1)", "times(n = 2)", "picked(n = 1)", "rows(n = 2)"]);
}

/// A value written where a number says may be in the place that is read, so
/// nothing is known there for some number, and what is computed from it may
/// be right. The TypeScript compiler refuses this where it is declared.
#[test]
fn what_is_computed_from_a_place_that_may_be_written_may_be_right() {
    let source = "func f(comptime n: u32, x: u32, y: u32, s: []u8) -> u8 {\n\
        let v: [2]u32 = [x, y]\nif x >= s.len { return 0 }\nv[n] = 1000\nreturn s[v[0] * n]\n}\n\
        func g(s: []u8) -> u8 => f(1, 2, 3, s)\n";
    assert!(compile(source, Options::default()).module.is_some());
}

/// What is known of a value in the function written out is known where the
/// function is given the number: what a nested function takes, a view of an
/// element of no known size, and what is computed from a variable. The
/// TypeScript compiler refuses the declaration of each.
#[test]
fn a_number_is_known_in_an_instance_as_written_out() {
    let accepted = [
        "func f(comptime n: u32, p: *[4]u8, x: u32) -> u8 {\nlet k = x * n\n\
         func g() -> u8 { return 0 when x > k  return p[x] }\nreturn g()\n}\n\
         func main(p: *[4]u8, x: u32) -> u8 => f(0, p, x)\n",
        "func f(comptime T: int, s: []u8, x: u32) -> u8 {\nlet a = view(T, s)\nlet b = view(u8, s)\n\
         return 0 when x >= a.len\nreturn b[x]\n}\n\
         func main(s: []u8, x: u32) -> u8 => f(u8, s, x)\n",
        "func f(comptime n: u32, p: *[4]u8) -> u8 {\nlet i: u32 = 1\nlet k = n + 4294967295\nreturn p[i + k]\n}\n\
         func main(p: *[4]u8) -> u8 => f(0, p)\n",
        "func f(comptime n: i32, p: *[4]u8) -> u8 {\nlet a = n\nlet k = a * 2\nreturn p[k to i8]\n}\n\
         func main(p: *[4]u8) -> u8 => f(1, p)\n",
        "func f(comptime n: u32, p: *[4]u8, x: u32, y: u32) -> u8 {\nlet k = x * n\nif y < k { return p[y] }\nreturn 0\n}\n\
         func main(p: *[4]u8, x: u32, y: u32) -> u8 => f(0, p, x, y)\n",
        "func f(comptime m: u32, q: *mut [m]u8, e: u8) {\nlet k = e as u32\nreturn when k > m\nq[k] = 1\n}\n\
         func main(q: *mut [300]u8, e: u8) { f(300, q, e) }\n",
    ];
    for source in accepted {
        let compiled = compile(source, Options::default());
        assert!(compiled.module.is_some(), "{source}{:?}", compiled.diagnostics);
    }
}

/// A bound that is one of the numbers it is computed from, whatever they
/// are, is shown as that one. The TypeScript compiler shows `u32#(...)`.
#[test]
fn a_bound_that_is_one_of_two_is_shown_as_that_one() {
    let source = "func f(comptime n: u32, v: u32#(n + 1)) { let x: u32#(min(n, n + 1)) = v }\n";
    assert_eq!(said(source), ["cannot assign u32#(n + 1) to u32#n"]);
}

/// A function that is given numbers is refused where it is declared only
/// where no number makes it right, and accepted it is the function written
/// out for its numbers. (`fuzz --judge` tries as many as it is asked to.)
#[test]
fn a_function_given_numbers_is_judged_as_written_out() {
    let found = judged(1, 400, 5);
    assert!(found.wrong.is_empty(), "{} are judged wrong, the first:\n{}", found.wrong.len(), found.wrong[0]);
    assert!(found.refused > 50 && found.accepted > 50, "{} refused, {} accepted", found.refused, found.accepted);
    assert!(found.held > 20 * found.refused, "held to {} numbers", found.held);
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
