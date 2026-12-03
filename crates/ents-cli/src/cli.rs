//! `ents check | compile | wasm | test <file.ents>`: the new compiler's
//! command. Its output is the port's (`encantis`), so the two can be
//! compared line for line.

use std::io::Write;

use ents_driver::{analyse, build, BuildOptions, Problem, StartRule};

const USAGE: &str = "usage: ents <command> <file.ents> [-o <out>]

commands:
  check     report the module's errors
  compile   print the module as WAT (to <out> with -o)
  wasm      write the module's binary to <out>
  test      run the module's tests
";

fn report(path: &str, problems: &[Problem]) {
    let mut err = std::io::stderr().lock();
    for p in problems {
        let _ = writeln!(err, "{path}:{}:{}: {}", p.line, p.col, p.message);
    }
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

/// Runs the command; the exit code
pub fn main(args: &[String]) -> i32 {
    let mut positional = Vec::new();
    let mut out: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                out = args.get(i).cloned();
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return 0;
            }
            a => positional.push(a.to_string()),
        }
        i += 1;
    }
    let (Some(command), Some(path)) = (positional.first(), positional.get(1)) else {
        eprint!("{USAGE}");
        return 2;
    };
    let text = match read(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    match command.as_str() {
        "check" => {
            let a = analyse(&text, StartRule::Module);
            report(path, &a.problems);
            i32::from(a.has_errors())
        }
        "compile" | "wasm" => {
            let a = analyse(&text, StartRule::Module);
            let compiled = match build(&a, BuildOptions::default()) {
                Ok(c) => c,
                Err(problems) => {
                    report(path, &problems);
                    return 1;
                }
            };
            if command == "wasm" {
                let Some(out) = out else {
                    eprintln!("wasm needs -o <file.wasm>");
                    return 2;
                };
                if let Err(e) = std::fs::write(&out, &compiled.wasm) {
                    eprintln!("{out}: {e}");
                    return 1;
                }
                return 0;
            }
            let wat = match ents_driver::to_wat(&compiled.wasm) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("{e}");
                    return 1;
                }
            };
            match out {
                Some(out) => {
                    if let Err(e) = std::fs::write(&out, wat) {
                        eprintln!("{out}: {e}");
                        return 1;
                    }
                }
                None => print!("{wat}"),
            }
            0
        }
        "test" => test(path, &text),
        other => {
            eprintln!("unknown command '{other}'\n{USAGE}");
            2
        }
    }
}

#[cfg(feature = "run")]
fn test(path: &str, text: &str) -> i32 {
    use crate::test_host::{create_test_host, engine_with_stack, message_of};
    use wasmtime::{Module, Val};

    let a = analyse(text, StartRule::Module);
    let compiled = match build(&a, BuildOptions { tests: true }) {
        Ok(c) => c,
        Err(problems) => {
            report(path, &problems);
            return 1;
        }
    };
    let engine = match engine_with_stack(Some(2 << 20)) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("{}", message_of(&e));
            return 1;
        }
    };
    let module = match Module::new(&engine, &compiled.wasm) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{}", message_of(&e));
            return 1;
        }
    };
    // The tests of a file run in the order they are written, on one
    // instance: what one leaves in memory and globals the next sees
    // (reference 12)
    let mut host = match create_test_host(&engine, &module, None, &[]) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("{}", message_of(&e));
            return 1;
        }
    };
    let instance = match host.instantiate(&module) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("the module did not start: {}", message_of(&e));
            return 1;
        }
    };
    let (mut passed, mut failed) = (0, 0);
    for (export, title) in &compiled.tests {
        host.store.data_mut().failed_offset = -1;
        let outcome = match instance.get_func(&mut host.store, export) {
            Some(func) => {
                let mut results = vec![Val::I32(0); func.ty(&host.store).results().len()];
                let r = func.call(&mut host.store, &[], &mut results);
                Ok((r, host.store.data().failed_offset))
            }
            None => Err(wasmtime::Error::msg(format!("no export {export}"))),
        };
        match outcome {
            Ok((Ok(()), _)) => {
                passed += 1;
                println!("  pass: {title}");
            }
            Ok((Err(e), offset)) => {
                failed += 1;
                println!("  FAIL: {title}");
                if offset >= 0 {
                    let lc = a.lines.line_col(offset as u32);
                    let line = a.lines.line_text(lc.line).trim();
                    println!("         {path}:{}: {line}", lc.line);
                } else {
                    println!("         {}", message_of(&e));
                }
            }
            Err(e) => {
                failed += 1;
                println!("  FAIL: {title}\n         {}", message_of(&e));
            }
        }
    }
    println!("\n{passed} passed, {failed} failed");
    i32::from(failed > 0)
}

#[cfg(not(feature = "run"))]
fn test(_path: &str, _text: &str) -> i32 {
    eprintln!("ents was built without the `run` feature: it cannot run tests");
    1
}
