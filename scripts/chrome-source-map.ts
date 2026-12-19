#!/usr/bin/env bun

// Whether a real Chrome debugs .ents source through a map of
// `encantis wasm --source-map`:
//
//   bun scripts/chrome-source-map.ts [<screenshot.png>]
//
// It builds a program of two modules unoptimized, with -O and with --release,
// serves each with a page, and does over the DevTools protocol what DevTools
// does: reads the script's sourceMapURL, loads the map, sets a breakpoint at
// the offset the map gives for a line, runs the page into it, and reads the
// call stack and steps through the map. With a file for a screenshot it also
// opens DevTools itself on the paused page, and saves what it shows.
//
// It is not part of `bun test`, as it needs a Chrome: the one at $CHROME, or
// an installed one, run headless with a new profile that is removed after.

import { existsSync } from 'node:fs'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { decodeMappings } from '../packages/cli/src/sourcemap'

const cli = resolve(import.meta.dir, '../packages/cli/src/cli.ts')
const screenshot = process.argv[2]

const CHROMES = [
  process.env.CHROME,
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
]
const chrome = CHROMES.find((path) => path && existsSync(path))
if (!chrome) {
  console.error('No Chrome found: set CHROME to its path')
  process.exit(2)
}

// The lines named by their comments are looked for by name
const FILES = {
  'game.ents': `import "./hits" ("hit" func hit(comptime T: int, score: T, by: T) -> T)
global score = 0

inline func bonus(n: i32) -> i32 {
  let twice = n * 2
  return twice / (n - 3) // in bonus
}

func play(n: i32) -> i32 {
  let points = n + 1 // points
  let more = hit(points, n) // more
  score += more // score
  return score + bonus(n)
}

export func run(n: i32) -> i32 {
  let first = play(n) // run
  return first + hit(n as i64, 3) to i32
}
`,
  'hits.ents': `export func hit(comptime T: int, score: T, by: T) -> T {
  let both = score * by // both
  return both + by
}
`,
  'index.html': `<!doctype html><title>game</title><script type="module">
const { instance } = await WebAssembly.instantiateStreaming(fetch('game.wasm'))
window.run = instance.exports.run
</script>`,
}

const lineOf = (file: keyof typeof FILES, comment: string) => {
  const line = FILES[file].split('\n').findIndex((text) => text.endsWith(`// ${comment}`))
  if (line < 0) throw new Error(`no line // ${comment} in ${file}`)
  return line
}

// What the protocol is asked and answers, as far as it is used here
interface Location { scriptId: string; lineNumber: number; columnNumber: number }
interface CallFrame { functionName: string; location: Location }

class Session {
  private next = 1
  private readonly answers = new Map<number, { resolve: (value: any) => void; reject: (error: Error) => void }>()
  private readonly seen: { method: string; params: any }[] = []
  private waiting: (() => void)[] = []
  private constructor(private readonly socket: WebSocket) {
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(String(data))
      if (message.id) {
        const answer = this.answers.get(message.id)
        this.answers.delete(message.id)
        if (message.error) answer?.reject(new Error(message.error.message))
        else answer?.resolve(message.result)
      } else {
        this.seen.push(message)
        for (const wake of this.waiting.splice(0)) wake()
      }
    }
  }
  static open(url: string): Promise<Session> {
    const socket = new WebSocket(url)
    return new Promise((done, failed) => {
      socket.onopen = () => done(new Session(socket))
      socket.onerror = () => failed(new Error(`cannot connect to ${url}`))
    })
  }
  send(method: string, params: object = {}): Promise<any> {
    const id = this.next++
    return new Promise((resolve, reject) => {
      this.answers.set(id, { resolve, reject })
      this.socket.send(JSON.stringify({ id, method, params }))
    })
  }
  // The next event of a kind not yet taken
  async event(method: string, wanted: (params: any) => boolean = () => true, within = 20_000): Promise<any> {
    const until = Date.now() + within
    for (;;) {
      const at = this.seen.findIndex((m) => m.method === method && wanted(m.params))
      if (at >= 0) return this.seen.splice(at, 1)[0].params
      const left = until - Date.now()
      if (left <= 0) throw new Error(`no ${method} within ${within / 1000} s`)
      await new Promise<void>((wake) => {
        const timer = setTimeout(wake, left)
        this.waiting.push(() => {
          clearTimeout(timer)
          wake()
        })
      })
    }
  }
  close() {
    this.socket.close()
  }
}

