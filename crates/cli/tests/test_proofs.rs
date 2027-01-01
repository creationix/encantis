//! A build that tests its proofs (`encantis_core::claims`) says of each kind
//! of claim that it is false where it is. No program is known for that to
//! stay one, so a proof is made wrong here: the program is checked, and what
//! its tree claims is changed before the claims are written out.

use encantis_core::load::Sources;
use encantis_core::lower::{lower, Build};
use encantis_core::sema::consts::Const;
use encantis_core::sema::hir::{Expr, ExprKind, Lay, Program, Stmt, Test, Within};
use encantis_core::sema::{self, types::TyId};
use encantis_core::wasm::{emit::emit, Instr, MemOp, Module};
use encantis_core::{claims, compile, Options};

/// What `ents test --test-proofs` prints for a source whose tree `change`
/// changed, but for the names of the tests that pass.
fn run(source: &str, change: impl Fn(&mut Program)) -> Vec<String> {
    run_lowered(source, change, |_| {})
}

/// The same where `written` changes what the tree compiled to.
fn run_lowered(source: &str, change: impl Fn(&mut Program), written: impl Fn(&mut Module)) -> Vec<String> {
    let sources = Sources::of("main.ents", source).expect("it parses");
    let mut checked = sema::check(&sources, &sema::Options { tests: true, tested: Default::default() });
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    change(&mut checked.program);
    claims::claim(&mut checked.program);
    let mut module = lower(&checked.program, &Build { tests: true, proofs: true, ..Build::default() }).expect("a module");
    written(&mut module);
    let bytes = emit(&module);
    encantis_cli::validate(&bytes).expect("a valid module");
    let (_, failed) = encantis_cli::run_tests(&bytes).expect("the tests run");
    let printed = failed
        .iter()
        .map(|failure| encantis_cli::report(&failure.test, Some(failure), &sources, &|_| "t.ents".to_string(), &module.report));
    printed.map(|lines| lines.lines().skip(1).map(str::trim).collect()).collect()
}

/// The value that the first function returns.
fn returned(program: &mut Program) -> &mut Expr {
    match program.funcs[0].body.last_mut() {
        Some(Stmt::Return { value: Some(value), .. }) => value,
        other => panic!("no return: {other:?}"),
    }
}

/// The address that it returns the element of.
fn address(program: &mut Program) -> &mut ExprKind {
    match &mut returned(program).kind {
        ExprKind::At { address, .. } => &mut address.kind,
        other => panic!("no place: {other:?}"),
    }
}

#[test]
fn an_index_is_held_to_the_length() {
    let source = concat!(
        "data xs = [1:u8, 2, 3, 4, 5, 6]\n",
        "func f(p: *[6]u8, i: u32#6) -> u8 => p[i]\n",
        "test \"below\" { assert f(xs, 2) == 3 }\n",
        "test \"not below\" { assert f(xs, 5) == 6 }\n",
    );
    assert!(run(source, |_| {}).is_empty());
    let shorter = |program: &mut Program| match address(program) {
        ExprKind::Move { within, .. } => *within = Some(Within::Length(4)),
        other => panic!("no index: {other:?}"),
    };
    assert_eq!(run(source, shorter), ["t.ents:2: wrong proof: the index 5 is not below 4: func f(p: *[6]u8, i: u32#6) -> u8 => p[i]"]);
}

#[test]
fn data_is_held_to_what_it_is_laid_out_as() {
    let source = concat!(
        "func f(p: *(*i32, u8)) -> i32 => p.0.*\n",
        "test \"one\" { assert f(&(&9, 1)) == 9 }\n",
        "global g: *(*i32, u8) = &(&8, 1)\n",
        "test \"another\" { assert g.0.* == 8 }\n",
    );
    assert!(run(source, |_| {}).is_empty());
    // The literals behind the ones that are read, laid out as one byte: what
    // holds their addresses is right by itself
    let narrower = |program: &mut Program| {
        for datum in program.data.iter_mut().filter(|datum| datum.ty == TyId::I32) {
            datum.ty = TyId::I8;
            datum.bytes = Lay::Bytes(vec![9]);
        }
    };
    let said = "wrong proof: data of 1 byte laid out as i8 is read as a *i32";
    assert_eq!(
        run(source, narrower),
        [
            format!("t.ents:2: {said}: test \"one\" {{ assert f(&(&9, 1)) == 9 }}"),
            format!("t.ents:4: {said}: test \"another\" {{ assert g.0.* == 8 }}")
        ]
    );
}

