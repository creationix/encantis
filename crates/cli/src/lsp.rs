//! `ents lsp`: the language server over standard input and output, for an
//! editor or an agent that starts it as a command. The server is a value
//! (`encantis_lsp`); here are the pipes, and the disk it asks for the files
//! of a workspace. Each of the two is read on a thread of its own, so a
//! keystroke waits for no listing of a large folder. One thread more ends the
//! process where the server is at one thing for too long, as nothing else
//! stops what runs in it.

use std::collections::BTreeSet;
use std::io::{stdin, stdout, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{exit, Command, ExitCode};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::thread::spawn;
use std::time::Duration;

use encantis_lsp::uri::{decoded, encoded};
use encantis_lsp::{Server, FIND_FILES, READ_FILE};
use serde_json::{json, Value};

/// More files than a workspace of source has: past this many, the rest are
/// not looked for.
const MOST_FILES: usize = 10_000;

/// How long the server may be at one message, or at the check of one document,
/// before the process ends. The client starts it again then, and VS Code gives
/// up, and says so, where it ended five times within three minutes. So five of
/// these fit in that, and the slowest check of a right program that is known
/// (100000 instances of a function, 14 seconds) fits in one.
const LONGEST: Duration = Duration::from_secs(20);

/// The same where the client is gone, and what it asked before is still
/// answered: as long as VS Code waits for a server that it stops.
const LONGEST_ALONE: Duration = Duration::from_secs(2);

/// The variable that sets LONGEST, in milliseconds: for a test, and for
/// whoever has a program that takes longer.
const LONGEST_SET: &str = "ENTS_LSP_LONGEST_MS";

/// What the server is given next.
enum Next {
    Message(String),
    /// What the disk says to one of the server's own requests
    Answer(Value),
    /// Nothing, so there is time for the diagnostics of this document
    Check(String),
    /// The client is gone
    End,
}

impl Next {
    /// What an editor's log says of it. (The first words of a message have its
    /// method, and most often its document.)
    fn name(&self) -> String {
        match self {
            Next::Message(message) => format!("the message {}", message.chars().take(200).collect::<String>()),
            Next::Answer(_) => "an answer of the disk".to_string(),
            Next::Check(uri) => format!("the check of {uri}"),
            Next::End => "the end".to_string(),
        }
    }
}

/// What the thread that watches the server is told.
enum Told {
    Begins(String),
    Ends,
    /// The client is gone
    Alone,
}

/// Serves until the client says to end or is gone, which is an error.
pub fn serve() -> ExitCode {
    let (sender, next) = channel();
    let (ask, asked) = channel::<Value>();
    let (tell, told) = channel();
    let (from_disk, alone) = (sender.clone(), tell.clone());
    spawn(move || asked.iter().try_for_each(|request| from_disk.send(Next::Answer(answer(&request)))));
    spawn(move || {
        let mut input = stdin().lock();
        while let Some(message) = message(&mut input) {
            if sender.send(Next::Message(message)).is_err() {
                return;
            }
        }
        let _ = sender.send(Next::End);
        let _ = alone.send(Told::Alone);
    });
    let set = std::env::var(LONGEST_SET).ok().and_then(|set| set.parse().ok());
    let longest = set.map_or(LONGEST, Duration::from_millis);
    spawn(move || {
        if let Some(why) = too_long(&told, longest) {
            eprintln!("ents lsp ends: {why}");
            exit(1);
        }
    });

    let mut server = Server::new();
    while server.exited().is_none() {
        let came = match (next.try_recv(), server.changed()) {
            (Ok(came), _) => came,
            (Err(_), Some(uri)) => Next::Check(uri.to_string()),
            (Err(_), None) => next.recv().unwrap_or(Next::End),
        };
        let _ = tell.send(Told::Begins(came.name()));
        let out = match came {
            Next::Message(message) => server.receive(&message),
            Next::Answer(answer) => server.handle(answer),
            Next::Check(_) => server.idle().into_iter().collect(),
            Next::End => return ExitCode::FAILURE,
        };
        let _ = tell.send(Told::Ends);
        let (questions, out): (Vec<Value>, Vec<Value>) = out.into_iter().partition(|message| message.get("method").is_some_and(is_asked));
        questions.into_iter().for_each(|question| drop(ask.send(question)));
        if send(&out).is_err() {
            return ExitCode::FAILURE;
        }
    }
    server.exited().map_or(ExitCode::FAILURE, ExitCode::from)
}

/// Waits until the server is at one thing for too long, and gives what is said
/// of it. It asks no clock while the server has nothing to do, and what is
/// done already is never too long, however late it is heard of.
fn too_long(told: &Receiver<Told>, mut longest: Duration) -> Option<String> {
    let (mut at, mut why) = (None, "");
    loop {
        let next = match at {
            Some(_) => told.recv_timeout(longest),
            None => told.recv().map_err(RecvTimeoutError::from),
        };
        match (next, &at) {
            (Ok(Told::Begins(what)), _) => at = Some(what),
            (Ok(Told::Ends), _) => at = None,
            (Ok(Told::Alone), _) => (longest, why) = (longest.min(LONGEST_ALONE), "the client is gone, and "),
            (Err(RecvTimeoutError::Timeout), Some(what)) => return Some(format!("{why}after {longest:?} there is no end of {what}")),
            (Err(_), _) => return None,
        }
    }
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
        let bytes = params["uri"].as_str().and_then(path_of).and_then(|path| std::fs::read(path).ok());
        bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).into()
    };
    json!({ "jsonrpc": "2.0", "id": request["id"], "result": result })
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
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() };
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

#[cfg(test)]
mod tests {
    use super::*;

    const AT_ONCE: Duration = Duration::ZERO;

    #[test]
    fn what_does_not_end_is_named() {
        let (tell, told) = channel();
        tell.send(Told::Begins("a".to_string())).unwrap();
        tell.send(Told::Ends).unwrap();
        tell.send(Told::Begins("b".to_string())).unwrap();
        assert_eq!(too_long(&told, AT_ONCE).unwrap(), "after 0ns there is no end of b");
        tell.send(Told::Begins("c".to_string())).unwrap();
        tell.send(Told::Alone).unwrap();
        assert_eq!(too_long(&told, AT_ONCE).unwrap(), "the client is gone, and after 0ns there is no end of c");
    }

    /// Nor is it to have nothing to do, whether or not a client is there.
    #[test]
    fn what_ends_is_not_too_long() {
        let (tell, told) = channel();
        let watching = spawn(move || too_long(&told, AT_ONCE));
        tell.send(Told::Alone).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert!(!watching.is_finished());
        drop(tell);
        assert_eq!(watching.join().unwrap(), None);

        let (tell, told) = channel();
        for _ in 0..1000 {
            tell.send(Told::Begins("a".to_string())).unwrap();
            tell.send(Told::Ends).unwrap();
        }
        drop(tell);
        assert_eq!(too_long(&told, AT_ONCE), None);
    }
}