let failures = 0
function check(what: string, got: unknown, want: unknown) {
  const ok = JSON.stringify(got) === JSON.stringify(want)
  if (!ok) failures++
  console.log(`  ${ok ? 'ok  ' : 'FAIL'} ${what}: ${JSON.stringify(got)}${ok ? '' : `, not ${JSON.stringify(want)}`}`)
}

const dir = await mkdtemp(join(tmpdir(), 'encantis-chrome-'))
const server = Bun.serve({
  port: 0,
  hostname: '127.0.0.1',
  fetch: async (request) => {
    const file = Bun.file(join(dir, new URL(request.url).pathname))
    return (await file.exists()) ? new Response(file) : new Response(null, { status: 404 })
  },
})
// (a profile of its own; no sandbox, which a server may not allow: the only
// page it opens is the one above)
const browser = Bun.spawn([chrome, '--headless=new', '--no-sandbox', '--remote-debugging-port=0', '--remote-allow-origins=*', `--user-data-dir=${join(dir, 'profile')}`, '--no-first-run', '--window-size=1400,900', 'about:blank'], { stdout: 'ignore', stderr: 'pipe' })

try {
  let said = ''
  let endpoint: string | undefined
  for await (const chunk of browser.stderr) {
    said += new TextDecoder().decode(chunk)
    endpoint = /ws:\/\/([^/]+)\/devtools\/browser/.exec(said)?.[1]
    if (endpoint) break
  }
  if (!endpoint) throw new Error(`Chrome did not start: ${said}`)
  const { Browser } = (await (await fetch(`http://${endpoint}/json/version`)).json()) as { Browser: string }
  console.log(Browser)

  for (const mode of [[], ['-O'], ['--release']]) {
    console.log(`encantis wasm ${[...mode, '--source-map'].join(' ')}`)
    const folder = join(dir, `mode${mode.join('')}`)
    for (const [name, text] of Object.entries(FILES)) await Bun.write(join(folder, name), text)
    const built = Bun.spawnSync([process.execPath, cli, 'wasm', join(folder, 'game.ents'), '-o', join(folder, 'game.wasm'), ...mode, '--source-map'])
    if (built.exitCode !== 0) throw new Error(built.stderr.toString())

    const target = (await (await fetch(`http://${endpoint}/json/new?about:blank`, { method: 'PUT' })).json()) as { id: string; webSocketDebuggerUrl: string }
    const page = await Session.open(target.webSocketDebuggerUrl)
    await page.send('Page.enable')
    await page.send('Debugger.enable')
    await page.send('Page.navigate', { url: new URL(`mode${mode.join('')}/index.html`, server.url).href })
    const script = await page.event('Debugger.scriptParsed', (s) => s.scriptLanguage === 'WebAssembly')
    check('sourceMapURL', script.sourceMapURL, 'game.wasm.map')
    const { frameTree } = await page.send('Page.getFrameTree')
    const { resource } = await page.send('Network.loadNetworkResource', { frameId: frameTree.frame.id, url: new URL(script.sourceMapURL, script.url).href, options: { disableCache: true, includeCredentials: true } })
    check('the map loads', resource.httpStatusCode, 200)
    let json = ''
    for (let eof = false; !eof; ) {
      const part = await page.send('IO.read', { handle: resource.stream })
      json += part.base64Encoded ? Buffer.from(part.data, 'base64').toString() : part.data
      eof = part.eof
    }
    const map = JSON.parse(json) as { sources: string[]; sourcesContent: string[]; mappings: string }
    check('its sources', [...map.sources].sort(), ['game.ents', 'hits.ents'])
    check('their text', map.sources.map((name, i) => map.sourcesContent[i] === FILES[name as keyof typeof FILES]), [true, true])

    const mappings = decodeMappings(map.mappings)
    const where = ({ columnNumber }: Location) => {
      const from = mappings.filter((m) => m.column <= columnNumber).at(-1)?.source
      return from ? `${map.sources[from.index]}:${from.line + 1}` : 'no place'
    }
    const place = (file: keyof typeof FILES, comment: string) => `${file}:${lineOf(file, comment) + 1}`
    const breakAt = async (file: keyof typeof FILES, comment: string): Promise<string> => {
      const line = lineOf(file, comment)
      const at = mappings.find((m) => m.source && map.sources[m.source.index] === file && m.source.line === line)
      if (!at) throw new Error(`no code for ${file}:${line + 1}`)
      const { breakpointId, actualLocation } = await page.send('Debugger.setBreakpoint', { location: { scriptId: script.scriptId, lineNumber: 0, columnNumber: at.column } })
      check(`a breakpoint at ${comment} is set where the map says`, actualLocation.columnNumber, at.column)
      return breakpointId
    }
    const stack = (frames: CallFrame[]) => frames.filter((f) => f.location.scriptId === script.scriptId).map((f) => where(f.location))

    for (let i = 0; i < 100; i++) {
      if ((await page.send('Runtime.evaluate', { expression: 'typeof run' })).result.value === 'function') break
      await Bun.sleep(50)
    }
    // Optimized, a call may have been put in its caller, which then has no
    // frame: only the line itself is sure
    const inStack = (what: string, frames: CallFrame[], want: string[]) => check(what, mode.length ? stack(frames).slice(0, 1) : stack(frames), mode.length ? want.slice(0, 1) : want)
    const both = await breakAt('hits.ents', 'both')
    const run = () => page.send('Runtime.evaluate', { expression: 'run(4)' })
    const ends = async (running: Promise<any>, want: number) => check('the page goes on', (await Promise.race([running, Bun.sleep(20_000)]))?.result.value, want)
    let running = run()
    let paused = await page.event('Debugger.paused')
    const chain = [place('hits.ents', 'both'), place('game.ents', 'more'), place('game.ents', 'run')]
    inStack('it pauses there, with the stack', paused.callFrames, chain)
    if (!mode.length) check('the names of its functions', paused.callFrames.slice(0, 3).map((f: CallFrame) => f.functionName), ['$hits$hit<i32>', '$play', '$run'])
    if (screenshot && !mode.length) await showDevTools(endpoint, target.id)
    await page.send('Debugger.removeBreakpoint', { breakpointId: both })
    await page.send('Debugger.resume')
    await ends(running, 47)
    // (a run of its own: binaryen can put the read of score before the call)
    await breakAt('game.ents', 'score')
    running = run()
    paused = await page.event('Debugger.paused')
    inStack('it pauses at the second, with the stack', paused.callFrames, [place('game.ents', 'score'), place('game.ents', 'run')])
    if (!mode.length) {
      // Steps over, as DevTools does: until the line is another
      const lines: string[] = [where(paused.callFrames[0].location)]
      for (let i = 0; i < 60 && lines.length < 5; i++) {
        await page.send('Debugger.stepOver')
        paused = await page.event('Debugger.paused')
        const now = where(paused.callFrames[0].location)
        if (now !== lines.at(-1)) lines.push(now)
      }
      const bonus = lineOf('game.ents', 'in bonus') + 1
      check('steps', lines, ['game.ents:12', 'game.ents:13', `game.ents:${bonus - 1}`, `game.ents:${bonus}`, 'game.ents:13'])
    }
    await page.send('Debugger.disable')
    await ends(running, 71)
    page.close()
  }
} finally {
  browser.kill()
  await browser.exited
  server.stop(true)
  await rm(dir, { recursive: true, force: true, maxRetries: 5 })
}
console.log(failures ? `${failures} failed` : 'all as expected')
process.exit(failures ? 1 : 0)

// DevTools on the page `id`, as it shows the paused program, in a picture
async function showDevTools(endpoint: string, id: string) {
  const url = `devtools://devtools/bundled/devtools_app.html?ws=${endpoint}/devtools/page/${id}&panel=sources`
  const target = (await (await fetch(`http://${endpoint}/json/new?${encodeURI(url)}`, { method: 'PUT' })).json()) as { id: string; webSocketDebuggerUrl: string }
  const devtools = await Session.open(target.webSocketDebuggerUrl)
  await Bun.sleep(6000)
  const { data } = await devtools.send('Page.captureScreenshot')
  await writeFile(screenshot, Buffer.from(data, 'base64'))
  devtools.close()
  // (while it is open the page is paused for it too)
  await fetch(`http://${endpoint}/json/close/${target.id}`)
}
