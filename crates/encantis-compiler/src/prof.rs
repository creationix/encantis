//! Where the time goes: marks around the phases of a build, which a
//! benchmark listens to (`examples/bench.rs`). The compiler has no clock of
//! its own (it builds for wasm32-unknown-unknown), so the listener brings it;
//! with no listener a mark is one thread-local read.

use std::cell::Cell;

/// Called as a phase starts (`true`) and as it ends (`false`), with the
/// phase's name and what it is of (a module's path, or nothing).
pub type Hook = fn(phase: &'static str, of: &str, enter: bool);

thread_local! {
    static HOOK: Cell<Option<Hook>> = const { Cell::new(None) };
}

pub fn set_hook(hook: Option<Hook>) {
    HOOK.with(|h| h.set(hook));
}

pub struct Span {
    phase: &'static str,
    hook: Option<Hook>,
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(hook) = self.hook {
            hook(self.phase, "", false);
        }
    }
}

/// A phase that lasts until what is returned is dropped
#[inline]
pub fn span(phase: &'static str, of: &str) -> Span {
    let hook = HOOK.with(|h| h.get());
    if let Some(hook) = hook {
        hook(phase, of, true);
    }
    Span { phase, hook }
}
