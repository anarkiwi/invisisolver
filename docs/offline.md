# Bounded V3 reachability in Z3

This experimental tool asks whether an execution from boot can reach the supplied hexadecimal PC with the supplied score and without violating a global counter bound. **Mini-Zork I remains unsolved by this tool.**

Install the Python requirements and use the [matching dezorkify CLI and MLIR plugin](zil.md#experimental-planner). Set `story` to the path of a matching V3 story. IR 1.7 or later with `--initial-memory` can contain the entire story. Keep the IR, recovered source, models and inputs private.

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

## Table write proofs

IR 1.8 exposes table store equations in `dependencies.table_writes`. The instruction compiler checks each equation with Z3 before using it. It reads stack terms before popping operands. With older IR it lowers the decoded store operands directly. Optional MLIR bounds and queue layouts never constrain the execution query.

To audit a score word and an attribute byte across all objects, use zero-based global and attribute numbers. Omit both options to check the write equations alone. Store the report and SMT-LIB file privately.

```sh
python -m tools.offline.writes "$dir/ir.json" --global-slot 1 --attribute 4 \
    --smt "$dir/writes.smt2" >"$dir/writes.json"
jq 'del(.sites)' "$dir/writes.json"
z3 "$dir/writes.smt2" >"$dir/verdicts"
sort "$dir/verdicts" | uniq -c
```

The checker matches the decoded `storeb` and `storew` instructions by routine and PC and requires exactly one equation per site. Each SMT-LIB query asks whether the effective address, touched bytes, or resulting byte can differ from a direct byte-array update. Each verdict should be `unsat`, one per site in report order. This establishes the transfer for arbitrary operands and memory, assuming valid operand reads. It covers neither instruction reachability nor other kinds of memory writes.

For a backward query, `writes_byte(site, byte, end)` is the exact hit condition. Substitute `byte_after(site, byte, end, previous, value)` into the desired postcondition. This keeps the previous byte on a miss and accounts for both bytes of a big-endian word. A store crossing into static memory faults and leaves the previous byte intact. Reject the fault path when constructing a successful execution.

### Interpreting the alias report

The report labels each site by the first level at which the target bytes can be excluded. A domain that becomes empty yields `inconsistent` so a contradictory premise cannot count as evidence of disjointness.

| Result | Meaning |
|---|---|
| `disjoint` | No operand assignment can successfully write a target byte. |
| `domain` | Exclusion requires the exported operand facts and table bounds to hold. |
| `records` | Exclusion also assumes the recovered queue base and record geometry hold. |
| `possible` | At least one operand assignment satisfies the constraints and overlaps. |
| `fault` | No legal table address exists for the instruction. |
| `unchecked` | No target bytes were requested. |

A `single_start` is a unique starting byte under the reported assumptions. For multiple starts, `start_range` gives an inclusive unsigned minimum, maximum and common stride. Z3 checks that both endpoints have witnesses and excludes out-of-range or misaligned starts. Gaps may remain within this range. The alias test uses the original constraints. These are local possibilities. The proof does not establish that a game execution realizes a particular operand assignment, that the inferred bounds hold throughout a playthrough or that any global has a closed writer list.

## Simultaneous collection deposits

This separate experiment asks for at least `--count` distinct new deposits
in the same final state. The default is one. It preserves the story and its
score rules, replacing the requested ending with a collection check.

Use the private files above and a release build of the solver.

```sh
python -m tools.offline.deposit "$dir/ir.json" "$dir/end.json" "$story" "$dir" \
    --seed 1 --steps 1000000 --turns 100 --count 4 >"$dir/deposit.json"
jq '{status,collection,requested,candidates,actions,feasible,retained,operators,
     supported_targets,effect_steps,attempts,items,score:.replay.score}' "$dir/deposit.json"
```

The query follows the requested score assignment back to an equality on
a child and sibling traversal. A guarded unit increment identifies the
attribute being counted. A unique match supplies the destination, attribute
and full target count. Each eligible object outside the destination at
the first prompt is a candidate. The instruction model computes that
prompt within `--steps`.

### Planning

1. The Rust `--interactions` index links IR writers to parser forms. The
   projection recursively follows producers of parent changes, flags,
   globals, possession, light and incoming room edges. It retains alternative
   paths and groups simultaneous writes.
2. A forward fixed point discards actions without support even when writes
   persist forever. Backward pruning keeps producers of relevant facts.
   Routes with no projected side effects become paths between the remaining
   operators. The graph retains alternative paths with different guards.
3. Z3 chooses one operator per step and enforces guards, updates, frame
   conditions and a lower bound on simultaneous parent matches. It checks
   increasing effect horizons. For multiple items with a recognized load
   limit it minimizes peak carried weight at the first satisfiable horizon.
   Single deposits use total travel length to break ties. If a selected
   expansion exceeds the input cap, Z3 minimizes travel at that horizon.
   Expanding the selected routes yields individual parser inputs.
4. A fresh VM checks the proposed sequence. If the first unmatched effect
   has an observed random guard, prefix audits identify its draw and
   recurring callback. A second Z3 query schedules attempts and idle
   actions for the supplied seed. Further constraints can release carried
   objects after a capacity change and delay departure to avoid moving
   actors. The complete sequence must pass a fresh replay from boot.

`attempts` records input counts and the first unmatched turn for each
proposal. Replay requires a strictly ordered witness for every input.
Each witness checks the projected guards, a matching instruction PC and
the primary effect. Equivalent handler paths can implement the same
command, source room and effect. The report keeps the selected `model_pc`
separate from the observed `replayed_pcs`.

Only `verified` exits successfully. The oracle checks the forbidden state,
absence of death banners, possession immediately before each deposit,
and the conjunction of all direct parent and counted attribute tests.
Repeat the checks from boot or audit the instructions independently.

```sh
target/release/invisisolver "$story" --oracle "$dir/deposit-oracle.json" "$dir/deposit-run.json"
jq -r '.inputs[]' "$dir/deposit-run.json" >"$dir/commands"
target/release/invisisolver "$story" --audit "$dir/ir.json" "$dir/commands" 1
```

### Limits

The projection uses one player, initial container ancestry, recognized
handler shapes and a subset of possible effects. Ambiguous nouns, indirect
writes, changing scope, nested loads and unmodeled events can hide valid
plans or invalidate proposals. Random scheduling models one changing
property per routine. Patrol separation assumes one step per input.
`supported_targets` counts items with a retained writer, without proving
individual or joint reachability.

`--turns` caps the expanded replay. A selected expansion exceeding that cap
returns `over-budget`. A failed replay without a supported refinement returns
`rejected`. A `bounded-unsat` verdict covers only the projected operators and
effect horizon. There is no shortest-input guarantee. Even a verified deposit
query leaves the original ending to be proved separately.
