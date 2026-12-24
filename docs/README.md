# Solver documentation

Start with the [build and fixture setup](../README.md#build-and-run). Commands assume the repository root. Use the same story release and seed throughout a comparison. Keep generated story data, demonstrations, reports and ledgers private.

## Choose an experiment

| Question | Start here | Evidence |
|---|---|---|
| What can the solver discover from a binary? | [Suspended discovery](discovery.md) and [Zork I ending search](victory.md) | Replayed subgoals and known gaps |
| Which conditions lack a playable producer? | [Stranded resources](room-map.md#stranded-resources) | Guard values, command bindings and call sites |
| What must the player carry between rooms? | [Room and inventory planning](room-map.md#room-and-inventory-planning) | Regressed requirements and VM replay |
| How do I win Planetfall, Zork I, Zork III or Suspended with only the story? | [Story-only wins](story-win.md) | Release-specific planners and verified endings |
| Can I run Planetfall with just the story and victory condition? | [Story-only experiment](planetfall.md#story-only-experiment) | Game-specific planning and independent verification |
| How do I win Planetfall from the walkthrough? | [Planetfall solver](planetfall.md) | Adaptive execution and independent replay |
| Can the solver reconstruct shuffled interactions? | [Genetic search](evolution.md) | Assisted genomes, VM work and independent replay |
| How do I win Suspended or Zork I–III? | [Guided solvers](guided.md) | Robot scheduling, combat, timed puzzles and independent replay |
| Can the solver reach unordered goals without a guide? | [Fresh puzzle search](puzzles.md) | Verified milestones, joint progress and missing facts |
| How much of each winning policy is hand-authored? | [Shared planning IR](plan-ir.md) | Editable plans, retained guide commands and paired verification |
| Which puzzle orders can the VM disprove? | [Causal scheduling](causal-order.md) | Guard ablation, adjacent swaps and replay work |
| Can one scheduler execute all three assisted models? | [Full-game IR panel](ir-panel.md) | Independent dfrotz endings, scores and ranks |
| How much VM work can be reused? | [Regression benchmark](regression.md#vm-reuse-and-search-budgets) | Paired timings, transition counts and cache sizing |
| Can the solver derive the next timer event? | [Equality saturation](saturation.md) | Word equations, countdown summaries and verified event transitions |
| How far can the VM search in five minutes? | [Timed search](budget.md) | Forward control, backward guidance and independent replay scoring |
| Where do forward and backward passes meet? | [Bidirectional passes](passes.md) | Relaxed reachability, VM probes and replay audit |
| Which handlers can establish a success condition? | [Backward victory slices](victory-slice.md) | Output guards, producer alternatives and unresolved selectors |
| Can the model predict and invert VM changes? | [Transition fidelity](fidelity.md) | Prompt deltas, isolated alternatives and effect provenance |
| Can one action explain dependent effects? | [Command composition](composition.md) | Dispatcher paths, callback sites and isolated alternatives |
| Which joint goals follow from static assignments? | [Finite domains](finite.md) | Story-only compilation, closure, regression and coverage |
| Which hand-written effects follow from the story? | [Action model](actions.md) | Grammar bindings, guarded writes, callback redirects and class replacement |
| Can the planner recover commands after their ordering constraints disappear? | [Operator erasure](erasure.md) | Joint, class and individual losses with no bypass edges |
| Which missing actions can be reconstructed? | [Single-operator ablation](operators.md) | Lost wins, verified repairs and unresolved predicates |
| Can a blocked object guard identify a missing command? | [Object recovery](object-recovery.md) | Parent and flag changes, command grounding and replay |
| How much action order comes from a demonstration? | [Ordering constraints](constraint-ablation.md) | Supplied edges, ordered pairs, scheduler trials and replay |
| Where does a planner lose progress? | [Compile human goal oracles](goal-oracles.md) and [evaluate planners](planning.md) | Local, joint, milestone and terminal outcomes |
| Which cases support a transfer claim? | [Corpus selection](corpus.md) and [catalog inventory](infocom.md) | Development, transfer and reserve assignments |

For policy changes, read the [native evaluator](evaluation.md) and run the [Stoneburner comparisons](stoneburner.md). The literal suites test search regressions. Run the relevant native or assisted experiment as well. A development nomination still requires independent confirmation.

## Inspect a story

1. [CLI reference](cli.md) and [debugger, disassembly and probes](tools.md)
2. [Grammar and state extraction](extraction.md), [lifted routines and traces](ir.md), [objects and transitions](model.md)
3. [Relational queries](relations.md), [ZIL source audit](zil.md) and [vocabulary ablation](zil-ablation.md)

## Understand the planners

- [Search and replay](search.md), [object goals](objects.md) and [parallel search examples](forks.md)
- [Execution graphs](graph.md), [symbolic reuse](symbolic.md) and [backward planning for interdependent goals](causal.md)
- [Walkthrough probes](inference.md) and [learning state keys](refinement.md)

## Reproduce Suspended experiments

[Travel](navigation.md), [action ordering](ordering.md) and [action selection](selection.md) prepare demonstrations for [rule learning and regression](regression.md). [Schedule fuzzing](fuzz.md) explores alternatives. [Layout tests](discovery.md#layout-fuzzing) exercise the binary reader under handler relocation.

```sh
tests/discover.sh
tests/regress.sh
tests/layout.sh 42 43
tests/fuzz.sh
```
