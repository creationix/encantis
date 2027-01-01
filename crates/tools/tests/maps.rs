//! Source maps (reference 1.5, `wasm --source-map`): each one by itself, and
//! a trap in a run, which is at the line that traps. Beside the released
//! command's maps they are held by `spec --maps`, with its oracle.

use std::collections::HashMap;

use encantis_cli::code::functions;
use encantis_cli::optimize::{binaryen_version, optimize_by_plan, Mode};
use encantis_cli::sourcemap::{with_source_map, Build, Mapped};
use encantis_core::load::{Given, Loader, Sources};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile_sources, Options};
use encantis_tools::maps::{check, printed, read, wrong, MODES};
use encantis_tools::spec::{all_cases, repo_root};
use wasmtime::{Config, Engine, Linker, Module, OptLevel, Store, Val, WasmBacktrace};

/// Programs whose traps and calls are marked: `/*@x*/` is right before the
/// place x. The text has characters outside ASCII, one of them of two UTF-16
/// units, before places on their lines.
const MAIN: &str = r#"// Ünïcödé 🐙
import "./lib/shapes" (
  "ratio" func ratio(a: i32, b: i32) -> i32
  "shared" "scaled"
)
import "env" "unused" func unused(x: i32)
export memory 1

inline func halved(a: i32, by: i32) -> i32 {
  let twice = a + a
  return twice /*@inlined*// by
}

func inner(a: i32, b: i32) -> i32 {
  assert a > -100
  return (a + 1) /* 🐙 */ /*@inner*// b
}

export func divide(a: i32, b: i32) -> i32 => a /*@divide*// b
export func nested(a: i32, b: i32) -> i32 {
  let first = a * 3
  return first + /*@nested*/inner(first, b)
}
export func in_loop(n: i32) -> i32 {
  let sum = 0
  for i in 10 {
    sum += 100
      /*@in_loop*// (n - (i as i32))
  }
  return sum
}
export func branch(a: i32, b: i32) -> i32 {
  if a == 1 {
    return 5
  } elif a == 2 {
    return 7 /*@branch*/% b
  } else {
    /*@assert*/assert b == 9
  }
  return 1
}
export func inlined(a: i32, b: i32) -> i32 {
  let x = a * 7
  return x + halved(x, b)
}
export func load(p: u32) -> u32 => (p as *u32)./*@load*/*
export func store(p: u32, x: u64) {
  let q = p as *mut u64
  /*@store*/q.* = x
}
func at(comptime T: type, p: [*]T, i: u32) -> T {
  return p/*@at*/[i]
}
export func at8(p: u32, i: u32) -> u32 => /*@at8*/at(u8, p as [*]u8, i) as u32
export func at64(p: u32, i: u32) -> u64 => /*@at64*/at(u64, p as [*]u64, i)
export func other(a: i32, b: i32) -> i32 => 1 + /*@other*/ratio(a, b)
export func in_shared(a: i32, b: i32) -> i32 => 1 + /*@in_shared*/shared(i32, 3, a, b)
export func in_scaled(a: i32, b: i32) -> i32 => 1 + scaled(i32, 3, a, b)
export func truncated(x: f64) -> i32 => x /*@truncated*/to i32
export func never(a: i32) -> i32 {
  if a == 3 { return 1 }
  /*@never*/unreachable
}
export func counted(a: i32, b: i32) -> i32 {
  let n = a
  func add(m: i32, by: i32) { n += m /*@add*// by }
  n.
    /*@counted*/add(b)
  return n
}
export func tested(p: u32, n: u32, i: u32) -> u32 {
  let xs = (p as [*]u32)[0..n]
  if i == 100 {
    return 0
  } elif let x = xs/*@tested*/[i] {
    return x
  }
  return 1
}
export func chosen(p: u32, n: u32, i: u32) -> u64 {
  let xs = (p as [*][2]u64)[0..n]
  let row =
    /*@chosen*/xs[i] ?? [1, 2]
  return row[0] + row[1]
}
export func widened(p: u32) -> u64 =>
  (p as *u8)
    ./*@widened*/*
    as u64
export func twice(x: f64) -> i32 =>
  ((x
    /*@twice*/to i32)
    as i32) + 1
"#;

const SHAPES: &str = r#"// another file
export func ratio(a: i32, b: i32) -> i32 {
  let t = a ^ 21
  return t /*@ratio*// b
}
export func shared(comptime T: int, comptime n: u32, a: T, b: T) -> T => a /*@shared*// (b * (n as T))
export inline func scaled(comptime T: int, comptime n: u32, a: T, b: T) -> T {
  let by = b * (n as T)
  return a /*@scaled*// by
}
"#;

