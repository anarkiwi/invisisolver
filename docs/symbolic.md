# Symbolic transitions

After the [build and fixture setup](../README.md), run the examples from the repository root.

```sh
export RAYON_NUM_THREADS=8
solver=target/release/invisisolver
$solver target/zork1.z3 --analyze > target/zork-analysis.json
$solver target/suspended.z3 --analyze > target/suspended-analysis.json
$solver target/zork1.z3 room=Kitchen 4 1 --graph --symbolic --explore
$solver target/zork1.z3 'room=Living Room' 5 1 --graph --symbolic --explore
$solver target/suspended.z3 in=tres:Poet 3 1 --strong --symbolic --actors
$solver target/timed.z3 VICTORY 6 123456 --strong --symbolic --facts=target/turns.jsonl
```

## Inspecting a handler

The [grammar report](extraction.md) links templates to action IDs. For action ID `a`, start at `lifted.entries[a]` and look up each byte PC in `lifted.transitions`. An instruction shared by several paths appears once. Each transition describes one instruction on entry to it. This compatibility view stops at boundaries. The planner and summaries use the [SSA representation](ir.md), which follows control flow through output.

* Operands refer to zero-based global and local slots, stack depths from the top, or constant words. Consume `pop` stack entries after evaluating operands. Indirect variables use the resolved variable number.
* Expressions use the V3 opcode and argument list. Apply `assign` or `effect` before taking the outgoing edge. A checked counter uses wrapping `add16` followed by a signed comparison of the new value.
* A conditional takes its target when the truth of `value` matches `nonzero`. A target can return a value. Otherwise follow `next`. Direct jumps have only a next address.
* Stop at `return` or `boundary`. A boundary identifies output, a random draw, a computed jump or another unsupported operation on a path. Further effects are unknown. Loops remain graph edges.

Follow a direct call through its `entry`, with `locals` initialized from arguments and defaults. A return stores into the caller’s `destination` and resumes at `next`. Calls with a computed routine number retain their packed expression. See [interprocedural summaries and causal search](causal.md) for how these partial control-flow graphs guide command selection. The search obtains whole-turn rules from execution.

## Reusing a turn

`--symbolic` includes compact state projection and graph minimization. It groups requests within a breadth-first layer by exact command text and all non-memory prompt fields including PC, frames, stack, RNG state, output streams and style. The representative executes from the prompt through the parser to the next prompt, terminal state or goal.

The resulting rule requires equality on each dynamic byte read before its first write. Under that condition the interpreter observes the same operands and branches. All other input bytes can vary. For a matching prompt, preserve those input bytes, apply the recorded final writes and take the representative's outgoing control state. Reevaluate host-side objectives against the reconstructed memory. This argument depends on complete VM read instrumentation and deterministic execution given the prompt and random choices.

An isolated global increment or decrement can admit different starting values. Both bytes of the word must have exactly the two accesses made by that update. Other uses, including a later status read, disable the relaxation. Apply the signed step with 16-bit wraparound. For checked updates, the post-update comparison must have the same truth value. An operand supplying the comparison bound is covered by the ordinary guards.

Strong search requires agreement across **all** draw paths of the representative before sharing any of them. A request failing a guard joins a new group keyed by the first differing input and its value. Each group executes its own representative. The algorithm terminates because each split resolves at least one request. Command ordering is restored before planning.

## Evidence and limits

The [facts file](graph.md) identifies the representative source node and whether the transition was reused. For each isolated counter it records the byte address, signed delta, optional comparison bound and comparison result. The observed input and write rows include the counter's concrete values. The input word for that address is governed by the counter condition during reuse. Grouping is local to one frontier. Facts do not encode a portable save file.

| Goal and mode | Concrete turn paths | Reused paths | Total paths |
|---|---:|---:|---:|
| Zork I, Kitchen, seeded | 20,760 | 49,825 | 70,585 |
| Zork I, Living Room, seeded | 78,109 | 304,911 | 383,020 |
| Suspended, Poet holds tres, strong | 63,630 | 56,158 | 119,788 |

Counts include refinement passes. The execution limit applies to concrete paths. An additional limit of one million generated commands per frontier bounds grouping. Memory and overhead can still grow with the number of states, commands and random paths. This approach preserves command generation and still explores reachable prompt states. It cannot compose arbitrary unseen handler paths or infer the game's victory condition.

In test builds, every reused transition is executed again on its own input and compared with the derived result including memory, control state, input reads, writes, calls, branches and draw traces. The release tests exercise Kitchen and Poet. The counter fixture checks deadline crossings and signed wraparound.
