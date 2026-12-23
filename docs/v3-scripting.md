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
classes, arbitrary imports, pointers and recursion are not allowed. The module
class can declare scalar or owned record fields; Blockly exposes the matching
object declaration and property blocks. Game inventories can own instances of
these classes. Defaults, nested records and updates use the same engine-owned
collection API as other records. Static routines remain the module's callable
API: there is no arbitrary guest heap, inheritance or implicit `this`.

For example, create an Item module and define its class:

```ts
export class Item {
  value: i64 = 3;
  label: string = "ready";
}
```

In the Game script, declare an inventory with Item as its allowed type; use the
existing Inventory append, get and set blocks to create and edit instances.
Every class also has a default inventory named after its module. Instance
methods are non-static methods in the class, or functions/procedures marked
Instance method in the existing routine editor.

```ts
export class Item {
  value: i64 = 3;
  add(amount: i64): void {
    gw.wait(2);
    this.value += amount;
  }
  read(): i64 {
    return this.value;
  }
}
```

Call `Item.add("items", 1, 4)` or drag the module routine into the Blockly
editor and supply the inventory, one-based object index and amount. The
runtime binds a stable record identity for the duration of the invocation.
Removing an earlier record does not change the receiver; removing the
receiver itself causes a script error instead of modifying a different object.
Identities and pending method invocations survive engine save/restore.
Stack locals, enum payloads, match arms, range loops, entity loops and contact
loops compile to resumable WASM control flow. Shader chains use the same Rust
shader commands through straight-line bridges.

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
  saves its continuation PC, wake tick and typed procedure parameters, lexical locals, enum payloads and iterator counters with the engine
  save. Guest heaps and stacks are not saved.
* Debugger: a cartridge carries a PC-to-AssemblyScript file/line map, including inlined module procedures. Authored AssemblyScript text (including comments and blank lines) is retained in the project and used when it still describes the block tree; otherwise Studio regenerates it. The browser debugger steps real guest continuation states and supports breakpoints at these locations. Synchronous function calls execute atomically within the calling state.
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
browser Studio includes a service-worker AssemblyScript compiler. It validates
the draft in Rust, compiles missing event guests in the browser, and retries
the transaction with the guest artifacts before committing the draft. No
Node server is needed. The compiler is a separate module of the service worker; the player does
not include it.

V3 remains an experimental restricted language. Class instances are engine-owned
records, not arbitrary AssemblyScript references. Instance procedures support
the same control flow as other procedures. Value functions have typed return
values, stack locals, multiple statements, branches and loops. They can call
other synchronous routines and recurse (including mutually recursive routines).
The editor warns about recursion; depth is limited to 128 and synchronous code
has a bounded instruction budget. Functions must return on every path and
cannot wait. Recursive procedures must also be synchronous. Commands that
require asset discovery or special resumable constructs stay in events or
non-recursive procedures. A class
receiver is a top-level inventory object, not an arbitrary heap reference.
Shader chains accept up to 512 dynamic values, bounded by the existing shader
uniform limits. The schema audit compiles executable command/reporter cases,
but is not an exhaustive behavioral equivalence proof for every argument or
asset. Compile-time property blocks remain in the existing engine compiler.
Source mapping is to authored AssemblyScript, not optimized WASM instructions. The legacy WaffleScript file still serves as an intermediate storage format.
Unsupported blocks fail compilation. The authoring subset
has i64, f64, boolean and string, with wrapping integer arithmetic. It does
not expose the full AssemblyScript language. Treat V3 cartridges as
experimental; the new guest/host boundary has not had a security audit.
