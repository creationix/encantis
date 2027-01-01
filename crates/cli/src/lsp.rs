//! `ents lsp`: the language server over standard input and output, for an
//! editor or an agent that starts it as a command. The server is a value
//! (`encantis_lsp`); here are the pipes, and the disk it asks for the files
//! of a workspace. Each of the two is read on a thread of its own, so a
//! keystroke waits for no listing of a large folder.

use std::collections::BTreeSet;
use std::io::{stdin, stdout, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::mpsc::channel;
use std::thread::spawn;

use encantis_lsp::uri::{decoded, encoded};
use encantis_lsp::{Server, FIND_FILES, READ_FILE};
use serde_json::{json, Value};

/// More files than a workspace of source has: past this many, the rest are
/// not looked for.
const MOST_FILES: usize = 10_000;

/// What the server is given next.
enum Next {
    Message(String),
    /// What the disk says to one of the server's own requests
    Answer(Value),
    /// The client is gone
    End,
}

/// Serves until the client says to end or is gone, which is an error.
pub fn serve() -> ExitCode {
    let (sender, next) = channel();
    let (ask, asked) = channel::<Value>();
    let from_disk = sender.clone();
    spawn(move || asked.iter().try_for_each(|request| from_disk.send(Next::Answer(answer(&request)))));
    spawn(move || {
        let mut input = stdin().lock();
        while let Some(message) = message(&mut input) {
            if sender.send(Next::Message(message)).is_err() {
                return;
            }
        }
        let _ = sender.send(Next::End);
    });

    let mut server = Server::new();
    while server.exited().is_none() {
        let came = match next.try_recv() {
            Ok(came) => Some(came),
            // Nothing waits: there is time for the diagnostics of a document
            Err(_) => match server.idle() {
                Some(found) => match send(&[found]) {
                    Ok(()) => continue,
                    Err(_) => None,
                },
                None => next.recv().ok(),
            },
        };
        let out = match came {
            Some(Next::Message(message)) => server.receive(&message),
            Some(Next::Answer(answer)) => server.handle(answer),
            Some(Next::End) | None => return ExitCode::FAILURE,
        };
        let (questions, out): (Vec<Value>, Vec<Value>) = out.into_iter().partition(|message| message.get("method").is_some_and(is_asked));
        questions.into_iter().for_each(|question| drop(ask.send(question)));
        if send(&out).is_err() {
            return ExitCode::FAILURE;
        }
    }
    server.exited().map_or(ExitCode::FAILURE, ExitCode::from)
}

/// The next message of the client: its headers, an empty line, and as many
/// bytes as they say. None where the client is gone. An empty line before
/// them, or a header that is no text, is passed.
fn message(input: &mut impl BufRead) -> Option<String> {
    let mut length: Option<u64> = None;
    let length = loop {
        let mut line = Vec::new();
        input.read_until(b'\n', &mut line).ok().filter(|&read| read > 0)?;
        let line = String::from_utf8_lossy(&line);
        match (line.trim_end().split_once(':'), length) {
            (Some((name, value)), _) if name.eq_ignore_ascii_case("content-length") => length = value.trim().parse().ok(),
            (None, Some(length)) => break length,
            _ => {}
        }
    };
    let mut body = Vec::new();
    let read = input.take(length).read_to_end(&mut body).ok()?;
    (read as u64 == length).then(|| String::from_utf8_lossy(&body).into_owned())
}

fn send(messages: &[Value]) -> std::io::Result<()> {
    let mut out = stdout().lock();
    for message in messages {
        let body = message.to_string();
        write!(out, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    }
    out.flush()
}

// ------------------------------------------------------------------ the disk

fn is_asked(method: &Value) -> bool {
    [FIND_FILES, READ_FILE].iter().any(|asked| method == asked)
}

/// The response to a request the server makes.
fn answer(request: &Value) -> Value {
    let params = &request["params"];
    let result: Value = if request["method"] == FIND_FILES {
        let folders = params["folders"].as_array().into_iter().flatten();
        let mut found = BTreeSet::new();
        folders.filter_map(|uri| path_of(uri.as_str()?)).for_each(|folder| list(&folder, &mut found));
        found.iter().map(|path| Value::from(uri_of(path))).collect()
    } else {
        params["uri"].as_str().and_then(path_of).and_then(|path| read(&path)).into()
    };
    json!({ "jsonrpc": "2.0", "id": request["id"], "result": result })
}

/// A file, with its own URI, where links are followed.
fn read(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    let is = std::fs::canonicalize(path).ok()?;
    Some(json!({ "text": String::from_utf8_lossy(&bytes), "uri": uri_of(&is) }))
}

/// The path of a `file:` URI: `file:///a`, and on Windows `file:///c:/a` and
/// `file://host/a`.
fn path_of(uri: &str) -> Option<PathBuf> {
    let path = decoded(uri.strip_prefix("file://")?);
    if !cfg!(windows) {
        return path.starts_with('/').then(|| path.into());
    }
    Some(path.strip_prefix('/').map_or_else(|| format!("//{path}"), String::from).into())
}

fn uri_of(path: &Path) -> String {
    let path = path.to_string_lossy();
    // (what Windows calls a path whose links are followed)
    let path = path.trim_start_matches(r"\\?\");
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() };
    let parts: Vec<String> = path.split('/').map(encoded).collect();
    let path = parts.join("/");
    match path.strip_prefix("//") {
        Some(share) => format!("file://{share}"),
        None if path.starts_with('/') => format!("file://{path}"),
        None => format!("file:///{path}"),
    }
}

/// Finds the `.ents` files of a folder and of those in it, but hidden ones
/// and node_modules. In a git repository they are those git lists, which
/// leaves out what it ignores; elsewhere, those a walk comes to. Links are
/// not followed.
fn list(folder: &Path, found: &mut BTreeSet<PathBuf>) {
    let Some((files, repositories)) = listed_by_git(folder) else { return walk(folder, found) };
    let seen = |name: &String| !name.split('/').any(left_out);
    for name in files.iter().filter(|name| seen(name)) {
        let path = folder.join(name);
        // (git lists a file that is deleted, and a link)
        if std::fs::symlink_metadata(&path).is_ok_and(|file| file.is_file()) {
            add(path, found);
        }
    }
    for name in repositories.iter().filter(|name| seen(name)) {
        list(&folder.join(name), found);
    }
}

fn walk(folder: &Path, found: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if left_out(&entry.file_name().to_string_lossy()) || found.len() == MOST_FILES {
            continue;
        }
        if kind.is_file() {
            add(path, found);
        } else if kind.is_dir() && path.join(".git").exists() {
            list(&path, found);
        } else if kind.is_dir() {
            walk(&path, found);
        }
    }
}

fn add(path: PathBuf, found: &mut BTreeSet<PathBuf>) {
    if path.extension().is_some_and(|ending| ending == "ents") && found.len() < MOST_FILES {
        found.insert(path);
    }
}

fn left_out(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// The files git has in a folder with the new ones it doesn't ignore, and
/// the repositories in it, whose files are theirs to list. None where git
/// lists none: there is no git, no repository, or git ignores the folder
/// itself, which is asked for all the same.
fn listed_by_git(folder: &Path) -> Option<(Vec<String>, Vec<String>)> {
    // Each file it has by its mode, two more words, a tab and its name
    let had = git(folder, &["ls-files", "-z", "--stage"])?;
    let had = had.split('\0').filter_map(|line| line.split_once('\t'));
    // (160000 is the mode of a submodule)
    let (inner, mut files): (Vec<_>, Vec<_>) = had.partition(|(mode, _)| mode.starts_with("160000"));
    let new = git(folder, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    files.extend(new.split('\0').filter(|name| !name.is_empty()).map(|name| ("", name)));
    if files.is_empty() && inner.is_empty() && git(folder, &["check-ignore", "-q", "."]).is_some() {
        return None;
    }
    // (a repository git doesn't have is a new name that ends with a slash)
    let (clones, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|(_, name)| name.ends_with('/'));
    let names = |listed: Vec<(&str, &str)>| listed.into_iter().map(|(_, name)| name.trim_end_matches('/').to_string()).collect();
    Some((names(files), names([inner, clones].concat())))
}

/// What a git command prints in a folder, or none where it fails. The folder
/// may be somebody else's, opened to be read, so git runs no program its
/// configuration names (core.fsmonitor); and the variables of a git hook
/// name the hook's repository, not this one.
fn git(folder: &Path, args: &[&str]) -> Option<String> {
    let mut git = Command::new("git");
    for hook in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        git.env_remove(hook);
    }
    let ran = git.arg("-C").arg(folder).args(["-c", "core.fsmonitor=false"]).args(args).output().ok()?;
    ran.status.success().then(|| String::from_utf8_lossy(&ran.stdout).into_owned())
}
