// The language server over stdin and stdout, for an editor or an agent that
// starts it as a command (`encantis lsp`) rather than as VS Code's extension.
// It reads what it is not given from disk: the files a document imports,
// and the workspace's .ents files, which it finds in the folders the client
// names when it starts.

use std::io::{BufRead, BufReader, Read, Write};

use serde_json::Value;

use crate::rpc::{Answer, FoundFiles, Host};
use crate::serve::Server;
use crate::uri::{path_for, uri_of};

// More files than a workspace of source has: past this many, the rest are
// not looked for.
const MOST_FILES: usize = 10000;

// The compiler recurses as deep as the source nests.
const STACK: usize = 1 << 30;

/// The disk as the server's host: `readFile` and `findFiles` of stdio.ts
pub struct DiskHost;

impl Host for DiskHost {
    // readFile(path, 'utf8').catch(() => null)
    fn read_file(&self, path: &str) -> Answer<Option<String>> {
        Answer::Ready(Ok(std::fs::read(path).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())))
    }

    fn find_files(&self, folders: &[String]) -> Answer<FoundFiles> {
        Answer::Ready(Ok(source_files(folders, MOST_FILES)))
    }

    fn now(&self) -> f64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
    }
}

/// Serves stdin and stdout until the client says `exit` or stdin ends, on a
/// thread of its own with the stack the compiler needs. Gives the code to
/// exit with: 0 after a `shutdown` request, 1 without one.
pub fn serve_stdio() -> i32 {
    let serving = std::thread::Builder::new().name("encantis-lsp".to_string()).stack_size(STACK).spawn(|| serve(std::io::stdin().lock(), std::io::stdout().lock(), Box::new(DiskHost)));
    serving.ok().and_then(|thread| thread.join().ok()).unwrap_or(1)
}

/// Serves the messages of `input`, each framed with a `Content-Length`
/// header, and writes the server's to `output`, framed the same.
pub fn serve(input: impl Read, mut output: impl Write, host: Box<dyn Host>) -> i32 {
    let mut server = Server::new(host);
    let mut input = BufReader::new(input);
    loop {
        let Some(body) = read_message(&mut input) else { break };
        // What is no JSON is not answered.
        let Ok(message) = serde_json::from_slice::<Value>(&body) else { continue };
        for out in server.handle(message) {
            let text = out.to_string();
            let written = write!(output, "Content-Length: {}\r\n\r\n{text}", text.len()).and_then(|()| output.flush());
            if written.is_err() {
                return if server.shutdown_received() { 0 } else { 1 };
            }
        }
        if let Some(code) = server.exited() {
            return code;
        }
    }
    if server.shutdown_received() { 0 } else { 1 }
}

// The next message's body: None where the input ends, or a header is none
fn read_message(input: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut length: Option<usize> = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            // The line between the headers and the body
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse().ok()?);
            }
        }
    }
    let mut body = vec![0; length?];
    input.read_exact(&mut body).ok()?;
    Some(body)
}

// A file system error as Node names it (its `code`)
fn code(error: &std::io::Error) -> String {
    let name = match error.raw_os_error() {
        Some(1) => "EPERM",
        Some(2) => "ENOENT",
        Some(5) => "EIO",
        Some(13) => "EACCES",
        Some(20) => "ENOTDIR",
        Some(23) => "ENFILE",
        Some(24) => "EMFILE",
        Some(36) => "ENAMETOOLONG",
        Some(40) => "ELOOP",
        _ => return error.to_string(),
    };
    name.to_string()
}

// The URIs of the .ents files in the folders (file: URIs) and the folders in
// them, except hidden folders (.git) and node_modules. Links are not
// followed, so a link to a folder that holds it ends no walk. Where the
// listing is not all of them, it says why: a folder it could not read, or
// more files than `most`, after which it stops.
pub fn source_files(folders: &[String], most: usize) -> FoundFiles {
    struct Walk {
        uris: Vec<String>,
        incomplete: Option<String>,
        stopped: bool,
        most: usize,
    }
    impl Walk {
        fn walk(&mut self, dir: &str) {
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(e) => {
                    self.incomplete.get_or_insert_with(|| format!("{dir} could not be read ({})", code(&e)));
                    return;
                }
            };
            for entry in entries.flatten() {
                if self.stopped {
                    return;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "node_modules" {
                    continue;
                }
                let path = if dir.ends_with('/') { format!("{dir}{name}") } else { format!("{dir}/{name}") };
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_dir() {
                    self.walk(&path);
                } else if kind.is_file() && name.ends_with(".ents") {
                    if self.uris.len() == self.most {
                        self.incomplete.get_or_insert_with(|| format!("there are more than {} .ents files, and the rest were not looked for", self.most));
                        self.stopped = true;
                        return;
                    }
                    self.uris.push(uri_of(&path));
                }
            }
        }
    }
    let mut walk = Walk { uris: Vec::new(), incomplete: None, stopped: false, most };
    for folder in folders {
        if walk.stopped {
            break;
        }
        match folder.starts_with("file:").then(|| path_for(folder)).flatten() {
            Some(dir) => walk.walk(&dir),
            None => {
                walk.incomplete.get_or_insert_with(|| format!("{folder} is not a folder of this computer's"));
            }
        }
    }
    FoundFiles { uris: walk.uris, incomplete: walk.incomplete }
}
