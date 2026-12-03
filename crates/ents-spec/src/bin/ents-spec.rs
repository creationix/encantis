//! `ents-spec [--failures [filter]]`: cases of the spec passing per chapter,
//! run from the repository's root. `ents-spec --diff [path/to/encantis]`:
//! the modules the new compiler takes whole, given to the port's command as
//! well, and where the two disagree.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = std::env::current_dir().unwrap_or_default();
    if args.first().map(String::as_str) == Some("--diff") {
        let encantis = std::path::PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "target/debug/encantis".to_string()));
        #[cfg(feature = "run")]
        let runner = ents_spec::host_runner();
        #[cfg(feature = "run")]
        let result = ents_spec::differential(&root, &encantis, Some(runner.as_ref()));
        #[cfg(not(feature = "run"))]
        let result = ents_spec::differential(&root, &encantis, None);
        match result {
            Ok((compared, disagree)) => {
                for d in &disagree {
                    println!("{d}\n");
                }
                println!("{} of {compared} modules the new compiler takes whole: the port and it disagree", disagree.len());
                std::process::exit(i32::from(!disagree.is_empty()));
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
    }
    #[cfg(feature = "run")]
    let runner = ents_spec::host_runner();
    #[cfg(feature = "run")]
    let report = ents_spec::run_all(&root, Some(runner.as_ref()));
    #[cfg(not(feature = "run"))]
    let report = ents_spec::run_all(&root, None);
    if args.first().map(String::as_str) == Some("--failures") {
        let filter = args.get(1).cloned().unwrap_or_default();
        for (file, case, outcome) in &report.results {
            if let Err(m) = outcome {
                let name = case.name(file);
                let chapter = format!("{file}: {}", case.chapter);
                if name.contains(&filter) || m.contains(&filter) || chapter.contains(&filter) {
                    println!("{name} (in \"{}\")\n  {}\n", case.section, m.replace('\n', "\n  "));
                }
            }
        }
    }
    for e in &report.file_errors {
        println!("{e}");
    }
    print!("{}", report.table());
}
