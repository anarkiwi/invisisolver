# V3 object and transition inventory

Run from the repository root with the Python dependencies and release solver prepared.
Use trusted stories and private storage. The JSON includes names, vocabulary and any
supplied commands. The inventory uses the story and the [SSA lifter](ir.md). Source
archives and solutions are optional independent evidence.

```sh
umask 077
python -m tools.model target/zork1.z3 >target/zork1-model.json
python -m tools.model target/zork1.z3 --object 230
python -m tools.model target/zork1.z3 --field parent:76
python -m tools.model target/planetfall.z3 --field global:216
python -m tools.model target/counter.z3 --entry-only --stats
```

Use `--solver PATH` to select a build. Use `--entry-only` for V3 programs without
Infocom grammar tables and with a zero-local entry header immediately before
the initial PC. Add `--trace FILE --seed 1` to lift observed calls and retain
prompt changes. Supply one literal command per line, with directives removed
and captures resolved. Turn zero is boot. A trace may add routines to the model.

## Reading the model

* `objects` maps object numbers to labels. Object identity is numeric. Initial
  containment is in `parent:ID`. Zero means detached. `child:ID` and `sibling:ID`
  encode linked lists. Moving an object can rewrite links on other objects.
* `fields` includes every V3 global slot, default property, tree link, attribute
  bit and first property occurrence per object and number. Keys include
  `global:SLOT`, `default:N`, `attribute:ID:BIT` and `property:ID:N`. Global
  slots and attribute bits start at zero. A field records the byte address,
  width, optional mask, unsigned initial value, type and inclusive maximum.
  The initial value precedes game initialization. Long properties are raw
  big-endian payloads. Shared storage appears under `overlaps`.
* `table:ADDRESS:WIDTH` names a literal address. `array:SLOT:INDEX:WIDTH`
  names an access through a global pointer. Constant indices are mapped to
  physical storage when the pointer has no lifted direct assignment. This
  assumes an unchanged base. Asterisks retain dynamic operands. `selectors`
  connect concrete fields to matching symbolic accesses. Computed pointers,
  missing properties falling back to defaults and dynamic indexes can alias
  additional storage. Layout reads remain available in the routine definitions.
* `read` and `write` are direct instruction PCs. `tested` lists comparison
  literals, including bit masks. `assigned` lists literal updates. `computed`
  identifies nonliteral updates other than direct copies. `candidates` pools
  initial and assigned values across copy edges and matching selectors. This
  is evidence for investigation. It can include infeasible values and omit
  arithmetic results. `changes` lists observed [turn, before, after] triples
  for globals, links, attributes and properties. Absence of a change does
  not establish constancy or distinguish scratch space from persistent state.
* `transitions` lists each explicit lifted state update. The target, new value,
  operands and guard values refer to the routine's SSA definitions. `depends`
  lists operand dependencies and `requires` lists guard dependencies.
  Input and result tokens name formal parameters and producer instructions.
  Guard polarity is required nonzero truth. Alternative paths, callers and
  ordering can impose further constraints. `actions` lists grammar action IDs
  whose action or preaction summaries include the PC. Object dispatch and
  timers can operate outside those summaries. `rules` includes derived timer
  transitions. Consult `opaque` and summary unknown sites for coverage gaps.
* `dispatch` identifies additional routine roots. The analysis follows property
  reads used as call targets, Infocom routine exits, and callback registrations
  sharing a global buffer base and word index with an indirect call. It follows
  literal arguments forwarded through direct calls and repeats until no new
  roots are found. These are candidate bindings. `exits` retains directional
  properties, including blocked directions, doors, routines and flag tests.

## Global value sets

For each `global:SLOT`, a domain is a union of modular classes. A word belongs
if its remainder modulo any row's `step` is among that row's `residues`.
Step 65536 lists individual values. Step 1 admits every word.

The model takes the closure of initial values, literal assignments, copies
and constant translations under 16-bit wrapping. For each strongly connected
component it computes relative offsets and the greatest common divisor of
cycle displacements and 65536. This covers arbitrary repetitions without
stepping through every counter value. Offset classes flow to downstream
components. An unsupported assignment or overlapping global admits every word.
The calculation ignores guards and execution order. Opaque code, dynamic
memory writes, input buffers and unobserved dispatch can escape the model.
Use `stats.domain_violations` to find observed global changes outside the
computed sets. Never prune solver states from this diagnostic alone.

For example, inspect all writes gated on the Planetfall trip counter with

```sh
python -m tools.model target/planetfall.z3 >target/planetfall-model.json
jq '.transitions[] | select(.requires | index("global:216")) |
    {routine, pc, target, guards, actions}' target/planetfall-model.json
```
