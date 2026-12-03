# Social cards

The images link previews show (`og:image`), 1200×630, made from these pages:

- `site.html` → `/site/share.png` (the home page and the devlog)
- `monkey-fist.html` → `/devlog/monkey-fist/share.png` (the Monkey Fist article)

Open one in a browser at exactly 1200×630 and take a screenshot of the page, or with Playwright:
`page.setViewportSize({ width: 1200, height: 630 })`, then `page.screenshot({ path })`.
