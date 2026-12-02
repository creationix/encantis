use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The compiler recurses as deep as the source nests (crates/PORTING.md):
    // the whole command runs on a thread with a large stack, which is only
    // address space until it is used.
    let stack = if cfg!(target_pointer_width = "64") { 1 << 30 } else { 256 << 20 };
    let command = std::thread::Builder::new().name("encantis".to_string()).stack_size(stack).spawn(move || encantis_cli::cli::main(&args));
    let code = match command.map(|thread| thread.join()) {
        Ok(Ok(code)) => code,
        // A panic: its message is printed already
        Ok(Err(_)) => 101,
        Err(e) => {
            eprintln!("Error: cannot start the command's thread: {e}");
            1
        }
    };
    let _ = std::io::stdout().flush();
    std::process::exit(code);
}
