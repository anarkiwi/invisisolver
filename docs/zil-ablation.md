# Solution vocabulary coverage

To audit a local V3 solution with a prepared story and source cache, run

```sh
python -m tools.zil zork1 --solution tests/oracles/planning/mail.solution > target/mail-audit.json
```

Keep the report private. Its `ablation` field includes missed commands and their frequencies. The four arms use the same solution lines and decoded syntax rows.

| Arm | Verb, preposition and direction spellings | Noun phrases |
| --- | --- | --- |
| canonical | First decoded spelling | IR object labels |
| aliases | All decoded spellings | IR object labels |
| vocabulary | First decoded spelling | Labels plus ZIL vocabulary |
| both | All decoded spellings | Labels plus ZIL vocabulary |

`commands` counts nonblank lines after excluding comments and directives. `distinct` counts unique lowercased, trimmed commands. Within an arm, `matched` counts covered lines including repeats and `distinct` counts unique covered commands. Comparing the two columns independently helps locate a gap. For example, the mail fixture needs a verb alias for `take leaflet`.

Each command must consume an entire pattern. Directions also match standalone. A single actor before a comma must match a noun phrase. A label contributes its last word as noun and earlier words as optional modifiers. ZIL adds each object's or room's SYNONYM nouns with its own ADJECTIVE modifiers. A phrase can start with an article. Matching uses six-character lowercase prefixes, an approximation for V3 words containing punctuation or digits. Unresolved syntax rows are skipped. Commands containing capture placeholders or the conjunction `and` count as misses.

This measures static surface coverage. Source releases can differ from the story. Scope, disambiguation, actor eligibility, special parser rules and object flags can change what the VM accepts. The audit neither replays the solution nor establishes that search will generate the command.

Each arm also reports `without_parser` using exactly its available words, including articles, adjectives and prepositions. This control ignores word order, argument count, modifier ownership and actor syntax. A line that passes only this control identifies a structural gap. A line that fails both has a lexical gap or unresolved capture.

When a sibling JSON oracle exists, the audit verifies the story SHA-256 and every recorded command prefix using the solver's newline-joined encoding. Use literal command fixtures with their original case. Each arm's `covered_prefixes` lists the verified milestones for which every command through that turn is covered. A missing command blocks later prefixes. Goal-only fixtures cannot supply commands.
