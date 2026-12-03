# exam

Programs written by cold readers who had only the reference (`docs/encantis.md`) and were asked to predict
what each program does; graders then ran them with the compiler, and each mismatch was a fault in the
reference or the compiler. Folders per round and paper: `abstraction/`, `code/`, `programs/`, `types/`
(20 or so programs each, `pNN.ents`), and in round 3 the fixer's probes `fix-probes/` and `fix-probes2/`.
`EXAM-ROUNDS.json` has each round's counts (graders, probes, matched, issues, major, fixed).

The reference each round was given (commits of `claude/spec-complete`, base 06b0c85): round 1 4fafc80,
round 2 0bb6aea, round 3 825b51c, round 4 5d081ba (round 5's reference, 06a63d4, had no programs kept).
Run a program with a checkout at that commit, or any later one to see what changed:

    bun <checkout>/packages/cli/src/cli.ts test <file.ents>

Left out: the copy of the reference each round folder held (about 0.5 MB each; it is in git at the commits
above), the fixers' edit scripts and progress notes, and round 3's `ISSUES.json` (62 KB of grader notes).