const FAR: Val = Val::I32(-16);

/// Each call that traps, and the places of its stack, innermost first, the
/// last in the export. A call that an optimized build puts in its caller has
/// no frame of its own there.
const TRAPS: &[(&str, &[Val], &[&str])] = &[
    ("divide", &[Val::I32(1), Val::I32(0)], &["divide"]),
    ("nested", &[Val::I32(1), Val::I32(0)], &["inner", "nested"]),
    ("in_loop", &[Val::I32(4)], &["in_loop"]),
    ("branch", &[Val::I32(2), Val::I32(0)], &["branch"]),
    ("branch", &[Val::I32(3), Val::I32(0)], &["assert"]),
    ("inlined", &[Val::I32(1), Val::I32(0)], &["inlined"]),
    ("load", &[FAR], &["load"]),
    ("store", &[FAR, Val::I64(1)], &["store"]),
    ("at8", &[FAR, Val::I32(1)], &["at", "at8"]),
    ("at64", &[FAR, Val::I32(1)], &["at", "at64"]),
    ("other", &[Val::I32(1), Val::I32(0)], &["ratio", "other"]),
    ("in_shared", &[Val::I32(1), Val::I32(0)], &["shared", "in_shared"]),
    ("in_scaled", &[Val::I32(1), Val::I32(0)], &["scaled"]),
    ("truncated", &[Val::F64(0x7e37_e43c_8800_759c)], &["truncated"]), // 1e300
    ("never", &[Val::I32(1)], &["never"]),
    ("counted", &[Val::I32(1), Val::I32(0)], &["add", "counted"]),
    ("tested", &[FAR, Val::I32(5), Val::I32(1)], &["tested"]),
    ("chosen", &[FAR, Val::I32(5), Val::I32(0)], &["chosen"]),
    ("widened", &[FAR], &["widened"]),
    ("twice", &[Val::F64(0x7e37_e43c_8800_759c)], &["twice"]),
];

fn sources(files: &[(&str, &str)]) -> Sources {
    let mut loader = Loader::new(files[0].0, false);
    loop {
        let wanted = loader.wanted().to_vec();
        if wanted.is_empty() {
            return loader.finish().unwrap_or_else(|_| panic!("{} does not load", files[0].0));
        }
        for path in wanted {
            let text = files.iter().find(|(name, _)| *name == path).map(|(_, text)| text.to_string());
            loader.give(&path, text.map(|text| Given { text, is: path.clone() }));
        }
    }
}

/// The module of a program, and with its map.
fn built(sources: &Sources, mode: Option<Mode>, options: Options) -> (Vec<u8>, Mapped) {
    let compiled = compile_sources(sources, Options { places: true, ..options });
    let module = compiled.module.unwrap_or_else(|| panic!("{:?}", compiled.diagnostics));
    let unoptimized = emit(&module);
    let (wasm, plan) = match mode {
        None => (unoptimized.clone(), None),
        Some(mode) => optimize_by_plan(&unoptimized, mode).unwrap(),
    };
    let build = Build { sources, module: &module, places: &compiled.places, unoptimized: &unoptimized, wasm: &wasm, plan };
    let mapped = with_source_map(&build, "/app/out/a.wasm").unwrap();
    (wasm, mapped)
}

/// The place after each `/*@x*/` of some files, as a map gives it.
fn marked(files: &[(&str, &str)]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (path, text) in files {
        for (line, code) in text.lines().enumerate() {
            for (at, _) in code.match_indices("/*@") {
                let (name, _) = code[at + 3..].split_once("*/").unwrap();
                let column = code[..at + 3 + name.len() + 2].encode_utf16().count();
                out.insert(name.to_string(), format!("../{}:{}:{}", path.trim_start_matches("/app/"), line + 1, column + 1));
            }
        }
    }
    out
}

fn modes() -> impl Iterator<Item = Option<Mode>> {
    MODES.into_iter().map(|(_, mode)| mode).filter(|mode| mode.is_none() || binaryen_version().is_some())
}

