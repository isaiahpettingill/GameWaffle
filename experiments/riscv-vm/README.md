# WaffleScript → RV64 → libriscv experiment

This branch keeps the current player unchanged. The experiment takes the same WaffleScript parsed by Studio, validates it with the normal compiler, and lowers the supported tick statements to Cranelift IR. Cranelift emits RV64 machine code ahead of time. The tool writes a small executable ELF. A Linux host then runs it with libriscv, with or without its native binary translator.

## What it covers

- One self-contained `on tick` handler with fixed-count `repeat`, `global.total` and `global_real.total`, checked scalar arithmetic, and `if action.a`.
- Guest numeric state stays in an aligned 16-byte record. The compiled tick keeps intermediate values in guest registers and writes the record on return. The input query uses a register-only `ecall` to a host callback that reads the same A-button bit used by GameWaffle. The callback is a benchmark adapter, not the complete GameWaffle host API.
- Unknown statements and unsupported types fail compilation. Integer overflow and nonfinite real results trap instead of silently changing the result. This is not yet a production fallback for GameWaffle's arbitrary-precision integers.
- Guest code has a read/execute segment, a bounded guest arena and stack, a per-call instruction budget, and no guest OS services. The translated run leaves bounds checks and instruction metering enabled and verifies that translation was installed.

This does not run arbitrary cartridges. Events other than tick, engine commands, waits, saves, enums, strings, and full multiplayer replay still need lowering or an explicit fallback. No change to the cartridge format or ABI is proposed here.

## Reproduce on Linux

