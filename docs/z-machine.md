# Z-machine architecture

The Z-machine is the virtual machine that Infocom story files and Inform-compiled story files
run on. This page covers what a solver needs: where state lives, how input reaches the story
and what is outside the story's control. Section numbers (S) cite the
[Z-Machine Standards Document 1.1][std].

## Versions

A story file's first byte is its version (S11).

| Version | Extension | Maximum size | Packed address | Used by |
| --- | --- | --- | --- | --- |
| 1, 2 | `.z1`, `.z2` | 128 KB | 2P | earliest Zork releases |
| 3 | `.z3` | 128 KB | 2P | most Infocom games |
| 4 | `.z4` | 256 KB | 4P | later Infocom ("Plus") |
| 5 | `.z5` | 256 KB | 4P | late Infocom, most Inform games |
| 6 | `.z6` | 512 KB | 4P + 8 × offset | Infocom graphical games |
| 7 | `.z7` | 512 KB | 4P + 8 × offset | rare |
| 8 | `.z8` | 512 KB | 8P | large Inform games |

Versions 7 and 8 behave as version 5 apart from size and packed addresses (S1). Version 6 adds
a window and picture model and a called main routine (S5.4, S8.8). A `.zblorb` file is a
[Blorb][blorb] container whose `ZCOD` chunk is the story.

## Memory

Memory is one array of bytes in three regions (S1.1):

| Region | Extent | Access |
| --- | --- | --- |
| Dynamic | address 0 to the static base (header word `$0e`) | read and write |
| Static | static base up to at most `$ffff` | read only |
| High | from the high memory mark (header word `$04`) to the end | routines and strings, reached only by calls and prints |

Dynamic plus static memory cannot exceed 64 KB, because data addresses are 16 bits. Three kinds
of address fit in a word (S1.2): a byte address, a word address (address / 2, used only by the
abbreviations table) and a packed address for a routine or string in high memory.

The header is the first 64 bytes (S11). The fields that locate everything else:

| Offset | Content |
| --- | --- |
| `$00` | version |
| `$02` | release number |
| `$04` | high memory mark |
| `$06` | initial program counter (packed address of the main routine in version 6) |
| `$08` | dictionary |
| `$0a` | object table |
| `$0c` | global variables |
| `$0e` | static memory base |
| `$12` | serial number, six characters |
| `$18` | abbreviations table |
| `$1a`, `$1c` | file length (scaled) and checksum |

Release, serial and checksum together identify a story. Different releases of one game have
different addresses for everything.

## Values and variables

Every value is a 16-bit word. Arithmetic treats it as signed, addressing as unsigned (S2).
Nothing tags a word as a number, object, address or flag: its kind is implied by the
instruction that uses it.

An instruction names a variable with one byte (S4.2.2):

| Number | Variable |
| --- | --- |
| 0 | top of the evaluation stack: reading pops, writing pushes |
| 1 to 15 | local variables of the current routine |
| 16 to 255 | the 240 global variables, stored as a table in dynamic memory (S6.2) |

## Routines and the stack

A routine starts at a packed address with a byte giving its number of locals, 0 to 15 (S5).
Calls pass up to three arguments in versions 1 to 3 and up to seven from version 4. Arguments
overwrite the first locals. Calling packed address 0 does nothing and returns false. A routine
returns one word.

The call chain, the locals of each frame and the evaluation stack are held by the interpreter,
outside the memory map (S6.1, S6.3). A story cannot address them.

## Instructions

An instruction is an opcode, up to four operands (eight for two call forms), then optionally a
store variable, a branch and inline text (S4). Operands are large constants, small constants or
variables.

- **Store** instructions write their result to a variable.
- **Branch** instructions test a condition and jump on true or on false. Branch offsets 0 and 1
  mean "return false" and "return true" from the current routine.
- Opcode numbers are reused across versions, so an instruction must be decoded with the
  story's version (S14).

The full dictionary of opcodes is S15.

## Objects

The object table is in dynamic memory (S12). It is the main world model of every game.

