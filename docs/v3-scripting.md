# GameWaffle V3 scripting branch

This branch starts the scripting-language replacement. It is an experimental
execution core, not an engine/player release. The existing V2 player and cartridge
ABI remain intact. Studio's **V3 AS** tab is an opt-in authoring view.

## Design

* Blockly's existing typed tree is the canonical authoring model. Existing
  toolboxes, function blocks, constructs, file selection and module creation
  stay available. Text round-trips to that tree instead of maintaining a second
  independent list of game operations.
* The V3 API catalog comes from `src/schema.mjs`: the same command names,
  argument order, readings and reporters used by Blocks.
* The restricted AssemblyScript text frontend accepts event functions,
  scalar constants, module imports, static module routines, conditions, loops,
  and named API calls. A class must match an existing Studio module. Raw class
  creation in an entity, room or game script is rejected.
* `lowerV3` translates the event tree into AssemblyScript source. `compileV3`
  compiles that source using the actual AssemblyScript compiler, without the
  GameWaffle register interpreter or Cranelift.
* `V3Runtime` instantiates and executes the generated WebAssembly module with
  a capability adapter. A guest cannot directly access engine structures.
  Only the compiler-generated guest is trusted: do not accept arbitrary WASM
  artifacts from untrusted cartridges with this prototype runner.
* The first supported types are signed i64, finite f64, bool and string. Integer
  arithmetic wraps at 64 bits (a deliberate difference from V2's big integers).
  There are no user-defined heap objects, mutable guest globals, unmanaged
  pointers, arbitrary imports, recursion or general-purpose AssemblyScript
  escape hatches in this authoring subset.

## State and scheduling

An event is compiled to an explicit state machine. The scheduler runs a
bounded number of states at each simulation tick. A wait sets a wake tick and
returns the next state; loops automatically yield on their budget.

All persistent state is owned by the host. Entity-local, global, flag, module
static and event-frame slots have independent typed keys. A fresh guest
instance can run any continuation: the guest heap and stack are not saved.
State snapshots include script identity, tick, typed variables and suspended
frames. Restore checks program identity and continuation bounds before swapping
state. The budget is shared by the scheduler, with round-robin ordering across
unfinished events. Engine state and guest state will need to be snapshotted
together in the eventual Rust integration.

## Test

```sh
npm ci
npm run check:v3
```

The test compiles AssemblyScript to real WASM, verifies class/module restrictions
and text-to-block round trips, executes API calls, tests entity-local state,
waits, save/restore, and budget yielding across two actors.

## Remaining integration

Studio saves the V3 text surface through the existing compatibility script
format; it does not yet save canonical .ts module files. The native/HTML
cartridge player still uses the V2 VM. A subsequent integration must:

1. Move the V3 compilation entry into the cartridge compiler (including the
   Rust/web Studio compiler). Define a V3 cartridge ABI and source/debug mapping.
2. Implement the engine capability adapter against the Rust runtime's actual
   commands, reporters, events, scope and actor lifecycle. Choose a portable
   WASM interpreter/engine for native and restricted platforms.
3. Replace the V2 script scheduler for V3 cartridges, and integrate the new
   continuation snapshots with engine saves, checkpoints and rollback.
4. Complete the restricted text/block coverage (initial-property and
   collection editors, full arithmetic/reporters, parameterized suspending
   procedures, local bindings, enums, module-defined record fields).
5. Add the full project/player and editor end-to-end test suite.

The legacy interpreter is retained only for the existing player while the
new path is developed; this branch must not be described as a complete V3
engine until the real cartridge player runs the new WASM modules.