#[test]
fn what_a_literal_stores_is_held_to_its_cell() {
    let source = concat!("func f(x: i32) -> *(i32, u8) => &(x, 1)\n", "test \"stored\" { assert f(5).1 == 1 }\n");
    assert!(run(source, |_| {}).is_empty());
    let further = |program: &mut Program| match &mut returned(program).kind {
        ExprKind::Cell { stores, .. } => stores[0].0 = Some(4),
        other => panic!("no literal: {other:?}"),
    };
    let said = "wrong proof: data of 5 bytes laid out as (i32, u8) has no place for the i32 stored there";
    assert_eq!(run(source, further), [format!("t.ents:1: {said}: func f(x: i32) -> *(i32, u8) => &(x, 1)")]);
}

#[test]
fn an_index_of_a_slice_is_held_to_the_length_it_has() {
    let source = concat!(
        "data xs = [1:u8, 2, 3, 4, 5, 6]\n",
        "func f(s: []u8, i: u32) -> u8 => s.ptr[i]\n",
        "test \"below\" { assert f(xs[..3], 2) == 3 }\n",
        "test \"not below\" { assert f(xs[..3], 3) == 4 }\n",
    );
    // (an address alone has no length: nothing is claimed)
    assert!(run(source, |_| {}).is_empty());
    let proven = |program: &mut Program| match address(program) {
        ExprKind::Move { within, .. } => *within = Some(Within::Slice),
        other => panic!("no index: {other:?}"),
    };
    assert_eq!(run(source, proven), ["t.ents:2: wrong proof: the index 3 is not below 3: func f(s: []u8, i: u32) -> u8 => s.ptr[i]"]);
}

#[test]
fn a_range_is_held_to_its_order_and_the_length() {
    let source = concat!(
        "data xs = [1:u8, 2, 3, 4, 5, 6]\n",
        "func f(p: *[6]u8, a: u32#3, b: u32#7) -> []u8 { assert a <= b\n",
        "  return p[a..b] }\n",
        "test \"in it\" { assert f(xs, 2, 5).len == 3 }\n",
        "test \"past it\" { assert f(xs, 2, 6).len == 4 }\n",
        "test \"backward\" { assert f(xs, 2, 1).len == 0 }\n",
    );
    let wrong = |program: &mut Program| {
        // (and with no comparison before it)
        program.funcs[0].body.remove(0);
        match &mut returned(program).kind {
            ExprKind::Range { len, .. } => *len = Some(5u32.into()),
            other => panic!("no range: {other:?}"),
        }
    };
    assert_eq!(
        run(source, wrong),
        [
            "t.ents:3: wrong proof: the end 6 of the range is past the length 5: return p[a..b] }",
            "t.ents:3: wrong proof: the start 2 of the range is past its end 1: return p[a..b] }",
        ]
    );
}

