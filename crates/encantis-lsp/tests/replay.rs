// Every server the TypeScript language server's own tests start
// (packages/lsp/src/serve.test.ts and editing.test.ts), asked again of the
// Rust server: what each handler was called with, and what it answered.
//
// The fixture is what the tests said under crates/tools/lsp-record.ts:
//   bun test --preload ./crates/tools/lsp-record.ts packages/lsp/src/serve.test.ts packages/lsp/src/editing.test.ts
//   cat target/oracle/lsp/tests/*.jsonl > crates/encantis-lsp/tests/fixtures/ts-tests.jsonl

#[path = "support/replay.rs"]
mod replay;

#[test]
fn answers_as_the_typescript_server_answered_its_tests() {
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ts-tests.jsonl");
    // The checker recurses as deep as the source nests.
    let run = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            let mut run = replay::Run::new(true);
            run.replay_file(fixture);
            run
        })
        .unwrap()
        .join()
        .unwrap();
    // One answer depends on when a file is read: the test changes a document
    // while a rename waits for the workspace's files, which the host of this
    // replay has at once (tests/server.rs asks it of a host that waits).
    let known = "tests/98 textDocument/rename id 2";
    let unknown: Vec<&String> = run.differences.iter().filter(|d| !d.starts_with(known)).collect();
    assert!(unknown.is_empty(), "{}\n{}", unknown.iter().map(|d| d.as_str()).collect::<Vec<_>>().join("\n\n"), run.summary());
    assert!(run.sessions > 150 && run.tallies.values().map(|t| t.compared).sum::<usize>() > 700, "{}", run.summary());
}
