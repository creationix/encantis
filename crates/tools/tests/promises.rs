//! What a cast says of an address of data is looked at wherever the cast is
//! written: also where the value around it is put down as the number it comes
//! to, in every way that one is, and wherever that number is wanted.

use encantis_tools::run::bytes_of;

/// Two casts of an address, one that is wrong, what is said of it, and the
/// same one where it holds.
const CASTS: [(&str, &str, &str); 2] = [
    (r#"("a" as u32) as u32#8"#, r#"cannot cast ("a" as u32) to u32#8: it is "#, r#"("a" as u32) as u32#80"#),
    (r#"(("a" as u32) * 0) as *u8"#, "to *u8: a plain pointer is never 0", r#"(("a" as u32) * 2) as *u8"#),
];

/// What a number may be a part of, `$`, and the whole still be a constant.
const FORMS: [&str; 41] = [
    "$",
    "($)",
    "$ + 5",
    "$ * 0",
    "(-($ as i32)) as u32",
    "~$",
    "$ << 1",
    "1:u32 << $",
    "min($, 5)",
    "max(0, $)",
    "min($, 5) + 0",
    "abs($ as i32) as u32",
    "($ as u8) as u32",
    "($:u32)",
    "($ as u32#9) as u32",
    "(($ to f32) * 2.0) to u32",
    "copysign($ to f32, 1.0) to u32",
    "min($ to f32, 2.0) to u32",
    "(((0x7fc00001:u32) asbits f32) + ($ to f32)) asbits u32",
    "sizeof([$]u8)",
    "($, 0:u32).0",
    "(0:u32, $).1",
    "(0:u32, $).0",
    "(a: $, b: 0:u32).a",
    "(a: $, b: 0:u32).b",
    "(($, 1:u32), 2:u32).0.1",
    "(($, 1:u32), 2:u32).1",
    "(1, $).0 + 0:u32",
    "[$].len",
    "[$, 2:u32].len",
    "[$ * 2].len",
    "[$; 3].len",
    "[0:u8; $].len",
    "[[$], [0]].len",
    "($, [1:u8]).1.len",
    "([1:u8], $).0.len",
    "(&[$]).len",
    "(&[1, $]).len",
    "(&[&[$]]).len",
    "(&[$]:[]u32).len",
    "(\"abc\", $).0.len",
];

/// Where the number is wanted.
const PLACES: [&str; 9] = [
    "def n = $\nexport func f() -> u32 => n",
    "def n = $\nexport func f() -> u32 => 1",
    "global n: u32 = $\nexport func f() -> u32 => n",
    "data n = [($) as u32]\nexport func f() -> u32 => n[0]",
    "type T = [(($) & 7) + 1]u8\nexport func f(p: *T) -> u8 => p[0]",
    "export func f() -> u32 => $",
    "export func f(x: u32) -> u32 {\n  let n = $\n  return n + x\n}",
    "export func f(x: u32) -> u32 {\n  let (_, y) = ($, x)\n  return y\n}",
    "func g(comptime n: u32, x: u32) -> u32 => n + x\nexport func f(x: u32) -> u32 => g($, x)",
];

#[test]
fn what_a_cast_says_of_an_address_is_looked_at_in_every_form() {
    encantis_cli::with_stack(|| {
        let mut wrong = Vec::new();
        for (cast, said, right) in CASTS {
            for form in FORMS {
                for place in PLACES {
                    let program = |cast: &str| {
                        let number = form.replace('$', &format!("[{cast}].len"));
                        format!("data d = mut [7:u8; 20]\n{}\n", place.replace('$', &number))
                    };
                    for tests in [true, false] {
                        match bytes_of(&program(cast), tests, false) {
                            Err(why) if why.matches(said).count() == 1 => {}
                            found => wrong.push(format!("{}gives {:?}", program(cast), found.map(|_| "a module"))),
                        }
                        // (and nothing else of the program is refused)
                        if let Err(why) = bytes_of(&program(right), tests, false) {
                            wrong.push(format!("{}is refused: {why}", program(right)));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
    });
}
