# GameWaffle V3 scripting branch

V3 is an opt-in cartridge runtime (ABI 48). Existing projects continue to use
V2. To develop a V3 project, start the native Studio with `npm start`, or the Node-hosted browser Studio with
`npm run studio:browser` and select **Game → Scripting → V3**. You can also
set `"scriptRuntime": "v3"` in project.json before running the Node cartridge
compiler. HTML exports, desktop players and the Android player share the V3 cartridge format.

## Authoring

Blockly's typed tree is still the canonical source. The existing toolboxes,
drag-in functions and constructs, script surfaces and module creation remain
available. The **V3 AS** text tab round-trips to the same tree. A class in that
restricted text syntax must match a module created in Studio. Standalone
classes, arbitrary imports, pointers, recursion and heap fields are not allowed.
The module class currently represents a namespace of static routines, not a
general-purpose object model.

The shared command and reporter schema lives in src/schema.mjs. The compiler
generates resumable AssemblyScript event functions and compiles them to WASM
with asc. A V3 event never executes its legacy control-flow bytecode. For
engine commands and reporters, a small straight-line adapter generated from
the existing compiler calls the same Rust handlers as V2.

## Runtime and state

* Web: the browser's WebAssembly engine instantiates the guest. A validated
  rewrite adds an independent loop/function budget and limits memory.
* Desktop (x86-64/aarch64 Linux, Windows and macOS): Wasmtime with Cranelift JIT,
  bounded fuel and memory. No WASI or ambient filesystem/network capabilities.
* Android (arm64-v8a and x86_64): Wasmi, a bounded interpreter. The player does
  not require JIT executable memory.
* All persistent scalar game state lives in the existing Rust variable tables.
  Module static keys use the same namespace as V2. Each suspended invocation
  saves its continuation PC, wake tick and typed procedure parameters and loop counters with the engine
  save. Guest heaps and stacks are not saved.
* The engine retains its existing event scheduler, physics, actor lifecycle,
  rendering and audio. V2 cartridges and the shared engine-command bridge
  still use the previous Runtime handlers.

## Tests

```sh
npm ci
npm run check:v3
node packaging/check-v3-engine.mjs /tmp/v3.waffle
cargo run --manifest-path runtime/Cargo.toml --example check-v3 -- /tmp/v3.waffle
cargo run --manifest-path runtime/Cargo.toml --features portable-wasm --example check-v3 -- /tmp/v3.waffle
```

The first test covers the restricted source, WASM lowering and reference
scheduler. The second creates a signed ABI 48 cartridge; the Rust example
executes it, suspends an event, and restores the continuation from an engine save.

## Limitations

Native Studio sends the validated project draft to the same AssemblyScript
compiler as the Node-hosted Studio. Desktop packaging stages a dedicated Node
compiler tool directory; the player itself does not need Node. The standalone
offline web Studio compiler still rejects V3 projects. Use the Node-hosted or
native Studio for V3 authoring and export.

V3 is not yet a complete replacement for V2 script coverage. Module instance fields, some advanced record/collection operations, reporters
and complex constructs, debugger source mapping, and other advanced features
need integration. Unsupported blocks fail compilation. The authoring subset
has i64, f64, boolean and string, with wrapping integer arithmetic. It does
not expose the full AssemblyScript language. Treat V3 cartridges as
experimental; the new guest/host boundary has not had a security audit.
