//! The language server as a wasm module, for the web worker of an editor:
//! `encantis_lsp` over a few exports and the module's memory. It imports
//! nothing. The host's part is `worker.js`.
//!
//! One buffer in the memory holds what goes in and what comes out: a message
//! as JSON, and the messages that go back as a JSON list. The host makes it
//! as long as its message and writes that there (`buffer`), calls `receive`,
//! and reads as many bytes as that gives: none where nothing goes back. Where
//! no message waits it calls `idle`, until that gives none.
//!
//! A panic ends the module, and so does a text nested deeper than the
//! worker's stack, or one that takes all the memory the module may have
//! (.cargo/config.toml). The host then starts it with the memory it had
//! before the call, and makes the call again as one that `failed`: the server
//! answers that, and is what it was in all else.

use std::cell::RefCell;

use encantis_lsp::Server;
use serde_json::Value;

thread_local! {
    static STATE: RefCell<(Server, Vec<u8>)> = RefCell::default();
}

/// Makes the buffer as long as this, and gives where it is. What it holds
/// stays, up to that length.
#[no_mangle]
pub extern "C" fn buffer(length: usize) -> *mut u8 {
    STATE.with_borrow_mut(|(_, buffer)| {
        buffer.resize(length, 0);
        buffer.as_mut_ptr()
    })
}

/// Takes the message in the buffer, puts there those that go back, and gives
/// the length of that.
#[no_mangle]
pub extern "C" fn receive(failed: bool) -> usize {
    call(failed, |server, message| server.receive(message))
}

/// Puts the diagnostics of one document that changed in the buffer, and
/// gives the length of that.
#[no_mangle]
pub extern "C" fn idle(failed: bool) -> usize {
    call(failed, |server, _| server.idle().into_iter().collect())
}

fn call(failed: bool, work: impl FnOnce(&mut Server, &str) -> Vec<Value>) -> usize {
    STATE.with_borrow_mut(|(server, buffer)| {
        server.failing = failed;
        let out = work(server, &String::from_utf8_lossy(buffer));
        // (a call that has nothing to say leaves the memory as it is)
        if out.is_empty() {
            return 0;
        }
        *buffer = Value::from(out).to_string().into_bytes();
        buffer.len()
    })
}
