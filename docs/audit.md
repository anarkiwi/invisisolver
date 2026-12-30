# Checking V3 predictions against the VM

Prepare a [matching ZIL IR sidecar](zil.md#experimental-planner). Keep story files, sidecars, transcripts and detailed reports private. This example uses jq to extract only commands from a successful script.

```sh
set -eo pipefail
umask 077
solver=target/release/invisisolver
"$solver" target/zork1.z3 --play tests/scripts/zork1.rhai --seeds=1 --trace |
    jq -er 'select(.passed).turns[] | .command // empty' >target/commands.txt
echo '{"1":["look","nonsense"],"25":["kill me with sword","drop sword"],"29":["north","wait"],"31":["wait"]}' >target/probes.json
"$solver" target/zork1.z3 --audit target/zork1.json target/commands.txt 1 \
    target/probes.json --watch=986a,9875,987b,987e,a855
```

Each line supplies one command, including empty lines. The optional JSON file maps one-based command numbers to alternative inputs. Each alternative runs from the state immediately before that command. The original route resumes with its own memory, call stack and random state. Probe numbers and example hexadecimal addresses above correspond to the fixture and script order.

## What a pass establishes

The model starts with the initialized story memory, initial PC and seed. It uses the recovered instructions and routine table to predict the opening and each command up to input or quit **before** the reference VM runs that segment. No later state is copied back. The audit checks input buffers, ordered instruction addresses, writes, calls and arguments, returns, branches, random draws, stop PC, memory and frames. Missing instructions, unsupported operations, budget exhaustion and discrepancies fail the run. The error identifies the opening, command or probe.

The JSON report separates route and probe coverage. Compare visited sites to recovered sites, inspect operations at unvisited sites and check how many conditional branches took both outcomes. Death banners are observations from VM output. The model skips text rendering. Its input support covers printable ASCII within V3 buffer limits.

## Symbolic coverage

At routine entry the model also evaluates expressions over the incoming locals and globals. It follows arithmetic, comparisons and direct assignments along the fallthrough path, stopping at a taken branch or an unsupported operation such as a call. It checks predicted global writes and branch decisions against the corresponding VM events. The report counts these separately from concrete execution.

Use `--watch` with hexadecimal routine and instruction addresses. A routine ID exposes its summary when available. Terms are indexed from zero and refer to earlier terms by index. Effects give the decimal instruction address, effect and event offset after the call. A branch is taken when the truth of its term matches the specified boolean. A write gives the zero-based global index and value term. Instruction addresses report execution and forecast counts.

For example, inspect the score routine at `986a`. The write at `987e` requires the incoming score plus local 1 to equal 350 and global 107 to be zero. Compare this with the ending at `a855`. Executing an instruction establishes concrete coverage. Deriving the conditions that reach it through callers, object state and scheduled actions requires further symbolic analysis.

A pass establishes agreement on the supplied paths. It does not establish victory, coverage of all possible inputs or autonomous command selection. Verify victory separately and keep scripted commands out of planning.
