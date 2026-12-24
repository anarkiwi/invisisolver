# Joint state planning from boot

Use the release interpreter and private V3 fixtures from the README.
The examples request a lit lamp and garlic in Zork I and a lit lamp in
Zork III. Field numbers belong to the fixture releases.

```sh
umask 077
python -m tools.story_plan target/zork1.z3 \
  --goal '{"parent:146":44,"attribute:146:19":1,"parent:217":44}' >target/joint1.json
python -m tools.story_plan target/zork3.z3 \
  --goal '{"parent:126":35,"attribute:126:19":1}' >target/joint3.json
```

The solver reads the story and goal at startup. Use `--room` to require
a particular final room. Otherwise the search starts from every possible
destination and regresses all the requested predicates together. A JSON
list of `[field, values, positive]` tests allows membership and exclusion.
The default `--limit` bounds the number of settled search states.

The room table finds a minimum modeled cost within the compiled operations.
Each step removes requirements it establishes, rejects incompatible writes
and adds its own guards. Counter changes translate the required values back
through the step. The same operation can occur several times.

The report's `dependencies` use zero-based indices into `steps`, including
the boot transition. Edges record which writes support later reads, which
reads must precede a write, and which writes overwrite earlier ones.
For example, opening the bag supports getting the garlic. These edges
conservatively preserve one plan's modeled reads and writes. Unmodeled
callbacks can still invalidate a reordered plan.

Check for `status` equal to `predicates reached`. The native interpreter
replays the commands from boot and the solver checks the final bindings.
`excluded_fields` lists fields that caused operations to be excluded from
search. A failed replay or exhausted search leaves the goal unresolved.

The [Planetfall experiment](planetfall.md#story-only-experiment) uses the
same regression and dependency algorithms on larger operations. Discovering
those operations and translating the victory output into goals still
requires Planetfall-specific code. The Zork examples verify state goals
only.
