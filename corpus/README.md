# The corpus

Three games are written in Encantis: [Conquest](https://github.com/creationix/lords-of-llewsac), [Monkey Fist](https://github.com/creationix/monkey-fist) and [Shattered Skies](https://github.com/creationix/shattered-skies). The corpus builds and tests them with this checkout's compiler, so a compiler change is measured against real programs before it is merged:

- **Is it still correct?** Each game must build, pass its tests, and give the results of the module it shipped.
- **Is it smaller?** Each module's release size is shown next to its baseline.

## Running it

```sh
bun run corpus                    # every game
bun run corpus conquest           # the games named
bun run corpus --update           # and set the baselines to the sizes built
bun run corpus --jobs 2           # at most 2 processes at once (default: 4, or the machine's cores)
```

It needs bun, node and git. Only the commits and files that [`corpus.json`](corpus.json) names are fetched from GitHub, once, into `~/.cache/encantis-corpus` or `$CORPUS_CACHE`. Each run works on a copy of its own in the temporary folder, so several can run at once. Nothing is written to this repository, except the baselines by `--update`.

The Markdown report goes to stdout, and progress to stderr. CI's Corpus job runs it on each pull request and on main, and writes the report to the job's summary.

## What runs

Each game is pinned at two commits: `previous`, the source written for the previous release, and `current`, the source migrated to the latest one. For each of them:

1. Every module is built with `encantis wasm`, in the default build and with `--release`.
2. `encantis test` runs each source file that has inline tests.
3. Both builds in turn take the place of the game's own, and its tests run on them (`harness` in `corpus.json`).
4. Both builds are compared with the module committed in the game, which the release it was written for built ([`diff/`](diff)): the same calls to both must give the same results.

| Game | Its own tests | Compared with the shipped build |
|---|---|---|
| Conquest | the engine's tests, and the games of `parity_cases.json` against the committed results | 14 games the computer plays, with each board also given to the other exports, and 2,000 random maps |
| Monkey Fist | `encantis/tests`, the Node tests of the web game that use the core, the committed Journey and custom levels, and that the module uses no wasm feature Safari 15 lacks | the 120 Journey levels and 100 random ones, each played twice |
| Shattered Skies | the terrain, town, bridge, captain, match log, balance and storm tests | 1,000 rounds of each module on random input: numbers, vertices and colors |

Left out, as they need more than bun and node, or too long for CI:

- Flutter and Dart: Conquest's and Monkey Fist's app tests, and Conquest's Dart parity test. The TypeScript engine it is checked against runs here.
- Playwright: the browser tests of Monkey Fist and Shattered Skies.
- The C libraries that Conquest and Monkey Fist ship. `packages/cli/test` and CI's C library jobs test `encantis lib`.
- Shattered Skies' `kingdoms.test.mjs`, which plays 1,200 large matches and takes over a minute a run, and its tests that use no Encantis.
- The comparisons at the scale of a release: 280 games of Conquest, and 20,000 cases of Monkey Fist. Raise the counts at the top of the scripts in `diff/` for that.

A pass is not proof that the compiler is right: the corpus finds only what these games use, on the input they are given. The games' only 16-bit store, in Monkey Fist, passes even when it writes 8 bits or 32, and `>>` of a negative number is reached only by Monkey Fist's inline tests. The compiler's own tests (`bun test`) are for that.

## Reading the table

| Column | Compiler | Source | Shows |
|---|---|---|---|
| Shipped with 0.8.0 | the previous release | `previous` | where it started |
| Previous source | this checkout | `previous` | what the compiler alone gained or lost |
| Current source | this checkout | `current` | what the migration adds |
| Baseline | the one that last ran `--update` | `current` | |
| Change | | | this checkout against the baseline |

Under the table is each module that changed from its baseline, on either source. A module that grew is something to look at, not a failure: some fixes cost bytes. When a change of size is meant, run `--update` in the same pull request.

The job fails when a build, a test or a comparison does, and the report names the game, the commit and the step, with the error. A comparison that fails where the language was changed on purpose is a breaking change too.

## A breaking change

A pinned game that no longer compiles is the corpus doing its work: the pull request says what programs must change.

- If only `previous` is affected, record the change as its `breaks`. It is then not built, and the table says why:

  ```json
  "previous": { "commit": "…", "encantis": "0.8.0", "breaks": "`do` is reserved" }
  ```

- If `current` is affected too, migrate the game on a branch, push it, and set `current` to that commit.

## Moving the pins at a release

1. Migrate each game to the new release, rebuild what it commits with it, and push.
2. In `corpus.json`, for each game, set `previous` to the old `current`, and `current` to the migrated commit, with its full id and the release its committed modules were built with (`encantis`). Drop the old `breaks`, and add one to `previous` if the new release breaks it. A game with nothing to migrate has the same commit for both: it runs once, and its result is in both columns.
3. Run `bun run corpus --update`, check that everything passed, and commit `corpus.json`. The previous source's column is what the release notes can quote: how much smaller programs get without changing a line.

Pin the commit that rebuilds the modules, since the comparison is with what is committed there.

## The programs

[`programs/`](programs) has 677 programs beside the games, up to 2,700 lines long, nearly all with tests of their own. They are a regression set for both compilers:

| Folder | Programs | Written by |
|---|---|---|
| `samples/` | 535 | Claude, by theme |
| `fresh/` | 125 | GPT-6.3 Astra, GLM 5.4 and Claude; `big/` has one program of 800 to 2,700 lines in each folder |
| `heldout/` | 17 | older programs of this repository and of Monkey Fist, that still compile |

```sh
bun run corpus:programs                               # every program, with this checkout's TypeScript compiler
bun run corpus:programs fresh/big                     # those whose path has one of the words given
bun run corpus:programs --ents target/release/ents    # with the Rust compiler's command
```

Each program must pass `encantis test`, or build where it has no test, and `encantis fmt --check` with the TypeScript compiler. What the Rust command does not pass yet is in [`programs-rust.txt`](programs-rust.txt), with why: a failure that is not listed fails the run, and a listed program that passes is told, to be taken out. `spec --format` reads these programs too; `spec --lsp-cases` leaves them out, as the released server takes minutes over them.

A change that breaks a program on purpose mends the program in the same pull request.