#[test]
fn what_a_fill_and_a_copy_do_not_test_is_claimed() {
    let source = concat!(
        "data xs = mut [1:u32, 2, 3, 4, 5, 6]\n",
        "data w = mut [0:u32, 0]\n",
        "func f(d: []mut u32, s: []u32, n: u32) { d[..n] = s[1..n + 1] }\n",
        "func g(d: []mut u32, s: []u32) { d[..] = s }\n",
        "func h(d: [*]mut u32, n: u32) { d[..n] = 0 }\n",
        "test \"as many\" { f(xs, xs, 3)  g(w, xs[..2])  h(xs, 2) }\n",
        "test \"past what is written\" { f(w, xs, 3) }\n",
        "test \"past what is copied\" { f(xs, w, 2) }\n",
        "test \"fewer\" { g(w, xs[..1]) }\n",
        "test \"more bytes than there are\" { h(xs, 1073741824) }\n",
    );
    // (what the program tests itself is a trap, which says no place)
    assert!(run(source, |_| {}).iter().all(|line| !line.contains("wrong proof")));
    let known = |program: &mut Program| {
        for func in &mut program.funcs[..3] {
            let Some(Stmt::Bulk(bulk)) = func.body.first_mut() else { panic!("no assignment to a range") };
            (bulk.tests.to, bulk.tests.from) = (Test::Known, Test::Known);
            (bulk.tests.lengths, bulk.tests.bytes) = (Test::Known, Test::Known);
        }
    };
    assert_eq!(
        run(source, known),
        [
            "t.ents:3: wrong proof: the end 3 of the range is past the length 2: func f(d: []mut u32, s: []u32, n: u32) { d[..n] = s[1..n + 1] }",
            "t.ents:3: wrong proof: the end 3 of the range is past the length 2: func f(d: []mut u32, s: []u32, n: u32) { d[..n] = s[1..n + 1] }",
            "t.ents:4: wrong proof: the range has 2 elements, and 1 are copied into it: func g(d: []mut u32, s: []u32) { d[..] = s }",
            "t.ents:5: wrong proof: 1073741824 elements are more bytes than 32 bits count, which 1073741823 are at most: func h(d: [*]mut u32, n: u32) { d[..n] = 0 }",
        ]
    );
}

#[test]
fn a_value_is_held_to_its_type_and_to_its_place() {
    // An expression that is said to be below less than it may be
    let source = "func f(x: u32) -> u32 => x & 7\ntest \"in it\" { assert f(4) == 4 }\ntest \"past it\" { assert f(6) == 6 }\n";
    let narrower = |program: &mut Program| {
        let less = program.types.ranged(TyId::U32, 5u32);
        returned(program).ty = sema::hir::Ty::Is(less);
    };
    assert_eq!(run(source, narrower), ["t.ents:1: wrong proof: the value 6 is no u32#5: func f(x: u32) -> u32 => x & 7"]);
    // A result of several registers, each held to its field's type
    let source =
        "func f(x: u32) -> (u32, u32) => (x, x)\ntest \"in it\" { assert f(4).0 == 4 }\ntest \"past it\" { assert f(300).1 == 300 }\n";
    let bytes = |program: &mut Program| {
        let byte = sema::types::Field { name: None, ty: TyId::U8 };
        let pair = program.types.tuple(sema::types::Fields::packed(vec![sema::types::Field { name: None, ty: TyId::U32 }, byte]));
        program.funcs[0].result = pair;
        returned(program).ty = sema::hir::Ty::Is(pair);
        let called = |e: &mut Expr| {
            if let ExprKind::Compare(_, left, _) = &mut e.kind {
                if let ExprKind::Part { of, .. } = &mut left.kind {
                    of.ty = sema::hir::Ty::Is(pair);
                }
            }
        };
        for func in &mut program.funcs[1..] {
            if let Some(Stmt::Assert { cond, .. }) = func.body.first_mut() {
                called(cond);
            }
        }
    };
    assert_eq!(run(source, bytes), ["t.ents:1: wrong proof: the value 300 is no u8: func f(x: u32) -> (u32, u32) => (x, x)"]);
}

#[test]
fn a_number_that_is_known_is_what_runs() {
    let source = "func f(p: *[4]u8) -> u32 => p.len + 1\ntest \"known\" { assert f(&[1, 2, 3, 4]) == 5 }\n";
    let other = |program: &mut Program| match &mut returned(program).kind {
        ExprKind::Known { number, .. } => *number = Const::Int(6.into()),
        other => panic!("no known number: {other:?}"),
    };
    assert!(run(source, |_| {}).is_empty());
    assert_eq!(run(source, other), ["t.ents:1: wrong proof: the value 5 is not 6: func f(p: *[4]u8) -> u32 => p.len + 1"]);
}

