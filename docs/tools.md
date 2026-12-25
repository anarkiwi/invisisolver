# V3 solver tools

Run the [build and fixture setup](../README.md) including `./prepare.sh` after updates to `vm.patch`. Use trusted V3 images, instruction boundaries and routine headers. The VM can panic on invalid code. All addresses are byte offsets. Disassembler and probe PCs are hexadecimal, JSON addresses are decimal, and debugger numbers are decimal unless prefixed with `0x`.

## Find a command, then inspect it

```sh
z=target/release/invisisolver
game=target/timed.z3
"$z" "$game" --probe --change=global:3 red blue
"$z" "$game" --probe --change=global:3 --debug-hit red blue
```

The second command replays the first match and opens the debugger at the resulting prompt. Use `global 3` to see the switch. To inspect the instruction that changed it, start a new session with `"$z" "$game" --debug` and enter

```text
continue
checkpoint start
watch global 3
input red
diff start
back
registers
clear
step
restore start
input blue
global 3
quit
```

`--debug [--seed=N] [--frotz] [--from=FILE] [--script=FILE]` starts at the initial PC or after the supplied game commands. Use `--debug --witness=REPORT.json [--result=N]` to reopen a saved probe result by zero-based index. The debugger checks story identity, replays the recorded path with the saved RNG settings and verifies the stop, instruction count and output. A script contains debugger commands. Piped input works too. Script errors fail the process.

| Command | Meaning |
|---|---|
| `continue`, `step`, `next`, `finish` | Resume, execute one instruction, step over calls or run until the current frame returns. Breaks and input interrupt these operations. |
| `input TEXT` | Submit a line at an Input stop and run. |
| `back` | Rewind one instruction by replaying from boot, debugger entry, restore or the most recent input. Replay stays within that window. |
| `break PC`, `break routine BASE`, `break opcode NAME` | Stop before execution. BASE points to a routine header. Continuing from a stop executes the current instruction. |
| `break output TEXT` | Pause after matching newly emitted text. |
| `watch REGION`, `read REGION` | Pause after an overlapping write or read. Same-value writes count. |
| `clear` | Remove breakpoints and watches. |
| `registers`, `backtrace`, `output`, `disasm PC` | Inspect frame, stack, transcript or one instruction. |
| `checkpoint NAME`, `restore NAME`, `diff NAME` | Save or restore a session, or compare dynamic bytes with a checkpoint. |
| `memory ADDR [LEN]`, `global INDEX`, `object ID`, `parent ID` | Inspect a region. Globals are zero-based. Object IDs start at one. An object covers its nine-byte entry. |

Save and restore opcodes halt the session. Debugger checkpoints are in memory. Search still snapshots only at prompts. The VM enforces an instruction budget per run in these tools.

## Parallel experiments

```sh
export RAYON_NUM_THREADS=2
"$z" target/suspended.z3 --probe --depth=2 'poet,w' 'poet,west' >target/probe.json
"$z" target/suspended.z3 --disasm --coverage=target/probe.json --handlers --html >target/code.html
"$z" target/suspended.z3 --index target/story.sqlite --coverage=target/probe.json --handlers
"$z" target/suspended.z3 --bench 500 'poet,w' 'poet,west'
```

`--probe [--from=FILE ...] [--depth=N] [--all] [--seed=N] [--frotz] [--pc=HEX | --change=REGION] [--debug-hit] COMMAND ...`

Each file supplies an independent prefix of one game command per line. The default is the first prompt and one round. Every worker reuses its VM. Within a round the order is prefix then command, independent of thread count. Coverage counts edges from the source input PC through the final stop, including the incoming edge to a breakpoint. It excludes prefix execution.

