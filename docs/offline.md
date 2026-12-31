# Bounded V3 reachability in Z3

This experimental tool asks whether an execution from boot can reach the supplied hexadecimal PC with the supplied score and without violating a global counter bound. **Mini-Zork I remains unsolved by this tool.**

Install the Python requirements and use the [matching dezorkify CLI and MLIR plugin](zil.md#experimental-planner). Set `story` to the path of a matching V3 story. IR 1.7 with `--initial-memory` can contain the entire story. Keep the IR, recovered source, models and inputs private.

```sh
umask 077
python -m pip install -r requirements.txt
dir=target/private
mkdir -p "$dir"
dezorkify zil "$story" --ir "$dir/ir.json" --initial-memory >"$dir/story.zil"
jq '{story_sha256,win,never}' tests/oracles/minizork.json >"$dir/end.json"
python -m tools.offline "$dir/ir.json" "$dir/end.json" \
    --seed 1 --steps 1000000 --timeout-ms 60000 >"$dir/result.json"
```

The step bound counts executed instructions before reaching the target. The timeout applies to the Z3 search after compilation and simplification. Only `sat` returns success. The JSON result includes Z3 statistics and the opcodes excluded from traversal. An `unknown` result gives no feasibility verdict. An `unsat` result applies only within the stated bound and model.

## Model

Each instruction has a recursive Z3 predicate on memory, the stack, frame pointers, RNG state, remaining input tokens and remaining steps. The predicate holds at the requested ending or if a legal transition satisfies its successor's predicate with one fewer step. The compiler substitutes the configured boot state into the entry predicate and simplifies closed transitions. Z3 determines the input list, branch outcomes, call targets and return path. The query unfolds from boot. It does not derive a plan by recursively expanding writers of the goal before execution.

The model uses big-endian byte arrays, 16-bit words, the interpreter's seeded and counting RNG modes, and the live V3 object tree and property headers. Reads consume a symbolic list of dictionary addresses with a zero delimiter for each input line. This limits candidates to printable ASCII dictionary spellings separated by single spaces and fitting the text and parse buffers. Screen output has no modeled effect. The compiler assumes well-formed objects, unmodified instruction and dictionary layouts and the default V3 header settings. It excludes paths through save, restore, restart, stream selection and verification. A quit has no successor.

## Independent check

Treat a satisfiable model as a candidate. Check it with the [Rust oracle](oracle.md) on the original story. This uses the same terminal condition and forbidden state as the query. No strategy milestones enter the model.

```sh
jq -e 'select(.status=="sat") | {seed,inputs}' "$dir/result.json" >"$dir/run.json" &&
jq '. + {version:2,milestones:[{id:"ending",reach:.win}],require:["ending"]}' \
    "$dir/end.json" >"$dir/oracle.json" &&
target/release/invisisolver "$story" --oracle "$dir/oracle.json" "$dir/run.json"
```
