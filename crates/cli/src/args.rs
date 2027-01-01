//! The command's arguments, read as the released command reads them: a
//! command, then flags and a file in any order. `lexopt` splits them, so
//! `--checks=bounds` and `-oout.wasm` are read too.

use lexopt::{Arg, Parser};

use crate::clib::Checks;
use crate::optimize::Mode;
use crate::COMMAND;

/// What was asked for.
#[derive(Debug, Default)]
pub struct Args {
    pub command: String,
    /// The file, as it was written
    pub input: Option<String>,
    /// Every argument that is no flag, the file first: `test` and `fmt` take several
    pub files: Vec<String>,
    /// For `run`: what follows the file, which is the program's
    pub rest: Vec<String>,
    pub output: Option<String>,
    pub json: bool,
    pub optimize: Option<Mode>,
    pub strict_opt: bool,
    pub debug: bool,
    pub check_host: bool,
    /// `test --test-proofs`: this command's own
    pub test_proofs: bool,
    pub size: bool,
    pub functions: bool,
    pub source_map: bool,
    /// The build to compare with: the flag that names it, `--compare` or
    /// `--expect`, and the file
    pub other: Option<(&'static str, String)>,
    pub checks: Checks,
    pub name: Option<String>,
    pub only: Vec<String>,
    pub wasm2c: Option<String>,
    pub wasm2c_runtime: Option<String>,
    pub help: bool,
    /// `fmt --check`
    pub check: bool,
    /// The first flag given that this compiler does not have yet
    pub waits: Option<&'static str>,
}

/// Every flag of the released command, for the nearest to one there is none
/// of. (`--check` is `fmt`'s, and `--test-proofs` this command's own.)
const FLAGS: [&str; 22] = [
    "--check-host",
    "--checks",
    "--compare",
    "--debug",
    "--expect",
    "--functions",
    "--help",
    "--json",
    "--name",
    "--only",
    "--optimize",
    "--release",
    "--size",
    "--source-map",
    "--start",
    "--strict-opt",
    "--unchecked",
    "--wasm2c",
    "--wasm2c-runtime",
    "-O",
    "-o",
    "-s",
];

/// The flags that take a value
const TAKES: [&str; 10] = ["--checks", "--compare", "--expect", "--name", "--only", "--start", "--wasm2c", "--wasm2c-runtime", "-o", "-s"];

/// How many characters are put in, taken out or replaced to make one text
/// of the other.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut next = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            next[j] = if a[i - 1] == b[j - 1] { row[j - 1] } else { 1 + row[j].min(next[j - 1]).min(row[j - 1]) };
        }
        row = next;
    }
    row[b.len()]
}

/// The error for a flag there is none of, which names the nearest.
fn unknown_flag(flag: &str, command: &str) -> String {
    let (name, value) = match flag.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (flag, None),
    };
    let own = match command {
        "fmt" => Some("--check"),
        "test" => Some("--test-proofs"),
        _ => None,
    };
    let flags = own.into_iter().chain(FLAGS);
    let (nearest, distance) =
        flags.map(|f| (f, edit_distance(name, f))).reduce(|a, b| if b.1 < a.1 { b } else { a }).expect("there are flags");
    // (any two short ones are near)
    let near = distance <= if name.chars().count() > 3 { 2 } else { 0 };
    let hint = match (near, value) {
        (true, Some(value)) if !value.is_empty() && TAKES.contains(&nearest) => format!("did you mean {nearest} {value}?"),
        (true, _) => format!("did you mean {nearest}?"),
        (false, _) => format!("{COMMAND} --help lists them"),
    };
    format!("there is no flag {flag}: {hint}")
}

