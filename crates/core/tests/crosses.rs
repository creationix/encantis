//! What the host is told of each export (`crosses`). What `ents lib` makes
//! of it is held to the released command by `crates/cli/tests/parity.rs`.

use encantis_core::crosses::{shared, Branded, Held, Range, Shared, Side};
use encantis_core::{compile, Options};

#[test]
fn each_export_with_its_ranges_and_brands() {
    let source = r#"type Size = (w: u32#100, h: u32#100)
type Id = brand u32
type Node = (v: u8#4, next: ?*Node, all: []Node)
enum Shape { Dot, Circle(r: u8#16), Box(s: Size, at: *u16#9) }

export "g" global size: Size = (1, 2)
export "q" func area(s: Size, k: [2]u8#3, p: [2]*u8#5) -> u32 => s.w * s.h + k[1]
func own(i: u32#9) -> u32 => i
export func first(xs: []u32#6, id: Id) -> Id => id
export func both(n: *Node, m: *Node, s: Shape) -> (n: u32#6, id: Id) => (1, 2 as Id)
export func plain(x: u32) -> (y: u64) => x
export func one() -> (n: u32#6) => 3
test "none of these" { assert own(1) == 1 }
"#;
    let compiled = compile(source, Options { tests: true, ..Options::default() });
    assert!(compiled.diagnostics.is_empty(), "{:?}", compiled.diagnostics);
    let range = |path: &str, ty: &str, most: u64, side: Side, at: &[u32], memory: bool| Range {
        path: path.to_string(),
        ty: ty.to_string(),
        most,
        side,
        at: at.to_vec(),
        memory,
    };
    let func = |name: &str, takes: &[Option<&str>], gives: &[Option<&str>], ranges: Vec<Range>| {
        let brand = |name: &str| Branded { name: name.to_string(), file: "main.ents".to_string() };
        let brands = |all: &[Option<&str>]| all.iter().map(|name| name.map(brand)).collect();
        Shared { name: name.to_string(), from: None, held: Held::Func { takes: brands(takes), gives: brands(gives) }, ranges }
    };
    let id = Some("Id");
    assert_eq!(
        shared(&compiled.program),
        [
            Shared {
                name: "g".to_string(),
                from: None,
                held: Held::Global(vec!["g_w".to_string(), "g_h".to_string()]),
                ranges: vec![
                    range("g.w", "u32#100", 99, Side::Global, &[0], false),
                    range("g.h", "u32#100", 99, Side::Global, &[1], false),
                ],
            },
            func(
                "q",
                &[None; 6],
                &[None],
                vec![
                    range("s.w", "u32#100", 99, Side::Taken, &[0], false),
                    range("s.h", "u32#100", 99, Side::Taken, &[1], false),
                    range("k[*]", "u8#3", 2, Side::Taken, &[2, 3], false),
                    range("p[*].*", "u8#5", 4, Side::Taken, &[4, 5], true),
                ],
            ),
            func("first", &[None, None, id], &[id], vec![range("xs[*]", "u32#6", 5, Side::Taken, &[0], true)]),
            // (a type is gone through once, by the first path to it)
            func(
                "both",
                &[None; 6],
                &[None, id],
                vec![
                    range("n.*.v", "u8#4", 3, Side::Taken, &[0], true),
                    range("s.Circle.r", "u8#16", 15, Side::Taken, &[3], false),
                    range("s.Box.s.w", "u32#100", 99, Side::Taken, &[3], false),
                    range("s.Box.s.h", "u32#100", 99, Side::Taken, &[4], false),
                    range("s.Box.at.*", "u16#9", 8, Side::Taken, &[5], true),
                    range("result.n", "u32#6", 5, Side::Given, &[0], false),
                ],
            ),
            func("plain", &[None], &[None], vec![]),
            func("one", &[], &[None], vec![range("result.n", "u32#6", 5, Side::Given, &[0], false)]),
        ]
    );
}
