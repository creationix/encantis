//! The flag `--check-host` of the command line, before the file or after
//! it: the module is another one, whose function checks what it is given.

use std::process::Command;

/// What `ents` prints for a source, with these arguments and `FILE` among
/// them for where it is.
fn ents(name: &str, source: &str, args: &[&str]) -> String {
    let file = std::env::temp_dir().join(format!("ents-{name}-{}.ents", std::process::id()));
    std::fs::write(&file, source).expect("a file to compile");
    let args = args.iter().map(|&arg| if arg == "FILE" { file.as_os_str() } else { arg.as_ref() });
    let output = Command::new(env!("CARGO_BIN_EXE_ents")).args(args).output().expect("ents runs");
    std::fs::remove_file(&file).expect("the file is still there");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    String::from_utf8(output.stdout).expect("text")
}

#[test]
fn check_host_is_taken_before_the_file_and_after_it() {
    let source = "export func f(n: u8) -> u32 => n\ntest \"inside\" { assert f(3) == 3 }\n";
    let plain = ents("plain", source, &["compile", "FILE"]);
    assert!(plain.contains(r#"(export "f" (func $f))"#), "{plain}");
    for args in [["compile", "--check-host", "FILE"], ["compile", "FILE", "--check-host"]] {
        let checked = ents("checked", source, &args);
        assert!(checked.contains("(i32.gt_u (local.get 0) (i32.const 255))"), "{checked}");
        assert!(checked.contains(r#"(export "f" (func $f%entry))"#), "{checked}");
    }
    ents("tests", source, &["test", "--check-host", "FILE"]);
}
