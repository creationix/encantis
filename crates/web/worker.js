// The Encantis language server in a web worker: the host of the wasm module
// that crates/web builds. The first message the worker is sent is the module,
// compiled (a WebAssembly.Module) or as its bytes. Every other one, each way,
// is a message of the Language Server Protocol, as an object: what
// vscode-languageclient/browser sends to a worker.

let module
let wasm
let timer
const encoder = new TextEncoder()
const decoder = new TextDecoder()

self.onmessage = ({ data }) => {
  if (!module) {
    module = data instanceof WebAssembly.Module ? data : new WebAssembly.Module(data)
    start(new Uint8Array())
    return
  }
  const message = encoder.encode(JSON.stringify(data))
  buffer(message.length).set(message)
  call('receive')
  clearTimeout(timer)
  if (data.method === 'exit') self.close()
  else timer = setTimeout(idle)
}

// Where no message waits there is time for the diagnostics of a document
function idle() {
  if (call('idle')) timer = setTimeout(idle)
}

// Starts the module, with this in its memory
function start(memory) {
  wasm = new WebAssembly.Instance(module).exports
  const pages = (memory.length - wasm.memory.buffer.byteLength) / 65536
  if (pages > 0) wasm.memory.grow(pages)
  new Uint8Array(wasm.memory.buffer).set(memory)
}

// The buffer in the module's memory, made as long as this. (The memory may
// grow for it, and is another ArrayBuffer then.)
function buffer(length) {
  const at = wasm.buffer(length)
  return new Uint8Array(wasm.memory.buffer, at, length)
}

// Calls `receive` or `idle` and posts the messages that go back; gives how
// many. A call that ends the module is made again as one that failed, with
// the memory as it was.
function call(name) {
  const memory = new Uint8Array(wasm.memory.buffer).slice()
  let length
  try {
    length = wasm[name](false)
  } catch (error) {
    console.error(error)
    start(memory)
    length = wasm[name](true)
  }
  const messages = length ? JSON.parse(decoder.decode(buffer(length))) : []
  for (const message of messages) self.postMessage(message)
  return messages.length
}
