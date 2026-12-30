# Binary evidence for recovered ZIL

The [ZIL consumer proposal](zil.md) uses these measurements to check what recovery exposes. The counts below describe binary structure and have a different sample from the ZIL study.

Every story of the catalog came from one compiler and descendants of one library. `tools/premise.py` measures four shapes that this should leave in a story file. A decompiler to the source idioms can rely on a shape only where it holds.

```sh
PYTHONPATH=. python tools/premise.py build/premise --image dezorkify-mlir-check --infodump PATH
PYTHONPATH=. python tools/premise.py build/premise --report
```

The tool needs `infodump` of [ztools](https://gitlab.com/russotto/ztools) as the reference for grammar. `--facts DIR` reads analyzed p-code from `DIR/NAME.mlir` in place of the image. `--report` prints a table of every story for each shape.

## Findings

Measured on the 41 pinned stories and Zork I with dezorkify 0.3.0.

| Shape | Holds in | Exceptions |
| --- | --- | --- |
| Control flow is reducible | 42 | None |
| A table leads from verbs to syntax lines and action routines | 41 | Journey |
| Exits of rooms are typed data | 40 | Journey, Beyond Zork |
| One dispatcher sets the verb and calls object routines | 41 | Journey |

### Control flow

Of 32,383 routines 2,831 have a cycle and none has a cycle with two entries. The p-code block graphs agree.

### Grammar

Every entry of every action table is the start of a routine, and every pre-action entry is one or empty. Both tables match those of `infodump -g` entry for entry. Syntax lines have three formats, which do not follow the version of the Z-machine.

| Format | Stories | Lines |
| --- | --- | --- |
| fixed | 32 | 8 bytes, action in the last. Nine early stories leave one byte between verbs. |
| compact | Mini-Zork, Mini-Zork II, Sherlock | 2, 4 or 7 bytes by the top two bits of the first |
| pointed | The six stories of version 6 whose dictionary has class bits | The word points to a verb entry with lists of lines with one and with two objects |

The layout of the pointed format and its verb class bit are taken from infodump, not derived. Suspect has one verb number without a word. The Abyss, The Restaurant and Shogun have verb entries that no word points to.

### Exits

All 11,868 exits of rooms are read by a form. Within a story the length of the property decides the form. The forms are a room, a refusal string, a routine, a room on a global flag and a room through a door. There are four tables of lengths.

| Stories | 1 | 2 | 3 | 4 | 5 | 6 |
| --- | --- | --- | --- | --- | --- | --- |
| Version 3 | room | string | routine | room, flag, string | room, door, string | |
| A Mind Forever Voyaging, Trinity, Bureaucracy, Nord and Bert, Border Zone, The Abyss, Arthur, The Restaurant | | room | string | routine | room, string, flag | room, door |
| Zork Zero, Shogun | room | string | routine | room, flag, string | door, string, room | |
| Sherlock | room | routine | room, door | string | | |

- Beyond Zork keeps every exit as a word in dynamic memory that is none of these.
- A byte alone cannot tell a flag from a door. The length decides.
- In Moonmist most doors are children of the parent of rooms, so that parent has more children than rooms.
- 22 stories give the parent of rooms an exit to itself. Six stories have direction properties on other objects.

### Object routines

The dispatcher is the routine that calls through a table at an index that it also stores in a global. That global is the verb. Deadline and Suspect store it in two. The 7,685 routines that objects name through the property of the dispatcher have 64,720 live conditional branches.

| Test | Share |
| --- | --- |
| The verb against a constant | 32.9% |
| Another global against a constant or a global | 23.3% |
| An attribute | 9.0% |
| The result of a call | 8.7% |
| An argument | 8.1% |
| A global against zero | 8.1% |
| A parent | 5.4% |
| Other | 4.5% |

The share of verb tests ranges from 19% in The Abyss to 49% in Enchanter. Guards are conjunctions of simple tests of several kinds, not chains of verb tests alone.

## Limits

- Which globals hold the direct and indirect object is not derived.
- A string is a packed address after a word with the end bit. The audit of dezorkify 0.3.0 takes some such bytes for routines or leaves them unexplained, so its spans do not confirm strings.
- The form of an exit is the one that excludes the most values, so two single exits (Planetfall and the Sampler) are read by a coincidental form.
