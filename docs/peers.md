# Paired solver experiments

| Peer snapshot | What to borrow |
| --- | --- |
| gr-tactira `3159a3d0`, `docs/boxer-iter.md`, `scripts/boxer-iter` | One invocation produces a scorecard against a baseline. Fixed regression subsets support quick iteration. A saved plan allows rerunning individual phases. |
| iqmodels `20ce350a`, `docs/ops/model-improvement.md` | Score the answer the classifier serves. Keep raw predictions to explain misses. Group related examples by source and inspect regressions per slice. |
| gravity-inversion `0d236ee`, `docs/liftstudy.md`, `tools/liftstudy.py` | Freeze player families and evaluation scope. Reject unmatched runs, retain paired failures and identify which coordinate blocked a candidate. Confirm the winner on a separate fold before changing production. |

## Applying the pattern

1. Freeze the story bytes, seed, goal, ordered commands and search bounds. Change one pruning rule. Compare the same cases in the same evaluator. For a fixed deterministic suite, exact differences suffice. Seeds of one story share its puzzles and provide limited evidence of generalization.
2. Count a solution only after fresh replay. Keep route length and search work separate. A lost solution blocks promotion even if another case starts passing. An exhausted search establishes only a miss under the recorded policy and bounds.
3. Diagnose the first divergence. For example, in `tests/timed.inf`, two waits must advance the clock after both switches are set. Replay the successful prefix in the debugger and watch global 5. Check whether the losing policy drops the second increment because execution repeats familiar edges.
4. Add a reproducer to the development suite. Reserve other stories for confirmation and rerun both policies unchanged there. Once a confirmation failure guides a change, move it into development and choose fresh confirmation cases.

## Run a paired study

After the README setup, run from the repository root. Keep both policy implementations in the same build. Add a new policy in `src/study.rs` and its retention rule in `src/probe.rs`. Pass the last accepted policy first.

```sh
z=target/release/invisisolver
"$z" --study tests/study.json edges globals >target/study.json
"$z" --study tests/study-stories.json edges globals >target/stories.json
jq '.cases[] | [.case.name,.verdict,.leader.turns,.candidate.turns,.candidate.stop]' target/study.json
jq '.cases[0].candidate' target/stories.json >target/poet.json
"$z" target/suspended.z3 --debug --witness=target/poet.json
```

Each manifest specifies a literal, case-sensitive output substring on a command response. Choose text unique to success. The evaluator reads each trusted V3 image once for both policies and records its SHA-256. Keep the same compiled fixtures when comparing reports. Search starts at the initial prompt, traverses breadth first and breaks ties by command order. Each arm gets its own turn budget and depth limit.

* `edges` keeps distinct prompts that cover a new control-flow edge.
* `globals` also retains a prompt when its complete V3 globals table is new among successors. Turn counters and input scratch space can inflate the frontier. This heuristic can still miss changes confined to objects or locals.
* `all` keeps every distinct prompt within the bounds. Use small budgets to check suspected pruning failures.

`turns` counts ordered probes through the first hit. `executed` includes the rest of the parallel batch, as does call coverage. Both stay within budget. `stop` distinguishes a goal, exhausted frontier, depth limit and budget limit. Fresh replay runs separately. Invalid runs fail the command. A valid scorecard recommends `advance` if at least one route is new or shorter and none are lost or longer. Use `jq -e '.advance'` to enforce that decision. Review work counts separately before adopting a policy. The command leaves defaults unchanged.

The development cases exercise switches, repeated waits and a seed-dependent signal. The story suite checks short navigation goals in Suspended and Zork I. It is a smoke test. Reserve independent puzzles for claims about generalization.