Use the GameWaffle Rust and Node tools, CMake, and GCC. Use the same CPU for both timing commands if possible. The libriscv revision is pinned to [1c2860f](https://github.com/libriscv/libriscv/tree/1c2860f6108fb7678fee139a71b2067d60a9e1ed).

From the repository root:

```sh
npm ci
npm run build
p=experiments/riscv-vm
out=$(mktemp -d)
git clone https://github.com/libriscv/libriscv.git "$out/libriscv"
git -C "$out/libriscv" checkout 1c2860f6108fb7678fee139a71b2067d60a9e1ed
cargo build --locked --release --manifest-path "$p/Cargo.toml"
node "$p/fixtures.mjs" "$out" web-built/runtime
for name in integer real host call0 call1 call64; do
  "$p/target/release/gamewaffle-riscv-aot" "$out/$name.json" "$out/$name.elf"
done
cmake -S "$p" -B "$out/build" -DLIBRISCV_SOURCE="$out/libriscv" \
  -DCMAKE_BUILD_TYPE=Release -DCMAKE_CXX_FLAGS=-march=native
cmake --build "$out/build" --parallel
CFLAGS='-O3 -march=native' "$out/build/bench-riscv" "$out"
```

The runner also compares 0, 1, and 64 calls in a tick. The 1−0 difference estimates an isolated call, and the (64−1)/63 slope estimates repeated calls. Both include the guest call and return, the single register-only input query, and, for the slope, loop control. Neither includes an engine operation such as spawning a sprite.

To include the native asmjit JIT, configure with `-DRISCV_ASMJIT=ON -DRISCV_ASMJIT_TAG=6787d8e7394e5b44975a150565b8985e8a1e818c`. The runner verifies that asmjit actually installed the translation before timing it.

The default timing starts translation with an empty cache. Set `GW_RISCV_CACHE=1` to enable libriscv's local translation cache, and repeat to measure cached startup. `GW_RISCV_VERBOSE=1` shows the guest and translation setup. Production use could ship an embedded native translation instead of invoking a C compiler on the player's device; that is not measured here.

## Local results

Intel Core Ultra 9 285, Linux x86_64 under WSL2, one pinned CPU, Node 26.10 for the current GameWaffle WebAssembly runtime, and GCC 13.3 for libriscv native translation. Median of five samples after a 2,000-tick warmup, in nanoseconds per loop iteration:

| Workload | Current GameWaffle interpreter | Current real JIT | libriscv threaded | libriscv translated |
|---|---:|---:|---:|---:|
| Checked integer update | 39.7 | — | 8.8 | 0.7 |
| 15 real multiply/add pairs | 500.7 | 156.1 | 169.8 | 22.5 |
| Query one input bit, conditionally update an integer | 39.5 | — | 16.8 | 3.8 |

The three uncached native translations took about 34–62 ms for machine creation and the first call, measured separately from steady state. Loading the same native translations from a warm cache brought this down to about 0.1 ms per fixture. AOT generation and ELF I/O are outside those timings. All runs verified the final counters; the guest host-call test also counted the expected calls.

These numbers compare equivalent script results, not full games or equal host overhead. GameWaffle advances an actual empty room and uses its normal scheduler and variable storage. The guest calls only the compiled tick and keeps totals in registers. The input bridge has no physics or rendering work. The results are evidence that the backend is worth testing on real cartridges, not a claim that games will run 7–57× faster. A fair production comparison needs a native GameWaffle baseline and a playable workload that exercises engine calls and save/restore.

## Browser comparison

The pinned libriscv revision has an RV64-to-WebAssembly binary translator for wasm32 Emscripten. This is separate from asmjit and from the threaded interpreter. See [the Wasm emitter](https://github.com/libriscv/libriscv/blob/1c2860f6108fb7678fee139a71b2067d60a9e1ed/lib/libriscv/wasm/wasm_emit.cpp). Directly targeting Wasm avoids translating RV64 at runtime and can import the engine directly.

Generate a direct Wasm version of the same fixtures with WABT's `wat2wasm`. Build the libriscv path with Emscripten using the same RV64 test ELF files. Point `CHROME_BIN` at Chromium or Chrome and make `playwright-core` available to Node:

```sh
node "$p/wasm-fixtures.mjs" "$out"
emcmake cmake -S "$p" -B "$out/browser" -DLIBRISCV_SOURCE="$out/libriscv" \
  -DRV64_FIXTURES="$out" -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_CXX_FLAGS=-fwasm-exceptions -DCMAKE_EXE_LINKER_FLAGS=-fwasm-exceptions
cmake --build "$out/browser" --parallel
node "$p/bench-web.cjs" "$out" "$out/browser/bench-riscv.mjs" web-built/runtime
```

Use `-` for the Emscripten module to benchmark direct Wasm and the current runtime alone. The direct backend covers the same subset as the RV64 experiment, not the full GameWaffle ABI. The browser harness measures both a JavaScript import and a Wasm import; both implement the same input adapter and count their calls.

On the same machine, Chrome 158 and Emscripten 6.0 produced these medians (ns/iteration):

| Browser path | Checked integer | 15 real multiply/add pairs | Host-query workload |
|---|---:|---:|---:|
| Current GameWaffle (real JIT enabled) | 42.4 | 153.9 | 43.8 |
| Direct Wasm, JavaScript import | 0.4 | 17.9 | 4.0 |
| Direct Wasm, Wasm import | 0.4 | 17.7 | 1.8 |
| RV64 through libriscv's browser interpreter | 9.7 | 312.5 | 26.6 |

Isolated host crossing estimates (ns):

| Path | Single call above an empty tick | Per call in a batch |
|---|---:|---:|
| Native libriscv threaded | 15.5 | 16.1 |
| Native libriscv asmjit (JIT) | 9.3 | 9.4 |
| Native libriscv optimized C translation | 4.4 | 4.3 |
| Browser libriscv threaded | 20.2 | 18.6 |
| Direct Wasm → JavaScript | 4.7 | 3.9 |
| Direct Wasm → Wasm | 2.9 | 1.9 |

The RV64-to-Wasm backend compiled and linked our integer test in the Emscripten build, but did not return from its first tick. The browser harness isolates each libriscv run in a worker and stops a stalled run. Do not treat the interpreter results as translated results. Asmjit ran in about 0.2 ms of startup per fixture on native Linux, but optimized C translation was faster in the timed guest loops.
