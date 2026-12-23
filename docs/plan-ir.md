# Shared planning IR

Five guided policies use [one executor](../src/guided/plan.rs). Each JSON file specifies decisions, event conditions and ordered spans of a separately supplied walkthrough. The [game adapters](../src/guided.rs) handle story identity, guide syntax and victory checks. These experiments still require human solutions. The executor does not infer puzzle dependencies from Z-code.

## Inspect and edit

With the [Planetfall fixtures](planetfall.md) installed, export a plan, inspect its escape sequence and replay it from a fresh game.

```sh
umask 077
solver=target/release/invisisolver
guide=target/oracle/planetfall.step1
"$solver" target/planetfall.z3 --planetfall "$guide" --show-plan >target/pod-plan.json
jq '.pod' target/pod-plan.json
"$solver" target/planetfall.z3 --planetfall "$guide" 3 --plan=target/pod-plan.json >target/pod-win.json
jq '{score,plan_stats,colors,milestones}' target/pod-win.json
```

The same options work with [the other four guides](guided.md). Use trusted local plans. Both modes validate the graph rooted at `main`, rejecting cycles, unreachable or missing routines, empty choices, zero attempts and invalid route bounds. Execution checks bindings as it encounters them.

## Plan format

Each routine is an array of steps. For example, Planetfall waits for a particular object attribute before entering the escape pod.

```json
{"until":[{"attribute":[182,11]},1000,[{"command":"wait"}]]}
```

| Step | Effect |
| --- | --- |
| `call`, `mark` | Run a named routine or record a milestone. |
| `route [start,end]` | Issue a zero-based, half-open span of guide commands. |
| `guarded [start,end,test]` | Check the test after every command in the span. |
| `command` | Issue text with optional substitutions such as `${COLOR}` or `${code:0:3}`. |
| `bind [name,expr]`, `label [name,expr,table]` | Save a number or its table entry as text. |
| `lookup [expr,table]` | Issue the command selected by an integer key. |
| `capture [name,pattern]` | Extract text at the `{}` placeholder from the last response. |
| `require [test,reason]`, `if [test,then,else]` | Reject a failed condition or select a block. |
| `until [test,limit,body]`, `repeat [expr,cap,body]` | Test before each iteration or evaluate a capped count once. |
| `choose [blocks…]`, `retry [attempts,body,between]` | Try alternatives in order or run a recovery block between attempts. |

Expressions read integers, `room`, `turn` (retained command count), `score`, `global`, `parent` or a numeric `var`. Use `add` for an offset and `word [base,index]` for a big-endian word at base + 2 × index. Tests include `won`, `ended`, `text`, `attribute`, `parents`, `in`, `eq`, `ne`, `lt`, `le`, `any`, `all` and `not`.

Routines share bindings. A rejected attempt restores the VM including random state, output, commands, victory state, bindings and milestones. Probes and rollback counts include discarded work. A VM command failure can reject an attempt. An unbound variable aborts execution.

## How much knowledge remains?

| Plan | Guide positions used | Instructions | Predicate leaves | Bindings | Order edges | Retry sites |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [Planetfall](../src/guided/planetfall.json) | 271/287 | 62 | 28 | 2 | 43 | 0 |
| [Suspended](../src/guided/suspended.json) | 66/66 | 11 | 2 | 1 | 10 | 0 |
| [Zork I](../src/guided/zork1.json) | 393/396 | 22 | 16 | 0 | 14 | 2 |
| [Zork II](../src/guided/zork2.json) | 254/296 | 77 | 78 | 6 | 49 | 6 |
| [Zork III](../src/guided/zork3.json) | 225/273 | 76 | 30 | 2 | 55 | 2 |

The plans reference 1,209 of 1,318 parsed positions (91.7%). Each position counts once even if a loop reuses it or a branch skips it. Planetfall flattens eight sections, Suspended uses the first 66 numbered orders and Zork uses slash-separated commands. This measures dependence on guide content. It cannot tell how many executed commands the solver discovered independently.

`plan_stats` counts each reachable routine once, including both sides of branches. Each object in a parent test contributes a predicate. Order edges count adjacent steps in a block and omit ordering within guide spans. Binding sites include captures and labels. Command sites include direct commands and lookups. Lookup entries count keys in both kinds of table. Rollbacks are measured at runtime.

## Paired verification

Save the release binary from revision `dd1b391` as `target/plan-ir/reference` before rebuilding. Copy the new release binary to `target/plan-ir/candidate`. Use a fresh private study directory with the [Stoneburner environment](stoneburner.md) and all five fixtures.

```sh
umask 077
python -m tools.plan_study target/plan-ir/panel \
  --baseline-solver target/plan-ir/reference --solver target/plan-ir/candidate \
  >target/plan-ir/panel.json
jq '{arms,summary,differences}' target/plan-ir/panel.json
```

Compare commands and probes for seeds 1 through 100 per story and verify endings independently with dfrotz. Planetfall's old policy reports no separate probe count, so the adapter uses its command count. These development seeds exercise variation within five known solutions. They provide no evidence of transfer to unseen games.
