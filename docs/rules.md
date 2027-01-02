# Rules

`invisisolver.rules` extracts every guarded state change from recovered ZIL and prices what
each one requires, so that the changes an ending depends on can be found cheapest first.

## Use

```
invisisolver-rules story.zil rules.json
```

It prints one plan per ending, cheapest first, and writes the same as JSON.

## Method

1. **Rules.** Each write to a global, attribute, object parent, table or property, and each
   `QUIT` or `RESTART`, becomes a rule: the effect plus the tests on the path to it. A `COND`
   clause adds its own test and the failure of earlier ones; a clause that leaves the routine
   adds its failure to what follows. Operands are resolved with the value analysis of
   [the cone](cone.md).
2. **Free conditions.** A test costs nothing when the initial state in the story image meets
   it, or when it reads the globals that carry the player's action (the command).
3. **Achievers.** A rule achieves a test when its effect can give the test the wanted outcome:
   the same attribute with the same sense, a move to a tested parent, a stored value that
   matches.
4. **Cost.** A rule costs one, plus its unmet tests, plus the cheapest call path to its routine.
   An unmet test costs its cheapest achiever. Tests on locals, calls and other values that
   cannot be resolved cost one. Costs are the least fixed point, which is the additive
   delete-relaxation heuristic of planning.
5. **Plan.** Each ending is expanded through its cheapest achievers.

The cost is an ordering, not a move count: it ignores that one rule can undo another, and a
rule may need many turns.

## Suspended

Release 8, serial 830521. 582 rules: 340 global writes, 148 table or property writes, 44 moves,
42 attribute changes and 8 endings. 9 are unreachable at any cost.

| unmet conditions in the rule's own routine | 0 | 1 | 2 | 3 | 4 to 6 | 7 or more |
| --- | --- | --- | --- | --- | --- | --- |
| rules | 185 | 130 | 106 | 73 | 51 | 37 |

Seven endings cost 1 to 3: quitting, restarting and deaths that one action reaches. The winning
ending costs 14 and is the only call of its routine. Its plan:

- the action is verb 73 on an object whose attribute 12 is clear, and sets it;
- `G151` and `G150` must be set, each by that same action on the object held in `G154` and in
  `G153`;
- both of those need `G175` to equal 59 and `G174` to equal 11, which one routine writes
  from the object of another action;
- one object must be inside another, which the initial state already gives.

This matches the original source, where the two globals are the replaced cables, the two
objects are the reset codes and the routine is the handler of the code buttons.
