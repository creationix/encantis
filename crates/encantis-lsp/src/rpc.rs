//! What the server needs of the world, and how it waits for it.
//!
//! TypeScript's server awaits the editor: a file it reads through the
//! connection (`encantis/readFile`), the workspace's files
//! (`encantis/findFiles`). Here the handlers are Rust `async fn`s, which the
//! compiler turns into state machines, and the server polls them itself:
//! there is no runtime, no thread and no waker. A handler that asks the
//! client something writes the request to the outgoing messages and waits on
//! a `Reply`; it is polled again when the message with that id comes in
//! (`Server::handle`).

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use serde_json::Value;

/// The files a listing found, and where it is not all of them, why: a folder
/// it could not read, a limit it stopped at
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoundFiles {
    pub uris: Vec<String>,
    pub incomplete: Option<String>,
}

/// How the host answers: it has no answer to give (the option is not set, in
/// TypeScript's `ServerOptions`), it answers at once, or the client is asked
/// with a request of this method and these parameters.
pub enum Answer<T> {
    Unset,
    /// `Err`: the promise is rejected, with this message
    Ready(Result<T, String>),
    Ask { method: String, params: Option<Value> },
}

/// What is not the server's own: the files it is not given, and the time.
/// TypeScript's `ServerOptions`, with the clock.
pub trait Host {
    /// Reads a source file the editor does not have open, by its path: its
    /// text, or `None`. The desktop server reads the file system.
    fn read_file(&self, _path: &str) -> Answer<Option<String>> {
        Answer::Unset
    }

    /// Reads a file of another file system by its URI (a web editor's,
    /// vscode-vfs:), where `read_file` reads none: the web server asks the
    /// editor.
    fn read_uri(&self, _uri: &str) -> Answer<Option<String>> {
        Answer::Unset
    }

    /// The URIs of the workspace's .ents files, for Go to Symbol in Workspace
    /// and for what a rename has to check, in the folders the client named
    /// when it started (their URIs).
    fn find_files(&self, _folders: &[String]) -> Answer<FoundFiles> {
        Answer::Unset
    }

    /// `Date.now()`: milliseconds, from whenever. A host with no clock gives
    /// 0, and the server then lists the workspace's files once.
    fn now(&self) -> f64 {
        0.0
    }
}

/// A host that has nothing: `startServer(connection)` with no options
pub struct NoHost;

impl Host for NoHost {}

/// The host of an editor that has the file system itself, as VS Code's web
/// extension has: a file is read by `encantis/readFile` and the workspace's
/// files are found by `encantis/findFiles`, both answered by the client.
/// `now` is the clock (`Date.now`), where there is one.
pub struct ClientHost {
    pub now: Option<Box<dyn Fn() -> f64>>,
}

impl Host for ClientHost {
    fn read_uri(&self, uri: &str) -> Answer<Option<String>> {
        Answer::Ask { method: "encantis/readFile".to_string(), params: Some(Value::Array(vec![Value::String(uri.to_string())])) }
    }

    fn find_files(&self, _folders: &[String]) -> Answer<FoundFiles> {
        Answer::Ask { method: "encantis/findFiles".to_string(), params: None }
    }

    fn now(&self) -> f64 {
        self.now.as_ref().map_or(0.0, |now| now())
    }
}

/// The client's answer to a request, once it is in: its result, or its error
pub type Slot = Rc<RefCell<Option<Result<Value, Value>>>>;

/// Waits for the client's answer to a request
pub struct Reply(pub Slot);

impl Future for Reply {
    type Output = Result<Value, Value>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.0.borrow_mut().take() {
            Some(answer) => Poll::Ready(answer),
            None => Poll::Pending,
        }
    }
}

pub type Task = Pin<Box<dyn Future<Output = ()>>>;

/// A file's text as a client answered `encantis/readFile`
pub fn text_answer(answer: Result<Value, Value>) -> Result<Option<String>, String> {
    match answer {
        Ok(Value::String(text)) => Ok(Some(text)),
        Ok(_) => Ok(None),
        Err(error) => Err(error_message(&error)),
    }
}

/// The files as a client answered `encantis/findFiles`: their URIs, or
/// those with why they are not all
pub fn files_answer(answer: Result<Value, Value>) -> Result<FoundFiles, String> {
    let strings = |value: &Value| value.as_array().map(|uris| uris.iter().filter_map(|u| u.as_str().map(str::to_string)).collect::<Vec<_>>());
    match answer {
        Ok(Value::Array(uris)) => Ok(FoundFiles { uris: strings(&Value::Array(uris)).unwrap_or_default(), incomplete: None }),
        Ok(Value::Object(found)) => match found.get("uris").and_then(strings) {
            Some(uris) => Ok(FoundFiles { uris, incomplete: found.get("incomplete").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string) }),
            None => Err("the files found are no list".to_string()),
        },
        Ok(_) => Err("the files found are no list".to_string()),
        Err(error) => Err(error_message(&error)),
    }
}

fn error_message(error: &Value) -> String {
    error.get("message").and_then(Value::as_str).unwrap_or("").to_string()
}