#[test]
fn a_view_is_held_to_the_bytes_it_is_of() {
    let source = concat!(
        "data xs = [1:u8, 2, 3, 4, 5, 6]\n",
        "func f(s: []u8) -> []u32 => s.u32\n",
        "test \"whole\" { assert f(xs[..4]).len == 1 }\n",
        "test \"two left over\" { assert f(xs).len == 1 }\n",
    );
    assert!(run(source, |_| {}).is_empty());
    let sized = |size: u32| {
        move |program: &mut Program| match &mut returned(program).kind {
            ExprKind::View { to, .. } => *to = size.into(),
            other => panic!("no view: {other:?}"),
        }
    };
    let more = "t.ents:2: wrong proof: the view has 2 elements of 4 bytes, and is of 4 elements of 1: func f(s: []u8) -> []u32 => s.u32";
    assert_eq!(run(source, sized(2)), [more, &more.replace("has 2", "has 3").replace("of 4 elements", "of 6 elements")]);
    let fewer = more.replace("has 2", "has 0");
    assert_eq!(run(source, sized(8)), [fewer.clone(), fewer.replace("of 4 elements", "of 6 elements")]);
}

#[test]
fn what_a_zero_ends_is_counted_again() {
    let source = concat!(
        "data xs = [300:u16, 256, 7, 0]\n",
        "func f(z: *[!]u16) -> u32 => cstr_len(z)\n",
        "test \"counted\" { assert f(xs.ptr as *[!]u16) == 3 }\n",
    );
    assert!(run(source, |_| {}).is_empty());
    // (a scan that reads one byte of each element ends at the 256)
    let bytes = |module: &mut Module| {
        for func in &mut module.funcs {
            func.body.iter_mut().for_each(|instr| {
                instr.walk_mut(&mut |instr| {
                    if let Instr::Mem(op @ MemOp::I32Load16U, ..) = instr {
                        *op = MemOp::I32Load8U;
                    }
                })
            });
        }
    };
    let said = run_lowered(source, |_| {}, bytes);
    assert_eq!(said.len(), 1);
    assert!(said[0].starts_with("t.ents:2: wrong proof: the first zero from address "), "{said:?}");
    assert!(said[0].ends_with(" on is not after 1 elements: func f(z: *[!]u16) -> u32 => cstr_len(z)"), "{said:?}");
}

/// What a program itself promised is no wrong proof, and no other build
/// tests any of it.
#[test]
fn what_the_program_promised_is_told_apart() {
    let source = concat!(
        "data xs = [3:u32, 300]\n",
        "func f(p: *u32) -> u32 { let q = p as *u32#10\n",
        "  let x = q.*\n",
        "  return x }\n",
        "test \"in it\" { assert f(&xs[0]) == 3 }\n",
        "test \"past it\" { assert f(&xs[1]) == 300 }\n",
        "test \"a cast\" { assert (f(&xs[0]) as u32#2) == 3 }\n",
    );
    assert_eq!(
        run(source, |_| {}),
        [
            "t.ents:3: memory holds what its type does not: the value 300 is no u32#10: let x = q.*",
            "t.ents:7: the cast to u32#2 is not true: the value is 2 or more: test \"a cast\" { assert (f(&xs[0]) as u32#2) == 3 }",
        ]
    );
    for (options, imports) in [
        (Options::default(), 0),
        (Options { tests: true, ..Options::default() }, 1),
        (Options { test_proofs: true, ..Options::default() }, 2),
    ] {
        let module = compile(source, options).module.expect("a module");
        assert_eq!(module.imports.len(), imports, "{options:?}");
        assert_eq!(module.funcs.iter().any(|func| func.name == "__fits_i32"), options.test_proofs, "{options:?}");
    }
}

#[test]
fn an_optional_that_is_known_to_be_there_is_held_to_that() {
    let source = concat!(
        "data xs = [3:u32]\n",
        "func f(p: ?*u32) -> u32 { return 1 when p == none\n",
        "  return p.* }\n",
        "func g(s: ?[]u32) -> u32 { return 1 when s == none\n",
        "  return s.len }\n",
        "test \"there\" { assert f(&xs[0]) == 3 && g(xs) == 1 }\n",
        "test \"none\" { assert f(none) == 1 }\n",
        "test \"no slice\" { assert g(none) == 1 }\n",
    );
    assert!(run(source, |_| {}).is_empty());
    let untested = |program: &mut Program| {
        for func in &mut program.funcs[..2] {
            func.body.remove(0);
        }
    };
    assert_eq!(
        run(source, untested),
        [
            "t.ents:3: wrong proof: what is known to be there is none: return p.* }",
            "t.ents:5: wrong proof: what is known to be there is none: return s.len }",
        ]
    );
}