* `--pc` stops before the first matching instruction in a turn. `--change` compares a dynamic region at turn boundaries. Use colons in regions, for example `parent:42` or `memory:0x120:2`.
* With a predicate, results contain matches. Without one, results contain every first-round turn and later turns covering a new edge. `--debug-hit` requires a resumable match.
* By default only distinct successor prompts covering a new edge enter the next frontier. This heuristic can miss solutions, including repeated waits. `--all` expands all distinct prompts within the depth bound. Memory grows with the frontier, seen prompts and retained results.
* Each witness includes its full command path, last-turn output, stop PC and object changes when the layout is supported. Keep the story SHA-256, seed and RNG mode with the commands. Probe runs use actual seeded draws. Use [strong graph search](graph.md) to enumerate random outcomes.
* `--bench REPETITIONS COMMAND ...` runs the same commands independently from the initial prompt with seed 1. JSON Lines report throughput including restoration, input and execution, first without memory tracing and then with tracing. Compare identical workloads and thread counts in release builds.

## Inspect code and persist observations

`--disasm [--pc=HEX ...] [--routine=HEX ...] [--handlers] [--dispatch] [--labels=FILE] [--coverage=FILE] [--html | --json | --dot]`

The default root is the story entry PC. Use explicit PCs, V3 routine headers or ZIL actions and preactions as roots. Combining handler and coverage options adds the story entry. Direct calls and static control flow are followed recursively. Runtime calls in a probe report add observed destinations. Unobserved indirect transfers, computed jumps, dynamically generated code and unreachable data can leave gaps. Static analysis assumes stable instruction bytes.

Open the HTML locally to follow control flow, calls and incoming references. The covered-only filter uses the probe overlay. DOT uses dashed direct calls and dotted additional observed calls. Labels are a JSON object mapping hexadecimal PCs to strings. Coverage also accepts a decimal PC array. Use full reports for story identity checks.

JSON rows give basic block, routine, instruction, literal string, successors, immediate dominator and postdominator, required branch sense where known, and observed calls. Query `xrefs` with keys such as `global:3`, `store:3`, `object:42`, `property:5`, `routine:abc`, `string:abc` and `pc:abc`. Static references depend on literal operands.

`--index DATABASE` takes the same root, label and coverage options. Each SQLite database is tied to one story. Reindexing updates instructions and accumulates references, labels and distinct probe reports transactionally. Tables include initial globals, objects and properties for supported layouts and grammar for recognized ZIL tables. Use the coverage and witnesses views for cumulative observations. Instruction JSON describes the most recent import for that entry.

```sql
SELECT symbol, printf('%x', pc) FROM xrefs JOIN coverage USING(pc)
WHERE symbol = 'global:3';
SELECT probe, json_extract(result,'$.commands') FROM witnesses;
```

## Explain a divergence

```sh
printf 'red\n' >target/red.txt
printf 'blue\n' >target/blue.txt
"$z" "$game" --compare target/red.txt target/blue.txt
"$z" "$game" --slice target/red.txt global:3
```

Both commands accept `--seed=N` and `--frotz`. Comparison aligns executed PCs and input events from boot, reports the first differing writes and traces dependencies of the last common instruction before control flow diverges. With identical paths the slice starts at the first differing write. A slice targets the last execution of `pc:HEX` or the last writers of a region.

Event IDs index the complete execution. Turn zero is startup. Reads pair a slot with its last writer ID or null. Writes pair a slot with its final byte or null for frame slots. Frame slots start at `0x100000 + depth * 65536`, with locals at offsets 0–14 and stack entries from 16. The control link uses observed calls and branch postdominators. Slices explain recorded dependencies on one path. They can overapproximate dependencies within an instruction and omit untracked effects such as RNG state and external I/O. Full traces consume memory proportional to execution length.

## Rust integration

The library exposes `machine`, `Vm`, `probe::Probe::search`, `dis::report` and the debugger frontend. The CLI delegates to the same library. The solver, disassembler and debugger share the patched interpreter decoder. `src/dis.rs` supplies traversal for lifting and victory analysis. `src/provenance.rs` drains instruction events only during detailed replay.
