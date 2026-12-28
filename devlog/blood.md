---
kind: Comparison
date: 27 December 2026
description: I let Blood pick the winner. Encantis won by three bytes. Then I let JavaScript have a turn.
image: /site/share.png
---

# Blood vs. Encantis, judged by Blood

Since I wrote [Encantis](/), it seems only fair to let [Blood](https://blood-lang.org/) do the comparison. They even put a function for it on their home page.

```blood
fn longer(x: str, y: str) -> view str {
    if x.len() >= y.len() { x } else { y }
}
```

`longer("Blood", "Encantis")`

Encantis wins by three bytes. I'm happy to reverse the arguments if anyone doubts the methodology.

The part I like is `view`. Give `longer` two strings you own and it lends you the longer one. Move either one before your last use of the result and [Blood objects](https://github.com/anomalyco/blood/blob/v0.0.25/docs/features/ownership-spec.md#L93-L107). No copies, no lifetime annotations.

Here's my version in Encantis, using byte slices.

<!-- spec:begin compile -->

```ents
export memory

export func longer(a: []u8, b: []u8) -> []u8 =>
  if a.len >= b.len { a } else { b }
```

<!-- spec:end -->

The part I like here is `export`.

## Can I have both numbers back?

I started tinkering with Encantis [in 2021](0.1.md) because I like writing WebAssembly by hand. I just want to spell `(i32.add (local.get $a) (local.get $b))` as `a + b`.

A byte slice is two numbers, an address and a length. In Blood 0.0.25 an exported function can take a slice, but can't return one directly. [The FFI guide](https://github.com/anomalyco/blood/blob/v0.0.25/docs/guide/ffi.md#L20-L24) suggests packing both numbers into a `u64` or passing in a place to write the length.

WebAssembly can [return two numbers](../docs/encantis.md#what-the-host-sees). So I return two numbers.

With `Blood` at byte 16 and `Encantis` at byte 21 in the module's memory, here's the entire exchange with JavaScript.

```js
const { memory, longer } = instance.exports
const [ptr, len] = longer(16, 5, 21, 8)  // [21, 8]
const winner = new Uint8Array(memory.buffer, ptr, len)
```

Encantis 0.9.1 with `--release` gives me a **134-byte module**, including the checks that both inputs fit in memory.

<style>
.longer { padding: 1rem 1.2rem; border: 1px solid var(--rule); border-radius: 10px; background: var(--sheet); font: 0.9rem/1.5 var(--sans); }
.longer p { margin: 0 0 0.8rem; }
.longer .bytes { display: grid; grid-template-columns: repeat(13, minmax(0, 1fr)); gap: 3px; margin-bottom: 0.8rem; text-align: center; font-family: var(--mono); }
.longer small { display: block; color: var(--muted); font-size: 0.65rem; }
.longer .bytes span { display: block; padding: 0.4em 0; border-radius: 4px; background: var(--wash); }
.longer .won span { background: var(--accent); color: var(--paper); }
.longer .note { margin: 0.8rem 0 0; color: var(--muted); }
</style>
<figure class="longer" id="longer" aria-label="Try the compiled function" hidden>
<p>The 134-byte module, running in this page: <code id="longer-call"></code> gives <code id="longer-pair"></code></p>
<div class="bytes" id="longer-bytes" aria-hidden="true"></div>
<p>Winner: <strong id="longer-name"></strong> (<span id="longer-count"></span>)</p>
<div class="actions"><button type="button" class="button" id="longer-swap">Reverse arguments</button><button type="button" class="button primary" id="longer-write">Overwrite winner</button></div>
<p class="note" id="longer-note" aria-live="polite">Change the winning bytes without calling the function again.</p>
</figure>
<script type="module">
// encantis wasm longer.ents --release (0.9.1), from the source above
const hex = "0061736d01000000010f026000027f7f60047f7f7f7f027f7f030201010503010001071302066d656d6f72790200066c6f6e67657200000a4d014b002000452001410047712000ad2001ad7c3f00ad42108656720440000b2002452003410047712002ad2003ad7c3f00ad42108656720440000b200120034f04002000200105200220030b0b"
const { instance } = await WebAssembly.instantiate(Uint8Array.from(hex.match(/../g), s => parseInt(s, 16)))
const { memory, longer } = instance.exports
const $ = id => document.getElementById("longer-" + id)
const enc = new TextEncoder(), dec = new TextDecoder()
const row = new Uint8Array(memory.buffer, 16, 13)
row.set(enc.encode("BloodEncantis"))
let flipped = false, changed = false, count = 0, winner
const cells = Array.from(row, (_, i) => {
  const cell = document.createElement("div"), address = document.createElement("small"), letter = document.createElement("span")
  address.textContent = i + 16
  cell.append(address, letter)
  $("bytes").append(cell)
  return cell
})
function render() {
  const start = winner.byteOffset
  cells.forEach((cell, i) => {
    cell.lastChild.textContent = String.fromCharCode(row[i])
    cell.classList.toggle("won", i + 16 >= start && i + 16 < start + winner.length)
  })
  $("name").textContent = dec.decode(winner)
  $("count").textContent = count + (count === 1 ? " call" : " calls")
  $("write").textContent = changed ? "Restore winner" : "Overwrite winner"
  $("swap").disabled = changed
}
function run() {
  const args = flipped ? [21, 8, 16, 5] : [16, 5, 21, 8]
  const [ptr, len] = longer(...args)
  count++
  winner = new Uint8Array(memory.buffer, ptr, len)
  $("call").textContent = `longer(${args.join(", ")})`
  $("pair").textContent = `[${ptr}, ${len}]`
  render()
}
$("swap").onclick = () => {
  flipped = !flipped
  run()
  $("note").textContent = "Same eight bytes, even in the rematch."
}
$("write").onclick = () => {
  changed = !changed
  winner.set(enc.encode(changed ? "COBOL-85" : "Encantis"))
  render()
  $("note").textContent = changed ? "Same address, same length, new winner, and no new call." : "The original bytes are back. Still no new call."
}
run()
document.getElementById("longer").hidden = false
</script>

Of course, `winner` still points at the original eight bytes.

```js
winner.set(new TextEncoder().encode("COBOL-85"))
new TextDecoder().decode(winner)  // "COBOL-85"
```

COBOL just won a contest it didn't enter. I didn't even call `longer` again.

## What I'd steal from Blood

Neither compiler controls what JavaScript writes to exported memory. I can get into much the same trouble in pure Encantis, though.

I reach for Encantis when I already have an app and the part I'm missing is `solve(board)`. In [Monkey Fist](https://monkey-fist.creationix.com/web/), when you tap **Hint**, I want to keep the answer and throw away every wrong turn the solver took getting there.

So [the solver](https://github.com/creationix/monkey-fist/blob/main/encantis/src/gen.ents#L157-L175) writes its plan into a separate buffer and releases all its scratch space in one go. The browser runs the Wasm. The native apps [run C generated from that same module](monkey-fist).

If I accidentally hand back a slice of scratch space, Encantis lets me. My test might even pass. Nobody's written COBOL over it yet.

[Blood rejects a slice escaping its arena](https://github.com/anomalyco/blood/blob/v0.0.25/docs/features/ownership-spec.md#L109-L112). [I want that check in Encantis](https://github.com/creationix/encantis/issues/792).

## So which one?

Choose Blood to write a program. It's a general-purpose language for servers, command-line tools and native apps, with UI, SQL and HTTP libraries, and its compiler keeps track of who owns what. For now, it also calls itself early pre-alpha and says not to use it in production.

Choose Encantis to write a module: the solver, the codec, the inside of a game, where you care where each byte is and want to know which instructions a line becomes. It's pre-1.0 and still changing too.

If you would otherwise write Rust and wish it were shorter, look at Blood. If you would otherwise write WebAssembly text, or C aimed at the browser, that's what Encantis is for. A page can load a module of each.

The sizes, the mistakes each compiler catches, and how Blood's checker works are in [the details](blood-details.md).
