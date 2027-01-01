# Score planning

## Backward score analysis

```sh
cargo run --release --bin solve -- STORY ir.json --backward --score 100 > goals.json
```

This mode reads the static IR without playing a turn. It treats the signed V3 score as an exact assignment target. Optional `--coverage coverage.json` adds observed call edges to the graph. An open call stays open even if some targets have been observed.

Start with `roots`, the PCs assigning the requested literal. When no such assignment exists, the slice starts from all known score writers and leaves `roots` empty. The slice follows operand and return origins, necessary predicates, incoming paths, callers, callee returns and possible writers of read regions. Follow `dependencies[pc]` for instruction edges and `reads[pc]` through `region_writers[id]` for shared memory edges. Region IDs refer to `dependencies.regions` in the IR. The graph combines alternatives across contexts. A path in it does not establish reachability. `guards` records predicate truth, which can differ from the direction of a branch.

The `obligations` section separates the immediate predicates from that transitive graph. It reports arithmetic contribution candidates and the sum of positive initial values counted once. This sum is neither an upper bound nor a proof of collectability. A property may be rewritten or inaccessible. For a guarded unit increment in a recovered traversal, the report lists initial attribute matches. A recursive child traversal with a constant container can also yield candidate placements and removals. The `bindings` on a placement join a two-argument syntax handler with the operand roles of a move. Verify the handler guards, parser acceptance and the order of actions separately.

Check `open_regions`, `open_calls`, `missing_pcs`, `unknown_operands` and `unclassified_writers` before using these candidates. Aliasing follows recorded byte overlaps and compatible object, attribute, link and table selectors. Arbitrary indirect writes and effects of unobserved calls can introduce additional dependencies. Backward analysis emits evidence, without passing a plan to Z3 or changing the sampled forward model.

## Bounded score planning

```sh
cargo run --release --bin solve -- STORY ir.json --coverage coverage.json \
  --states 1000 --turns 40 --score 10 --query plan.smt2 > candidate.inputs
```

The planner needs Z3 on PATH and a version 3 story with a score and a line prompt. The story hash must match the IR and optional saturation report. The target is a minimum status score. A game may use a separate victory condition. Only the hash and observed call edges are read from the report. No solution file or state edits are accepted.

The sampler grounds verbs, prepositions and directions from the IR. It picks object names using dictionary references, restricts arguments to the current object tree and objects guarding exits, and uses recovered slot attributes when available. With no syntax it tries dictionary entries individually. It expands prompts with new world facts or call edges. It also tests earlier changes followed by previously observed command suffixes to expose new locations or new pairs of objects satisfying grammar slots. `--states` limits the prompts expanded when supplied and `--turns` bounds both sampling depth and the plan.

Each sampled turn supplies guards on observed world bytes, effects, a score delta and a terminal flag. The projection includes location, object attributes, parents, properties and globals guarding exits. Commands that reset the VM are excluded. The planner combines observed rules symbolically. Each turn selects one applicable rule and carries unmodified cells forward. After reaching the goal the only choice is to stop. The action numbers in the SMT-LIB comments map to input text.

If each positive rule consumes a fact that no rule restores, the generator groups mutually exclusive rewards by that fact. Summing the largest gain in each group bounds the achievable score. When this bound excludes the goal, the query contains just the necessary score inequalities. Otherwise the query encodes the bounded transition sequence.

Only commands verified by replay in a fresh VM are written to stdout. A missing transition, an untracked parser flag, a random draw or a timer can cause a missed plan or a replay failure. An unsatisfiable result applies only to the sampled model. Run `cargo test --bin solve` for the independent-action composition and bound checks.