/// The arguments after the program's name, or the sentence that says what
/// is wrong with them.
pub fn parse(args: Vec<String>) -> Result<Args, String> {
    let mut out = Args { command: args.first().cloned().unwrap_or_default(), ..Args::default() };
    let command = out.command.clone();
    let mut parser = Parser::from_args(args.into_iter().skip(1));
    // The value after a flag, or an error that names the flag
    fn value(parser: &mut Parser, flag: &str) -> Result<String, String> {
        match parser.value().ok().and_then(|v| v.into_string().ok()) {
            Some(value) if !value.starts_with('-') => Ok(value),
            _ => Err(format!("{flag} requires a value")),
        }
    }
    loop {
        let arg = match parser.next() {
            Ok(Some(arg)) => arg,
            Ok(None) => break,
            // (a value given to a flag that takes none: --json=1)
            Err(lexopt::Error::UnexpectedValue { option, value }) => {
                return Err(unknown_flag(&format!("{option}={}", value.to_string_lossy()), &command))
            }
            Err(e) => return Err(e.to_string()),
        };
        match arg {
            Arg::Short('o') => {
                // (a flag after -o is a missing file name, not the file: -o --help)
                match parser.value().ok().and_then(|v| v.into_string().ok()) {
                    Some(file) if !file.is_empty() && !file.starts_with("--") => out.output = Some(file),
                    _ => return Err("-o requires an output file".to_string()),
                }
            }
            Arg::Long("json") => out.json = true,
            Arg::Short('O') | Arg::Long("optimize") => out.optimize = out.optimize.or(Some(Mode::Optimize)),
            Arg::Long("release") => out.optimize = Some(Mode::Release),
            Arg::Long("debug") => out.debug = true,
            Arg::Long("check-host") => out.check_host = true,
            Arg::Long("strict-opt") => out.strict_opt = true,
            Arg::Long("size") => out.size = true,
            Arg::Long("functions") => out.functions = true,
            Arg::Long("source-map") => out.source_map = true,
            Arg::Long(flag @ ("compare" | "expect")) => {
                let flag = if flag == "compare" { "--compare" } else { "--expect" };
                match &out.other {
                    Some((other, _)) if *other == flag => return Err(format!("{flag} takes one file")),
                    Some(_) => return Err("--expect compares too: give one of --compare and --expect".to_string()),
                    None => out.other = Some((flag, value(&mut parser, flag)?)),
                }
            }
            Arg::Long("help") => out.help = true,
            Arg::Long("checks") => {
                let mode = value(&mut parser, "--checks")?;
                out.checks = Checks::named(&mode).ok_or_else(|| format!("--checks is one of {}, not {mode}", Checks::NAMES.join(", ")))?;
            }
            Arg::Long("name") => out.name = Some(value(&mut parser, "--name")?),
            Arg::Long("only") => {
                // (any text can be a test's name, also one that begins with -)
                match parser.value().ok().and_then(|v| v.into_string().ok()) {
                    Some(name) => out.only.push(name),
                    None => return Err("--only requires a test's name".to_string()),
                }
            }
            Arg::Long("wasm2c") => out.wasm2c = Some(value(&mut parser, "--wasm2c")?),
            Arg::Long("wasm2c-runtime") => out.wasm2c_runtime = Some(value(&mut parser, "--wasm2c-runtime")?),
            // What the released command has and this one waits for: each is
            // read as it is there, and refused once all are read
            Arg::Long("unchecked") => out.waits = out.waits.or(Some("--unchecked")),
            Arg::Short('s') | Arg::Long("start") => {
                if parser.value().ok().and_then(|v| v.into_string().ok()).is_none_or(|rule| rule.starts_with('-')) {
                    return Err("-s/--start requires a rule name".to_string());
                }
                out.waits = out.waits.or(Some("-s"));
            }
            Arg::Long("check") if command == "fmt" => out.check = true,
            Arg::Long("test-proofs") if command == "test" => out.test_proofs = true,
            // (an editor gives lsp flags of its own, such as --stdio)
            Arg::Long(_) | Arg::Short(_) if command == "lsp" => drop(parser.optional_value()),
            Arg::Long(flag) => {
                let flag = flag.to_string();
                let flag = match parser.optional_value() {
                    Some(value) => format!("--{flag}={}", value.to_string_lossy()),
                    None => format!("--{flag}"),
                };
                return Err(unknown_flag(&flag, &command));
            }
            Arg::Short(flag) => return Err(unknown_flag(&format!("-{flag}"), &command)),
            Arg::Value(file) => {
                let file = file.to_string_lossy().into_owned();
                out.input.get_or_insert_with(|| file.clone());
                out.files.push(file);
                // For run, all that follows the file is the program's
                if command == "run" {
                    let rest = parser.raw_args().map_err(|e| e.to_string())?;
                    out.rest = rest.map(|arg| arg.to_string_lossy().into_owned()).collect();
                    break;
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Args, String> {
        parse(line.split(' ').map(String::from).collect())
    }

    #[test]
    fn flags_and_the_file_come_in_any_order() {
        let args = read("wasm -O a.ents -o out.wasm --size --json").unwrap();
        assert_eq!((args.command.as_str(), args.input.as_deref(), args.output.as_deref()), ("wasm", Some("a.ents"), Some("out.wasm")));
        assert_eq!((args.optimize, args.size, args.json), (Some(Mode::Optimize), true, true));
        // (--release wins over -O, wherever it is)
        assert_eq!(read("wasm --release -O a.ents").unwrap().optimize, Some(Mode::Release));
        assert_eq!(read("wasm -O --release a.ents").unwrap().optimize, Some(Mode::Release));
    }

    #[test]
    fn a_flag_there_is_none_of_names_the_nearest() {
        let said = |line: &str| read(line).unwrap_err();
        assert_eq!(said("check a.ents --frob"), "there is no flag --frob: ents --help lists them");
        assert_eq!(said("check a.ents --chekcs"), "there is no flag --chekcs: did you mean --checks?");
        assert_eq!(said("check a.ents --chekcs=bounds"), "there is no flag --chekcs=bounds: did you mean --checks bounds?");
        assert_eq!(said("check a.ents --jsno"), "there is no flag --jsno: did you mean --json?");
        assert_eq!(said("check a.ents --json=1"), "there is no flag --json=1: did you mean --json?");
        assert_eq!(said("check a.ents -x"), "there is no flag -x: ents --help lists them");
        assert_eq!(said("fmt a.ents --chec"), "there is no flag --chec: did you mean --check?");
    }

    #[test]
    fn a_flag_that_takes_a_value_asks_for_it() {
        let said = |line: &str| read(line).unwrap_err();
        assert_eq!(said("wasm a.ents -o"), "-o requires an output file");
        assert_eq!(said("wasm a.ents -o --size"), "-o requires an output file");
        assert_eq!(said("lib a.ents --checks"), "--checks requires a value");
        assert_eq!(said("lib a.ents --checks -o"), "--checks requires a value");
        assert_eq!(said("lib a.ents --checks foo"), "--checks is one of auto, guard, bounds, none, not foo");
        assert_eq!(said("lib a.ents --name"), "--name requires a value");
        assert_eq!(said("test a.ents --only"), "--only requires a test's name");
        assert_eq!(read("test a.ents --only -x --only y").unwrap().only, ["-x", "y"]);
        assert_eq!(read("lib a.ents --checks=none").unwrap().checks, Checks::None);
    }

    #[test]
    fn what_follows_the_file_of_run_is_the_programs() {
        let args = read("run a.wasm --help -o x").unwrap();
        assert_eq!((args.input.as_deref(), args.help, args.output), (Some("a.wasm"), false, None));
        assert_eq!(args.rest, ["--help", "-o", "x"]);
        assert!(read("run --help a.wasm").unwrap().help);
    }

    #[test]
    fn a_flag_that_waits_is_read_and_remembered() {
        let args = read("check a.ents --start Expr --unchecked").unwrap();
        assert_eq!((args.input.as_deref(), args.waits), (Some("a.ents"), Some("-s")));
    }

    #[test]
    fn one_file_is_compared_with() {
        let args = read("wasm --compare old.wasm a.ents --source-map --functions").unwrap();
        assert_eq!((args.input.as_deref(), args.other), (Some("a.ents"), Some(("--compare", "old.wasm".to_string()))));
        assert!(args.source_map && args.functions);
        let said = |line: &str| read(line).unwrap_err();
        assert_eq!(said("wasm a.ents --compare"), "--compare requires a value");
        assert_eq!(said("wasm a.ents --expect x --expect y"), "--expect takes one file");
        assert_eq!(said("wasm a.ents --expect x --compare y"), "--expect compares too: give one of --compare and --expect");
    }

    #[test]
    fn the_distance_between_two_names() {
        assert_eq!(edit_distance("--chekcs", "--checks"), 2);
        assert_eq!(edit_distance("", "-o"), 2);
        assert_eq!(edit_distance("-O", "-o"), 1);
    }
}
