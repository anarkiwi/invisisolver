# Cone of influence

`invisisolver.cone` measures, from recovered ZIL alone, which state can decide how a story ends.
It tests the idea that a solver only needs to track the state the endings depend on.

## Use

```
pip install -e .
invisisolver-cone story.zil cone.json            # computed calls are the player's choice
invisisolver-cone story.zil cone.json --sound    # computed calls are followed
```

The input is the compact ZIL that `deity-informant-zil --layout --plain` emits
([tools](tools.md)). It is read with the Lark grammar in `invisisolver/zil.lark`.

## Method

1. **Values.** Every operand is a set of constants, property pointers and lower bounds of
   addresses, or unknown. Globals start from the story image, locals join their defaults with
   every argument passed, and properties that nothing writes are read from their declarations.
   This resolves which object, attribute, property, table cell, variable or routine an
   instruction names, including `SET-VAR`, `VALUE` and `APPLY`.
2. **Summaries.** Each routine is summarised once: for each location it writes, each ending it
   reaches and its result, the state read plus placeholders for its arguments and for the tests
   guarding the call. A direct call instantiates the callee's summary with the caller's
   arguments and guards, so a helper called from many places does not join its callers.
3. **Graph.** Summaries of the roots become edges from each written location and each ending
   (`QUIT`, `RESTART`) to what they depend on, and from each location read to every write that
   can alias it. The cone of an ending is the state reachable from it.
4. **Clusters.** Strongly connected components of "a writer of X reads Y" over the cone.

State nodes are `G` globals, `A` object attributes, `L` object parents, `P` properties and `M`
table bytes. A node with an unknown part (any object, any cell from an address on) aliases every
node it could be.

Without `--sound`, a routine reached only through `APPLY` is a root of its own, and the globals
a dispatching routine stores from its own arguments count as input, not state. This is the
planning view: the player picks the action, and only the action's own tests count.

## Assumptions

- Table indices are not negative, and table instructions do not reach object entries.
- Constant addresses inside the object table are not tables.
- Locals are joined over the whole routine, and values are joined over all callers.
- Without `--sound`, what the parser checks before dispatching (that the object is in reach)
  is not a dependency of the action.

## Suspended

Release 8, serial 830521: 376 routines, 191 objects. 328 routines are reachable from the entry
point; 229 are roots in the planning view.

| | planning view | `--sound` |
| --- | --- | --- |
| state nodes read | 435 (136 G, 228 M, 43 A, 26 L, 2 P) | 441 |
| in the cone of the endings | 435 | 441 |
| largest cluster | 411 | 422 |
| cone without unknown-part nodes | 382 | 389 |
| largest cluster without them | 338 | 348 |

Six of the eight endings have the same cone, which is all the state the story reads. The other
two depend on no state: one is unconditional in its routine and one depends only on the action
chosen. Removing the 37 nodes with an unknown part does not split the cluster, so the result is
not an artefact of unresolved pointers.

The cone does not shrink the state. Every write runs under the main loop, whose tests (the
clock, the robot being commanded, the result of the parser) guard everything, and the endings
test the clock. Dependency reachability cannot say that a location is irrelevant to an ending
here; pruning needs the values involved, not only which locations are read.
