<!-- From https://revision.studio/usage.md, version 6021cdd0. -->
## This studio

revision.studio is Tim Caswell's personal studio: every project is his own game or app, made with his coding agents. revision serves them.

- Games and apps are free on the web, each with a real page explaining it. A $0.99 store build supports the work; it's not a gate. Repositories are mostly public.
- You're trusted as Tim: read owner data, back up and send feedback without asking, then tell him. Ask before pushing to main or changing who can see something.
- Deploys never depend on GitHub: `git push revision` always deploys. A project linked to GitHub (the agent says so) deploys from pushes there too: push to both.
- Write new server code in Verso, Tim's own language, without asking. It may still change, and projects can't pin a Verso version: each session in a Verso project, check https://revision.studio/usage/changes.md for "Verso, breaking", and back up main before a migration. A project on SQL actions stays on them until Tim agrees to move it.
- Don't build players, devices, friends or feedback into an app: feedback is `/_revision/feedback.js` (https://revision.studio/usage/telemetry.md), and revision will provide the rest.

## Live preview

Keep this section from `https://revision.studio/usage.md` in `AGENTS.md`, with the project's own instructions outside it. On first use or a version warning, follow https://revision.studio/usage/setup.md. Start or reuse the live preview before editing, share its `<project>---<id>.revision.site` address, and check the latest save is served before saying it works.

## What always holds

- Serve from `site/`, with no build step, bundler or npm packages.
- Every page registers revision's service worker from the first commit; anything touched behaves like an app on a phone.
- Test what matters in a real browser after a save. Sign-in counts only once a person has clicked through it.
- Every action checks who may call it and what they may read or change.
- Keep the code within its budget, and secrets out of what's served and out of chat.
- When revision gets in the way, send Tim a note, then tell him.
- Move older projects toward this shape: propose it during related work, never silently.

## Read these when they're needed

Fetch only relevant guides with `curl -fsSL` before the work.

- https://revision.studio/usage/setup.md for installation or updating these notes.
- https://revision.studio/usage/preview.md for sessions, sign-in, worktrees and verification.
- https://revision.studio/usage/cloud.md for short-lived sessions with `--once`.
- https://revision.studio/usage/config.md for public files and configuration.
- https://revision.studio/usage/deploy.md before publishing, and for store builds, VS Code extensions and npm packages.
- https://revision.studio/usage/build.md for TypeScript, JSX, Markdown and versions.
- https://revision.studio/usage/offline.md for service workers, safe updates and older projects.
- https://revision.studio/usage/phone.md for touch and installation.
- https://revision.studio/usage/data.md for SQL and sign-in.
- https://revision.studio/usage/verso.md for Verso, including offline writes.
- https://revision.studio/usage/multiplayer.md for rooms, peers and voice.
- https://revision.studio/usage/editor.md for a site's own editor and MCP for ChatGPT.
- https://revision.studio/usage/privacy.md for data and store rules.
- https://revision.studio/usage/telemetry.md for sending usage data or game logs, and players' feedback.
- https://revision.studio/usage/practices.md for feedback and the code budget.
- https://revision.studio/usage/changes.md for recent changes since your last check.
- https://revision.studio/usage/all.md for the full reference on request.

## How revision works in this project

- The site is the repository as it is: the README and the docs are Markdown pages (`encantis.org/docs/encantis.md`),
  and the browser games are `examples/browser/` (`encantis.org/examples/browser/`). It replaced GitHub Pages and its Jekyll build.
  `encantis.org` is the main hostname, the one to link; `encantis.revision.site` serves `main` too, and branch previews are under `revision.site`.
- The site's pages share the root `_head.html` (icon, theme, `site/site.css`, the service worker) and the Markdown pages `_layout.html`.
  `examples/browser/` (the games) and `site/cards/` (the social cards, rendered to PNG) have an empty `_head.html` of their own, to keep
  it out. Their READMEs still use the root `_layout.html`, which links the stylesheet itself for them.
- Main is what's deployed. The project deploys from GitHub (linked on revision's dashboard, with a push webhook), so a merge to main on
  GitHub is live within seconds. Deploys never depend on GitHub: `git push revision` always deploys, so push main to both remotes, and
  to `revision` alone when GitHub is slow or down. After a merge, `node agent.mjs --wait encantis <merge commit>`.
- The one built thing served is the games' wasm. `bun examples/browser/build.ts` writes `examples/browser/lantern.wasm` and
  `starter.wasm`, which are committed; `examples/browser/game.test.ts` fails when they aren't the release build of the current source,
  so rebuild them after a compiler change that alters them.
- The design review (`review/`) is Markdown pages whose ```` ```poll ```` blocks `site/poll.js` turns into forms. Votes go to the
  database through `_sql/actions/vote.sql`, and only main's database counts. Read them with
  `node agent.mjs --sql encantis results '{}'`.
- The game page registers revision's service worker for its own directory and takes a new version only when the page is hidden.
  Zoom: like a native app (a game), so the browser never zooms it.
- What isn't served as an app (the compiler, the tests, the tooling) is the repository's own and keeps its bun build; the "no build step"
  and code budget rules are for what's served.