#[test]
fn a_field_of_an_enum_is_held_to_the_variant_it_is_of() {
    let source = concat!(
        "enum Shape { Dot, Box(w: u16, h: u64), Text(s: []u8) }\n",
        "func f(s: Shape) -> u32 { if let Box(w, _) = s { return w }\n",
        "  return 7 }\n",
        "test \"a box\" { assert f(Box(3, 4)) == 3 }\n",
        "test \"a text\" { assert f(Text(\"ab\")) == 7 }\n",
    );
    assert!(run(source, |_| {}).is_empty());
    let untested = |program: &mut Program| match &mut program.funcs[0].body[0] {
        Stmt::If { branches, .. } => branches[0].0.kind = ExprKind::Const(Const::Bool(true)),
        other => panic!("no if: {other:?}"),
    };
    assert_eq!(
        run(source, untested),
        ["t.ents:2: wrong proof: the tag 2 is not Shape's Box: func f(s: Shape) -> u32 { if let Box(w, _) = s { return w }"]
    );
}

/// The last branch of a chain that names every variant has no test.
#[test]
fn a_branch_that_is_taken_with_no_test_is_held_to_its_condition() {
    let source = concat!(
        "enum Way { Up, Down }\n",
        "func f(w: Way) -> u32 { if let Up = w { return 1 }\n",
        "  elif let Down = w { return 2 } }\n",
        "test \"up\" { assert f(Up) == 1 }\n",
        "test \"down\" { assert f(Down) == 2 }\n",
    );
    assert!(run(source, |_| {}).is_empty());
    let skipped = |program: &mut Program| match &mut program.funcs[0].body[0] {
        Stmt::If { branches, .. } => branches[0].0.kind = ExprKind::Const(Const::Bool(false)),
        other => panic!("no if: {other:?}"),
    };
    assert_eq!(run(source, skipped), ["t.ents:3: wrong proof: the value 0 is not 1: elif let Down = w { return 2 } }"]);
}

/// Memory may hold a tag that no variant has, which the program or the host
/// wrote there.
#[test]
fn a_tag_that_is_read_is_one_of_a_variant() {
    let source = concat!(
        "enum Way { Up, Down, Left }\n",
        "data bytes = mut [0:u8, 9]\n",
        "func f(p: *Way) -> u32 { if p.* == Up { return 1 }\n",
        "  return 2 }\n",
        "test \"up\" { assert f((&bytes[0]) as *Way) == 1 }\n",
        "test \"none of them\" { assert f((&bytes[1]) as *Way) == 2 }\n",
    );
    assert_eq!(
        run(source, |_| {}),
        ["t.ents:3: memory holds what its type does not: the value 9 is no variant of Way: func f(p: *Way) -> u32 { if p.* == Up { return 1 }"]
    );
}

/// And what a variant holds there may be what its field's type does not:
/// that is tested where the enum is read, by its tag, however deep it is.
#[test]
fn what_an_enum_holds_in_memory_is_of_its_variant() {
    let source = concat!(
        "enum Way { Far(n: u8), Near(i: u8#4) }\n",
        "enum Step { Stay, Go(way: Way, count: u8) }\n",
        "data bytes = mut [1:u8, 0, 9, 7, 1, 1, 9, 7]\n",
        "func f(p: *Step) -> u32 { let step = p.*\n",
        "  return if let Go(_, count) = step { count } else { 0 } }\n",
        "test \"far\" { assert f((&bytes[0]) as *Step) == 7 }\n",
        "test \"near\" { assert f((&bytes[4]) as *Step) == 7 }\n",
    );
    assert_eq!(
        run(source, |_| {}),
        ["t.ents:4: memory holds what its type does not: the value 9 is no u8#4: func f(p: *Step) -> u32 { let step = p.*"]
    );
}
