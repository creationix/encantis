//! What a brand costs: nothing (docs/design/rust-compiler.md).

use encantis_tools::run::{bytes_of, run_tests};

fn built(source: &str) -> Vec<u8> {
    bytes_of(source, true, false).expect("it is built")
}

/// A brand is checked and then gone: a program with brands is the bytes
/// of the same program with each brand the type it is of (reference 2.13).
#[test]
fn a_program_with_brands_is_the_bytes_of_the_program_without() {
    let program = |rope: &str, flag: &str, pair: &str, ids: &str, shade: &str, real: &str| {
        // (a struct is made by its constructor, and a brand of one with `as`)
        let made = if pair.is_empty() { "Pair(n, n)" } else { "(n, n) as Pair" };
        format!(
            "enum Color {{ Red, Green, Grey(l: u8) }}\n\
             type RopeId = {rope}u32\ntype Flag = {flag}bool\ntype Pair = {pair}(a: u32, b: u32)\n\
             type Ids = {ids}[3]u32\ntype Shade = {shade}Color\ntype Real = {real}f64\n\
             type Rope = (id: RopeId, on: Flag, at: Pair)\n\
             global next: RopeId = 1\n\
             def first = 7 as RopeId\n\
             func after(r: RopeId) -> RopeId => (r as u32 + 1) as RopeId\n\
             func sum(p: Pair) -> u32 => p.a + p.b\n\
             func light(s: Shade) -> u8 => if let Grey(l) = s {{ l }} elif let Red = s {{ 1 }} else {{ 0 }}\n\
             export func rope(n: u32, c: bool) -> u32 {{\n  \
               let r = n as RopeId\n  \
               let g: Flag = true\n  \
               let h = c as Flag\n  \
               let p: Pair = (1, 2)\n  \
               let q = {made}\n  \
               let i: Ids = [1, 2, 3]\n  \
               let made: Rope = (after(r), h, q)\n  \
               next = if r == first || g == h {{ made.id }} else {{ max(r, 3) }}\n  \
               i[1] = sum(made.at)\n  \
               let pairs = [(3, 4), q]\n  \
               let t = if c {{ q }} else {{ (5, 6) }}\n  \
               return (next as u32) + i[1] + sum(p) + (min(r, first) as u32) + sum(pairs[0]) + sum(t)\n\
             }}\n\
             export func shade(x: Real) -> f64 {{\n  \
               let s = Grey(9) as Shade\n  \
               let y: Real = 1.5\n  \
               return if x < y {{ x as f64 }} else {{ light(s) to f64 }}\n\
             }}\n\
             test \"brands\" {{\n  assert rope(4, true) == 5 + 8 + 3 + 4 + 7 + 8\n  assert shade(2.5) == 9.0\n}}\n"
        )
    };
    let branded = program("brand ", "brand ", "brand ", "brand ", "brand ", "brand ");
    let plain = program("", "", "", "", "", "");
    // (a test build writes where each assert is, so the module without
    // its tests is compared, and the tests are run)
    let module = |source: &str| bytes_of(source, false, false).expect("it is built");
    assert_eq!(module(&branded), module(&plain));
    assert_eq!(run_tests(&built(&branded)), Ok(1));
    // (and each brand alone)
    for only in 0..6 {
        let brand = |i: usize| if i == only { "brand " } else { "" };
        let one = program(brand(0), brand(1), brand(2), brand(3), brand(4), brand(5));
        assert_eq!(module(&one), module(&plain), "brand {only}");
    }
}