| | Versions 1 to 3 | Version 4 and later |
| --- | --- | --- |
| Objects | up to 255 | up to 65535 |
| Attributes | 32 flags | 48 flags |
| Properties | numbered 1 to 31, 1 to 8 bytes | numbered 1 to 63, 1 to 64 bytes |
| Entry | 9 bytes | 14 bytes |

Each entry holds the attribute flags, the numbers of the object's parent, sibling and child,
and the address of its property table. Object 0 means "nothing". The tree is changed by
`insert_obj` and `remove_obj`, attributes by `set_attr` and `clear_attr`, properties by
`put_prop`. A property table starts with the object's short name, then properties in descending
number order. Reading a property that an object lacks gives the value from the property
defaults table at the start of the object table (S12.2). `put_prop` can only write properties
of one or two bytes; longer properties are reached through `get_prop_addr` and the table
opcodes.

## Text

Strings are sequences of 5-bit Z-characters packed three to a word, with the top bit of the
last word set (S3). Three alphabets, shift characters, abbreviations (up to 96 strings
referenced by a two-character code) and a 10-bit escape give the full ZSCII character set.
Strings appear inline after `print` and `print_ret`, at packed addresses for `print_paddr`, and
as object short names.

## Dictionary and input

The dictionary is in static memory (S13). It has a list of word-separator characters, an entry
length, an entry count, then sorted entries. Each entry is the encoded word followed by data
bytes that only the game's own parser interprets.

| | Versions 1 to 3 | Version 4 and later |
| --- | --- | --- |
| Encoded word | 4 bytes, 6 Z-characters | 6 bytes, 9 Z-characters |

Words are truncated to that resolution, so two words that share their first six (or nine)
characters are the same word to the story.

The `read` instruction (`sread` in versions 1 to 4, `aread` from version 5) takes a text buffer
and a parse buffer (S15):

1. The interpreter reads a line, lower-cases it and stores it in the text buffer.
2. It splits the line at spaces and separators and looks each word up in the dictionary.
3. It fills the parse buffer: a word count, then for each word the dictionary address (0 if the
   word is unknown), its length and its position in the text buffer.

Everything after that is the story's own parser code. From version 5 the story can re-run step
2 with `tokenise`, against the standard dictionary or one of its own. `read_char` (version 4
and later) reads one key. In versions 1 to 3 the interpreter draws the status line from the
first three globals: the current room object, then score and turns, or hours and minutes.

## State

The state of play is dynamic memory, the stack, the call chain with its locals and the program
counter (S6.1). `save`, `restore` and `restart` act on all of it. Version 5 adds `save_undo`
and `restore_undo`. The usual save file format is [Quetzal][quetzal].

At an input prompt the call chain and stack are almost always the same from one move to the
next, so two states can usually be compared by dynamic memory alone.

## What is outside the story

These affect a run but are not in dynamic memory:

- **Random numbers.** `random` with a positive range draws from the interpreter's generator.
  A negative argument seeds it, and zero reseeds it unpredictably (S2.4). A solver must fix the
  seed or control the draws.
- **Timed input.** From version 4, `read` and `read_char` take a time and a routine. The
  interpreter calls the routine at that interval while waiting, and the routine can end the
  input (S10.5, S10.6). State then depends on how long the player waits.
- **Interpreter fields in the header.** Screen size, interpreter number and capability flags
  are written by the interpreter at start and after a restore (S11). Stories branch on them.
- **Output streams and the screen.** Printed text, the transcript and, in version 6, windows
  and pictures (S7, S8). Output stream 3 redirects printed text into a table in memory, which
  stories use to measure or capture text.

## References

- [The Z-Machine Standards Document 1.1][std], Graham Nelson and others
- [Quetzal: Z-machine common save-file format][quetzal]
- [Blorb: an IF resource collection format][blorb]
- [dezorkify decoder](https://github.com/anarkiwi/dezorkify/blob/main/docs/decoder.md) and
  [virtual machine](https://github.com/anarkiwi/dezorkify/blob/main/docs/vm.md) specifications

[std]: https://inform-fiction.org/zmachine/standards/z1point1/index.html
[quetzal]: https://inform-fiction.org/zmachine/standards/quetzal/index.html
[blorb]: https://eblong.com/zarf/blorb/
