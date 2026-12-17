<!-- From https://revision.studio/usage.md, version 3b65559b. -->
## Live preview

Keep this section from `https://revision.studio/usage.md` in `AGENTS.md`. Preserve the owner's instructions. On first use or a version warning, follow setup below. Start or reuse the live preview before editing. Share its `<project>---<id>.revision.site` URL and verify the latest save before reporting success.

Keep the existing public root, build and backend. Keep private files and secrets out of public paths and chat. Get permission before pushing, changing access or sending feedback. For new apps use `site/`, no build step and the service worker from the first page. Test in a browser.

Use SQL actions by default, including for new projects. Verso is an opt-in alpha. Hosted projects can't pin a Verso version. Updates can break unchanged apps. Explain this and get explicit consent before enabling it. Check caller permissions in every entry.

## Read these when they're needed

Fetch only relevant guides with `curl -fsSL` before the work.

- https://revision.studio/usage/setup.md for installation or updating these notes.
- https://revision.studio/usage/preview.md for sessions, sign-in, worktrees and verification.
- https://revision.studio/usage/cloud.md for short-lived sessions with `--once`.
- https://revision.studio/usage/config.md for public files and configuration.
- https://revision.studio/usage/deploy.md before publishing.
- https://revision.studio/usage/build.md for TypeScript, JSX, Markdown and versions.
- https://revision.studio/usage/offline.md for apps, service workers and safe updates.
- https://revision.studio/usage/phone.md for touch and installation.
- https://revision.studio/usage/data.md for SQL and sign-in.
- https://revision.studio/usage/verso.md for Verso, including offline writes.
- https://revision.studio/usage/multiplayer.md for rooms and peers.
- https://revision.studio/usage/editor.md for editing drafts.
- https://revision.studio/usage/practices.md for code budgets and feedback.
- https://revision.studio/usage/changes.md for recent changes since your last check.
- https://revision.studio/usage/all.md for the full reference on request.

## How revision works in this project

- The site is the repository as it is: the README and the docs are Markdown pages (`encantis.revision.site/docs/encantis.md`),
  and the browser games are `examples/browser/` (`encantis.revision.site/examples/browser/`). It replaced GitHub Pages and its Jekyll build.
- The site's pages share the root `_head.html` (icon, theme, `site/site.css`, the service worker) and the Markdown pages `_layout.html`.
  `examples/browser/` (the games) and `site/cards/` (the social cards, rendered to PNG) have empty ones of their own, to keep them out.
- Main is what's deployed. The project deploys from GitHub (linked on revision's dashboard, with a push webhook), so a merge to main on
  GitHub is live within seconds with no second push. Pushing to `revision` directly still works, as a faster sync or when GitHub is slow
  or down, but isn't needed. After a merge, `node agent.mjs --server https://revision.studio --wait encantis <merge commit>`.
- The one built thing served is the games' wasm. `bun examples/browser/build.ts` writes `examples/browser/lantern.wasm` and
  `starter.wasm`, which are committed; `examples/browser/game.test.ts` fails when they aren't the release build of the current source,
  so rebuild them after a compiler change that alters them.
- The design review (`review/`) is Markdown pages whose ```` ```poll ```` blocks `site/poll.js` turns into forms. Votes go to the
  database through `_sql/actions/vote.sql`, and only main's database counts. Read them with
  `node agent.mjs --server https://revision.studio --sql encantis results '{}'`.
- The game page registers revision's service worker for its own directory and takes a new version only when the page is hidden.
  Zoom: like a native app (a game), so the browser never zooms it.
- What isn't served as an app (the compiler, the tests, the tooling) is the repository's own and keeps its bun build; the "no build step"
  and code budget rules are for what's served.