#[test]
fn a_trap_is_at_its_place_in_the_source() {
    let files = [("/app/main.ents", MAIN), ("/app/lib/shapes.ents", SHAPES)];
    let (program, places) = (sources(&files), marked(&files));
    for mode in modes() {
        let (plain, mapped) = built(&program, mode, Options::default());
        assert_eq!(wrong(&plain, &mapped), Vec::<String>::new());
        let map = read(&mapped.map).unwrap();
        // (an engine that optimizes may trap at the branch before the trap)
        let mut config = Config::new();
        config.cranelift_opt_level(OptLevel::None);
        let engine = Engine::new(&config).unwrap();
        let module = Module::new(&engine, &mapped.wasm).unwrap();
        let mut store = Store::new(&engine, ());
        let mut linker = Linker::new(&engine);
        linker.func_wrap("env", "unused", |_: i32| {}).unwrap();
        let instance = linker.instantiate(&mut store, &module).unwrap();
        for (name, args, want) in TRAPS {
            let function = instance.get_func(&mut store, name).unwrap();
            let mut results = vec![Val::I32(0); function.ty(&store).results().len()];
            let trap = function.call(&mut store, args, &mut results).expect_err(name);
            let stack = trap.downcast_ref::<WasmBacktrace>().unwrap().frames();
            let got: Vec<String> = stack.iter().map(|frame| map.at(frame.module_offset().unwrap()).unwrap()).collect();
            let want: Vec<&String> = want.iter().map(|at| &places[*at]).collect();
            if mode.is_none() {
                assert_eq!(got.iter().collect::<Vec<_>>(), want, "{name}");
            } else {
                // Inlined calls have no frame: the innermost place is the trap's
                assert_eq!(&got[0], want[0], "{name} {mode:?}");
                assert!(got.iter().all(|at| want.contains(&at)), "{name} {mode:?}: {got:?}");
            }
            // The functions are called what the WAT calls them, also where
            // binaryen took the unused import before them out
            let names: Vec<&str> = stack.iter().map(|frame| frame.func_name().unwrap()).collect();
            assert_eq!(names.last(), Some(name), "{mode:?}");
            if names.len() > 1 {
                let inner = ["inner", "at<", "shapes$ratio", "shapes$shared<", "counted.add"];
                assert!(inner.iter().any(|inner| names[0].starts_with(inner)), "{names:?} {mode:?}");
            }
        }
    }
}

// What holds of a map is held of each: `wrong`, in src/maps.rs, and that the
// module is the one that is made with no map asked for
#[test]
fn every_module_has_a_map_of_all_its_code() {
    let cases = all_cases(&repo_root()).expect("the spec reads");
    let (one, two) = std::thread::scope(|threads| {
        let half = |part: usize| check(cases.iter().skip(part).step_by(2), 1, None);
        let other = threads.spawn(move || half(1));
        (half(0), other.join().unwrap())
    });
    assert_eq!([one.lines, two.lines].concat(), Vec::<String>::new());
    assert!(one.maps + two.maps > 2500, "{} maps", one.maps + two.maps);
    // (what has none is what the compiler adds: the helpers of its tests)
    let (placed, nowhere) = (one.placed + two.placed, one.nowhere + two.nowhere);
    assert!(nowhere * 1000 < placed, "{nowhere} instructions of {} have no place", placed + nowhere);
}

/// What a map gives of the program of the test below: the line and the
/// column of each instruction. A condition is where it starts and so is the
/// branch on it, a call is at its name, and what goes on on the line of a
/// call goes on from there; what is on another line than its statement is
/// at its operator, and what a statement writes to is where that starts.
const PLACES: &str = "\
1:29 local.get 0
1:29 i32.const 2
1:31 i32.div_u

4:3 local.get 0
4:3 local.set 2
5:3 block ;; label = @1
5:3 loop ;; label = @2
5:9 local.get 2
5:9 i32.const 3
5:9 i32.gt_u
5:3 i32.eqz
5:3 br_if 1 (;@1;)
6:5 local.get 2
6:5 local.get 2
6:13 call $half
6:13 local.get 2
6:13 i32.const 2
6:13 i32.mul
6:13 i32.add
7:9 local.get 1
7:9 i32.load
7:11 i32.const 5
7:11 i32.mul
6:5 i32.add
6:5 i32.sub
6:5 local.set 2
8:8 local.get 2
8:8 i32.const 7
8:8 i32.eq
8:8 if ;; label = @3
8:20 br 2 (;@1;)
5:3 br 0 (;@2;)
10:3 local.get 2

3:8 local.get 1
3:8 i32.eqz
3:8 local.get 1
3:8 i64.extend_i32_u
3:8 i64.const 4
3:8 i64.add
3:8 memory.size
3:8 i64.extend_i32_u
3:8 i64.const 16
3:8 i64.shl
3:8 i64.gt_u
3:8 i32.or
3:8 if ;; label = @1
3:8 unreachable
3:8 local.get 0
3:8 local.get 1
3:8 call $f

