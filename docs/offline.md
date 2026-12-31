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

## One new deposit

This separate experiment reduces a collection goal to depositing one qualifying item.
It leaves the story and its score rules unchanged. With the private files above
and the release solver built, run

```sh
python -m tools.offline.deposit "$dir/ir.json" "$dir/end.json" "$story" "$dir" \
    --seed 1 --steps 1000000 --turns 24 >"$dir/deposit.json"
jq '{status,collection,candidates,actions,item,replay}' "$dir/deposit.json"
```

The compiler follows an assignment of the requested score through a guarded
equality to a child and sibling traversal. It uses a positive attribute test on
a unit increment to identify the counted items. It requires a unique match.
The full target count remains in the report. The reduced goal is a new direct
child of the recovered holder with that attribute.

The instruction model supplies the first prompt memory within `--steps`.
The Rust `--interactions` command indexes IR writers and parser forms without
trying player commands. Starting at the alternative parent writes, the planner
follows possession requirements, attribute writers and incoming room edges to
a fixed point. Z3 chooses one grounded command per turn. It checks increasing
lengths through `--turns`, updating the projected value written by each command
and preserving every other modeled value.

The projection supports a single actor, unary acquisition, binary transfers
requiring possession, unary flag changes, and direct or attribute-gated exits.
It uses initial container ancestry for location and treats global guards as
fixed. It assumes a gate can be operated from the exit source. Parser ambiguity,
nested visibility, additional effects, event routines and dynamic exits can
invalidate a plan or hide a shorter one. `bounded-unsat` only covers the
projection. The first satisfiable candidate is replayed once.

Replay requires a strictly ordered witness for every turn. The command, starting
room and projected effect identify alternative IR sites. Each witness requires
its own guards at the preceding prompt, its PC in the execution trace and its
effect at the next prompt. A movement PC identifies the exit reader. The report
separates Z3's selected `model_pc` from `replayed_pcs` because an object handler
can implement the same change as a general verb handler.

Only `verified` exits successfully. A fresh Rust VM checks the original story,
the forbidden state, possession immediately before deposit, final direct
containment, the counted attribute and the absence of death banners. This
verdict concerns one transfer. A full win still requires the original ending.
To repeat the replay independently, run

```sh
target/release/invisisolver "$story" --oracle "$dir/deposit-oracle.json" "$dir/deposit-run.json"
```