14:14 local.get 0
14:14 i32.const 1
14:14 i32.gt_u
14:14 if (result i32) ;; label = @1
15:5 i32.const 1
15:5 return
16:5 local.get 0
16:5 call $half
16:5 drop
14:11 unreachable
17:12 local.get 0
14:3 local.set 1
18:3 local.get 1

22:30 local.get 0

25:3 local.get 0
25:11 call $at
25:11 local.set 1
26:3 local.get 1
26:3 i32.const 4
26:3 i32.add
27:8 local.get 0
27:8 i32.const 3
27:8 i32.and
26:3 i32.add
26:3 local.get 1
26:3 i32.const 4
26:3 i32.add
27:8 local.get 0
27:8 i32.const 3
27:8 i32.and
26:3 i32.add
26:3 i32.load8_u
26:3 i32.const 1
26:3 i32.add
26:3 i32.store8
29:6 local.get 1
29:6 i32.const 4
29:6 i32.add
29:10 local.get 0
29:10 i32.const 3
29:10 i32.and
28:3 i32.add
28:3 i32.const 2
28:3 i32.store8
31:6 local.get 1
31:6 i32.const 4
31:6 i32.add
30:3 local.set 2
32:3 local.get 2
32:3 i32.const 3
32:3 i32.store8

36:6 local.get 0
36:6 if (result i32) ;; label = @1
36:10 i32.const 12
37:10 i32.const 24

40:3 local.get 0
40:3 i32.const 7
40:6 i32.div_u
41:5 i32.const 6
41:5 i32.rem_u

42:33 local.get 0
42:33 call $turned<6>";

// The rules of a place, one by one
#[test]
fn each_instruction_has_the_place_of_what_it_is_for() {
    let text = "\
func half(n: u32) -> u32 => n / 2

export func f(n: u32, p: *u32) -> u32 {
  let left = n
  while left > 3 {
    left -= half(left) + left * 2 +
      p.* * 5
    if left == 7 { break }
  }
  return left
}

export func g(n: u32) -> u32 {
  let v = if n > 1 {
    return 1
    half(n)
  } else { n }
  return v
}

type P = (n: u32, m: [4]u8)
func at(n: u32) -> *mut P => n as *mut P

export func h(n: u32) {
  let p = at(n)
  p.m
    [n & 3] += 1
  p
    .m[n & 3] = 2
  let m = &p
    .m
  m[0] = 3
}

export func s(c: bool) -> *[]u8 =>
  if c { &\"ab\" }
  else { &(\"cde\") }

func turned(comptime n: u32, x: u32) -> u32 =>
  (x / (n + 1))
    % n
export func t(x: u32) -> u32 => turned(6, x)
";
    let (_, mapped) = built(&sources(&[("/app/a.ents", text)]), None, Options::default());
    let (map, printed) = (read(&mapped.map).unwrap(), printed(&mapped.wasm));
    let code = functions(&mapped.wasm).unwrap();
    let listed = code.iter().map(|function| {
        let lines = function.named().map(|i| format!("{} {}", map.at(i.at).unwrap().trim_start_matches("../a.ents:"), printed[&i.at]));
        lines.collect::<Vec<_>>().join("\n")
    });
    assert_eq!(listed.collect::<Vec<_>>().join("\n\n"), PLACES);
}

/// The places of the traps of a module, function by function, of those that
/// have any.
fn traps(mapped: &Mapped) -> Vec<Vec<String>> {
    let map = read(&mapped.map).unwrap();
    let of = |function: &encantis_cli::code::Function| -> Vec<String> {
        let traps = function.named().filter(|i| mapped.wasm[i.at] == 0);
        traps.map(|i| map.at(i.at).unwrap()).collect()
    };
    functions(&mapped.wasm).unwrap().iter().map(of).filter(|traps| !traps.is_empty()).collect()
}

#[test]
fn a_checked_host_boundary_is_at_the_declaration_it_is_of() {
    let text = "import \"e\" \"f\" func f() -> u8\nexport func g(x: u8) -> u8 => x\nexport func h() -> u8 => f()\n";
    let program = sources(&[("/app/host.ents", text)]);
    let (_, mapped) = built(&program, None, Options { check_host: true, ..Options::default() });
    assert_eq!(traps(&mapped), [["../host.ents:1:12"], ["../host.ents:2:8"]]);
}
