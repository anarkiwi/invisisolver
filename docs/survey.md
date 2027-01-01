# Survey of the catalog

What solving a story from its first prompt asks for, measured on every story of the [catalog](infocom.md) with dezorkify and nothing made for one story. `tools/survey.py` makes the measures and these tables:

```sh
python tools/survey.py build/survey --image dezorkify-mlir-check
python tools/survey.py build/survey --report
```

The survey needs the `dezorkify` command with `pcode`. For facts, build the `mlir` target of Dezorkify as `dezorkify-mlir-check`. The image provides `irbridge`, LLVM 22 and the dialect plugin selected by its `Z_PLUGIN` environment variable. These tables come from dezorkify at a32542e, seed 1, 24 prompts for each story, and five seeds for the lengths.

The measures of play follow the winning play of each [script](scripts.md). They describe the neighbourhood of one way to win and say nothing of other ways.

## Findings

1. **A win is long and its vocabulary is small.** The median winning play has 335 turns, from 27 to 660, with 100 distinct lines of at most 9 words. Those lines use a median of 14% of the dictionary, which has 500 to 2,100 words.
2. **Almost every line changes memory, and few change the world.** Of the lines of a winning play typed at one of its prompts, a median of 95% leave memory that differs in the globals from all others, and 12% leave object entries that differ. Single dictionary words behave the same way: a median of 10 distinct object states against 261 distinct global states. The identity of a state is therefore a choice, not a given: what the parser leaves behind separates states that no later turn tells apart.
3. **Play is forgiving near a win.** A line of the winning play that is typed out of turn leaves the rest of the play able to end as before in a median of 87% of cases, and at worst 48%. An ended game follows one such line in 7 of the 35 stories, and never more than 3 lines of them at a prompt.
4. **Reward is sparse and often absent.** 21 stories count a score in the status line, with a median of 20 gains, 15 turns apart on average and 49 turns at the longest gap. The other 14 show a time or their own status, and give no number to follow.
5. **Chance is common.** A median of 17% of the turns of a winning play draw a random number, and more than a third do in 11 stories. The length of the winning play differs between seeds in 23 of 35 stories, by up to a third.
6. **A winning play runs a third of the code.** It executes a median of 33% of the instructions, 39% with the other lines of the play tried at its prompts. Random play with changes of memory leaves a median of 9% of the sides of branches untaken, and takes 37% without a change.
7. **Human plans are shallow and wide.** A script has a median of 15 tasks with as many constraints, and its longest chain of constraints has 6. A play visits a median of 45 rooms and moves 16% of the objects.
8. **Some stories do not start with a line.** Seven take keys or timed input in their winning play, up to 218 keys. Random play of lines takes fewer than 50 sides in three of them.

The column Digits of the last table is the number of decimal digits of the count of plays that a search without a goal would meet at the depth of the win, if each prompt allowed only the lines of the winning play and equal object entries were one state. Its median is 352.

## Code

Dispatch is the number of calls through a value whose targets the analysis knows, of all such calls. Never counts operations that no run comes to. Globals are those that the analysis bounds at every block, as constant, flag, set of numbers and range, of 240. Sides are the sides of branches that random play takes without a change of memory, with one, and not at all.

| Story | Version | KiB | Objects | Words | Routines | Instructions | Random | Dispatch | Never | Globals | Sides |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| abyss | 6 | 106 | 203 | 626 | 641 | 12185 | 4 | 0/22 | 178 | 0/0/32/27 | 2372/1615/543 |
| amfv | 4 | 255 | 609 | 1813 | 1018 | 18735 | 61 | 0/14 | 52 | 95/43/27/20 | 1238/2907/473 |
| arthur | 6 | 262 | 311 | 1059 | 1123 | 28335 | 26 | 0/44 | 316 | 10/23/22/27 | 10/4846/1062 |
| ballyhoo | 3 | 125 | 239 | 962 | 750 | 15139 | 27 | 0/13 | 21 | 88/48/15/21 | 1540/3882/578 |
| beyondzork | 5 | 255 | 448 | 1569 | 1799 | 32880 | 126 | 0/39 | 243 | 56/19/39/41 | 961/2940/591 |
| borderzone | 5 | 174 | 351 | 803 | 904 | 11496 | 15 | 0/26 | 170 | 81/61/21/20 | 6/0/4 |
| bureaucracy | 4 | 237 | 255 | 1416 | 1251 | 24138 | 91 | 0/34 | 169 | 37/57/36/32 | 47/35/20 |
| cutthroats | 3 | 109 | 223 | 790 | 777 | 12640 | 14 | 0/22 | 142 | 0/0/147/24 | 1427/2301/386 |
| deadline | 3 | 105 | 255 | 656 | 477 | 6978 | 35 | 0/15 | 105 | 63/60/13/19 | 954/977/191 |
| enchanter | 3 | 108 | 255 | 723 | 539 | 8095 | 23 | 0/18 | 27 | 76/49/27/21 | 1069/1134/165 |
| hitchhiker | 3 | 110 | 220 | 971 | 559 | 10724 | 33 | 0/32 | 148 | 97/41/30/16 | 1152/2166/350 |
| hollywoodhijinx | 3 | 107 | 244 | 854 | 636 | 10390 | 14 | 0/17 | 55 | 64/16/27/16 | 1356/1208/290 |
| hypochondriac | 3 | 51 | 82 | 614 | 452 | 5535 | 9 | 0/11 | 96 | 54/17/13/11 | 1417/896/215 |
| infidel | 3 | 91 | 249 | 613 | 481 | 7435 | 13 | 0/18 | 126 | 61/26/15/16 | 921/1397/228 |
| journey | 6 | 275 | 434 | 27 | 836 | 16237 | 9 | 0/32 | 65 | 39/45/28/12 | 624/2476/412 |
| leathergoddesses | 3 | 125 | 228 | 978 | 785 | 13792 | 25 | 0/12 | 157 | 111/47/24/22 | 1687/3045/550 |
| lurkinghorror | 3 | 126 | 252 | 773 | 750 | 12419 | 11 | 0/21 | 53 | 121/30/30/22 | 1467/2207/328 |
| minizork | 3 | 50 | 179 | 536 | 350 | 5210 | 25 | 0/13 | 16 | 57/25/13/8 | 925/721/176 |
| minizork0 | 6 | 292 | 573 | 1624 | 1227 | 23794 | 50 | 0/35 | 305 | 0/0/0/26 | 2461/3515/904 |
| minizork2 | 3 | 54 | 163 | 501 | 327 | 5581 | 33 | 0/16 | 21 | 56/27/17/9 | 963/634/163 |
| moonmist | 3 | 125 | 253 | 955 | 792 | 15905 | 15 | 0/19 | 32 | 120/26/22/27 | 2286/3498/730 |
| nordandbert | 4 | 166 | 286 | 1230 | 770 | 13856 | 14 | 0/11 | 46 | 71/49/22/13 | 1593/4699/862 |
| planetfall | 3 | 106 | 255 | 669 | 551 | 7922 | 45 | 0/16 | 51 | 85/64/14/21 | 1099/916/147 |
| plunderedhearts | 3 | 125 | 223 | 816 | 629 | 13874 | 12 | 0/12 | 77 | 125/37/26/18 | 1711/3322/527 |
| restaurant | 6 | 77 | 75 | 687 | 594 | 10239 | 11 | 0/17 | 101 | 0/0/0/6 | 2654/1957/531 |
| sampler | 3 | 122 | 238 | 1020 | 884 | 13215 | 33 | 0/22 | 125 | 96/34/19/16 | 1082/2454/380 |
| seastalker | 3 | 115 | 255 | 911 | 716 | 14459 | 10 | 0/13 | 61 | 71/62/32/22 | 1559/4398/539 |
| sherlock | 5 | 185 | 314 | 1194 | 1038 | 19834 | 7 | 0/29 | 286 | 0/0/0/13 | 1893/2601/596 |
| shogun | 6 | 336 | 405 | 1389 | 1337 | 28335 | 24 | 0/40 | 93 | 0/0/0/18 | 3076/4642/980 |
| sorcerer | 3 | 106 | 255 | 1012 | 638 | 8680 | 31 | 0/11 | 48 | 60/64/25/15 | 1156/1562/244 |
| spellbreaker | 3 | 125 | 248 | 850 | 771 | 12491 | 30 | 0/20 | 26 | 91/42/26/20 | 1424/1930/364 |
| starcross | 3 | 81 | 239 | 557 | 461 | 6607 | 28 | 0/17 | 102 | 61/42/22/12 | 854/973/131 |
| stationfall | 3 | 125 | 255 | 789 | 620 | 10697 | 51 | 0/13 | 76 | 94/49/19/25 | 1455/1930/313 |
| suspect | 3 | 115 | 255 | 674 | 597 | 10754 | 5 | 0/20 | 29 | 103/52/15/21 | 1846/2186/392 |
| suspended | 3 | 103 | 191 | 676 | 453 | 7013 | 4 | 0/16 | 211 | 0/0/118/18 | 974/1044/200 |
| trinity | 4 | 255 | 593 | 2120 | 1776 | 31402 | 126 | 0/17 | 109 | 117/20/27/16 | 1539/3009/612 |
| wishbringer | 3 | 125 | 253 | 1043 | 978 | 16222 | 26 | 0/16 | 30 | 91/49/19/16 | 1274/1741/321 |
| witness | 3 | 102 | 251 | 715 | 477 | 8955 | 18 | 0/13 | 75 | 53/48/15/15 | 1367/2306/361 |
| zork0 | 6 | 292 | 573 | 1624 | 1227 | 23794 | 50 | 0/35 | 211 | 0/0/0/26 | 2358/3680/914 |
| zork1 | 3 | 84 | 250 | 684 | 476 | 7020 | 32 | 0/23 | 85 | 57/36/13/16 | 1004/1063/257 |
| zork2 | 3 | 87 | 250 | 684 | 458 | 6826 | 47 | 0/16 | 106 | 43/41/17/13 | 903/860/181 |
| zork3 | 3 | 80 | 222 | 564 | 458 | 5975 | 34 | 0/15 | 82 | 63/57/16/14 | 792/421/87 |

No call through a value has its targets yet. Eight stories have no global that is a constant or a flag: one write to a variable that a value names reaches every global.

## Winning play

Turns are the fewest and the most over five seeds. Lines are distinct. Words are those used, of the dictionary. Keys include timed input. Random is the share of turns that draw a number. Tasks are the tasks of the script, the constraints between them and the longest chain. Globals and Objects are those that the play changes and moves. Gains are rises of the score and Gap the most turns between two. Covered is the share of instructions that the play runs.

| Story | Turns | Lines | Words | Longest | Keys | Random | Rooms | Tasks | Globals | Objects | Gains | Gap | Covered |
| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |
| amfv | 470-477 | 50 | 71/1813 | 8 | 9 | 31% | 57 | 18/4/3 | 82 | 76 |  | 472 | 23% |
| ballyhoo | 503-503 | 156 | 162/962 | 5 | 0 | 9% | 34 | 19/27/9 | 94 | 71 | 20 | 57 | 39% |
| beyondzork | 660-694 | 148 | 138/1569 | 5 | 75 | 86% | 61 | 16/15/3 | 93 | 92 |  | 660 | 29% |
| borderzone | 262-265 | 82 | 101/803 | 5 | 41 | 1% | 34 | 13/13/6 | 85 | 55 |  | 263 | 34% |
| bureaucracy | 518-524 | 106 | 160/1416 | 9 | 218 | 35% | 36 | 16/19/4 | 138 | 49 |  | 522 | 33% |
| cutthroats | 213-235 | 62 | 92/790 | 6 | 0 | 9% | 28 | 9/8/4 | 89 | 32 |  | 216 | 29% |
| deadline | 182-197 | 35 | 55/656 | 5 | 0 | 22% | 16 | 5/4/3 | 67 | 20 |  | 188 | 31% |
| enchanter | 256-266 | 100 | 106/723 | 7 | 0 | 33% | 45 | 12/14/8 | 95 | 46 | 18 | 48 | 36% |
| hitchhiker | 395-399 | 150 | 160/971 | 6 | 0 | 50% | 27 | 19/25/6 | 107 | 70 | 18 | 72 | 42% |
| hollywoodhijinx | 450-450 | 137 | 136/854 | 5 | 0 | 6% | 52 | 20/22/4 | 97 | 51 | 14 | 89 | 36% |
| hypochondriac | 27-27 | 16 | 35/614 | 7 | 0 | 3% | 11 | 4/3/4 | 57 | 4 | 2 | 10 | 26% |
| infidel | 332-332 | 110 | 105/613 | 6 | 0 | 1% | 46 | 18/23/9 | 63 | 42 | 22 | 62 | 30% |
| leathergoddesses | 451-466 | 129 | 153/978 | 5 | 0 | 54% | 68 | 16/24/5 | 86 | 38 | 17 | 65 | 36% |
| lurkinghorror | 428-430 | 112 | 136/773 | 5 | 0 | 8% | 46 | 13/16/6 | 77 | 57 | 20 | 51 | 38% |
| minizork | 370-392 | 107 | 94/536 | 5 | 0 | 4% | 50 | 13/15/6 | 67 | 39 | 23 | 40 | 40% |
| minizork2 | 285-362 | 73 | 85/501 | 6 | 0 | 18% | 31 | 15/15/5 | 56 | 35 | 24 | 51 | 32% |
| moonmist | 84-89 | 37 | 57/955 | 4 | 0 | 28% | 19 | 2/1/2 | 58 | 32 |  | 84 | 27% |
| nordandbert | 611-611 | 260 | 354/1230 | 7 | 1 | 7% | 38 | 75/57/7 | 93 | 89 |  | 611 | 46% |
| planetfall | 442-590 | 117 | 119/669 | 6 | 0 | 64% | 67 | 13/17/8 | 100 | 39 | 22 | 71 | 36% |
| plunderedhearts | 183-183 | 76 | 102/816 | 5 | 0 | 18% | 42 | 20/22/11 | 74 | 43 | 25 | 20 | 32% |
| sampler | 102-105 | 48 | 57/1020 | 4 | 0 | 12% | 43 | 4/1/2 | 70 | 21 | 17 | 14 | 26% |
| seastalker | 239-239 | 68 | 101/911 | 6 | 0 | 2% | 19 | 14/18/9 | 106 | 30 | 25 | 45 | 33% |
| sherlock | 335-335 | 147 | 177/1194 | 5 | 11 | 1% | 54 | 15/19/7 | 85 | 52 |  | 335 | 32% |
| sorcerer | 236-236 | 84 | 95/1012 | 7 | 0 | 9% | 58 | 15/18/11 | 93 | 39 | 22 | 35 | 35% |
| spellbreaker | 428-495 | 174 | 140/850 | 6 | 0 | 10% | 58 | 21/26/13 | 104 | 42 | 31 | 40 | 41% |
| starcross | 220-280 | 99 | 109/557 | 7 | 0 | 53% | 50 | 11/12/6 | 76 | 43 | 15 | 31 | 41% |
| stationfall | 371-392 | 135 | 130/789 | 5 | 0 | 95% | 64 | 17/22/8 | 77 | 50 | 18 | 49 | 34% |
| suspect | 197-244 | 36 | 57/674 | 6 | 0 | 37% | 27 | 9/12/5 | 76 | 33 |  | 206 | 29% |
| suspended | 72-72 | 59 | 96/676 | 7 | 0 | 1% | 6 | 6/6/5 | 58 | 19 | 1 | 63 | 29% |
| trinity | 479-480 | 144 | 151/2120 | 7 | 3 | 40% | 91 | 26/29/6 | 93 | 77 |  | 480 | 29% |
| wishbringer | 198-198 | 79 | 95/1043 | 5 | 0 | 50% | 45 | 18/21/12 | 81 | 55 |  | 198 | 31% |
| witness | 62-62 | 17 | 28/715 | 4 | 0 | 17% | 8 | 4/3/3 | 59 | 15 |  | 62 | 24% |
| zork1 | 484-512 | 121 | 102/684 | 5 | 0 | 4% | 70 | 16/17/7 | 72 | 46 | 45 | 49 | 37% |
| zork2 | 441-475 | 112 | 121/684 | 6 | 0 | 15% | 66 | 18/24/7 | 109 | 51 | 35 | 56 | 38% |
| zork3 | 327-357 | 77 | 103/564 | 9 | 0 | 22% | 43 | 8/2/2 | 112 | 28 | 7 | 150 | 43% |

## Choices

Each line of the winning play, and each word of the dictionary alone, is typed at 24 prompts of the play. The columns give the median number of distinct states that follow, first for the lines and then for the words, by object entries alone and by object entries with the globals that lines without meaning leave alone. Ended is the most lines that end the story at one prompt. Survive is the share of lines after which the rest of the winning play still ends with the same stop, score and words.

| Story | Lines | Objects | All | Objects | All | Ended | Survive | Digits |
| --- | --: | --: | --: | --: | --: | --: | --: | --: |
| amfv | 50 | 6 | 50 | 9 | 96 | 0 | 82% | 379 |
| ballyhoo | 156 | 6 | 151 | 7 | 334 | 0 | 96% | 397 |
| beyondzork | 148 | 17 | 87 | 15 | 550 | 0 | 77% | 770 |
| borderzone | 82 | 7 | 77 | 11 | 261 | 0 | 68% | 233 |
| bureaucracy | 106 | 8 | 63 | 10 | 502 | 0 | 80% | 435 |
| cutthroats | 62 | 18 | 54 | 43 | 481 | 1 | 90% | 271 |
| deadline | 35 | 14 | 34 | 62 | 428 | 0 | 88% | 194 |
| enchanter | 100 | 8 | 94 | 8 | 78 | 0 | 62% | 232 |
| hitchhiker | 150 | 38 | 137 | 15 | 85 | 3 | 75% | 596 |
| hollywoodhijinx | 137 | 8 | 133 | 7 | 275 | 0 | 94% | 395 |
| hypochondriac | 16 | 2 | 16 | 6 | 292 | 0 | 95% | 8 |
| infidel | 110 | 19 | 105 | 9 | 82 | 1 | 94% | 455 |
| leathergoddesses | 129 | 8 | 128 | 6 | 305 | 0 | 88% | 397 |
| lurkinghorror | 112 | 6 | 107 | 7 | 92 | 0 | 48% | 350 |
| minizork | 107 | 7 | 105 | 8 | 72 | 0 | 84% | 353 |
| minizork2 | 73 | 6 | 69 | 8 | 69 | 0 | 93% | 227 |
| moonmist | 37 | 10 | 32 | 26 | 221 | 0 | 81% | 80 |
| nordandbert | 260 | 9 | 259 | 9 | 872 | 0 | 99% | 586 |
| planetfall | 117 | 17 | 105 | 10 | 84 | 0 | 88% | 546 |
| plunderedhearts | 76 | 5 | 73 | 6 | 340 | 0 | 93% | 123 |
| sampler | 48 | 6 | 44 | 7 | 315 | 0 | 94% | 69 |
| seastalker | 68 | 24 | 68 | 104 | 528 | 0 | 84% | 318 |
| sherlock | 147 | 57 | 86 | 21 | 472 | 0 | 79% | 586 |
| sorcerer | 84 | 24 | 84 | 8 | 78 | 0 | 90% | 318 |
| spellbreaker | 174 | 17 | 159 | 4 | 80 | 0 | 90% | 534 |
| starcross | 99 | 17 | 87 | 11 | 66 | 1 | 87% | 286 |
| stationfall | 135 | 14 | 126 | 9 | 265 | 0 | 82% | 407 |
| suspect | 36 | 18 | 35 | 70 | 434 | 0 | 70% | 251 |
| suspended | 59 | 38 | 59 | 13 | 69 | 1 | 81% | 111 |
| trinity | 144 | 8 | 69 | 11 | 528 | 0 | 92% | 430 |
| wishbringer | 79 | 19 | 79 | 13 | 84 | 0 | 88% | 256 |
| witness | 17 | 9 | 16 | 76 | 481 | 0 | 55% | 49 |
| zork1 | 121 | 7 | 119 | 8 | 86 | 0 | 95% | 444 |
| zork2 | 112 | 16 | 101 | 10 | 74 | 1 | 83% | 545 |
| zork3 | 77 | 15 | 74 | 13 | 77 | 1 | 86% | 419 |


## Object references

Measured once on all 42 stories from the analyzed p-code, with a tool that is not kept. A value is a reference where an operation takes it as an object. Figures are medians with ranges.

| Measure | Value |
| --- | --- |
| Object operands made by a constant | 54% (12-77) |
| Read from a global | 29% (15-53) |
| The result of a parent, child or sibling | 8% (2-17) |
| An argument of the routine | 7% (3-24) |
| Read from a table | 1% (0-6) |
| Read from a property | 0% (0-2) |
| Globals that hold references, of 240 | 13.5 (5-32) |
| Stories with a property that holds references | 13 |
| Table loads that are used as objects | 20.5 (7-93) |
| Writers of state that write a reference to the tree, a global or a property | 24% (13-37) |
| The same with every store to a table counted | 44% (33-67) |
| Inserts whose object is bounded to valid objects | 80% (20-98) |
| Inserts whose destination is bounded so | 64% (37-86) |
| Sets of a reference global whose value is bounded so | 59% (33-84) |

In the 35 winning plays a median of 9 reference globals change, on 81% of turns, and they are 17% of all changes of globals.

- The analysis does not tell which stores to tables carry references.
- A slot of a table is not a place in the p-code, so tables are counted by their loads.

## What a win needs

Measured once on the 35 stories with a script, at seed 1, with a tool that is not kept. Every byte of a story got one owner (a routine, a string, an object, a word or the shared tables). The winning lines and every word of the dictionary were typed at every prompt of the win, and again in every room that this reached beyond the win. Figures are shares of the story file.

| Share of the file | Median | Range |
| --- | --- | --- |
| Run or printed by the win, or an object or word that it uses | 31% | 13-46 |
| Run or printed by another line at a prompt of the win | 20% | 16-26 |
| Named by something but never run or printed | 35% | 21-50 |
| Led to only by rooms that the win never enters | 3.5% | 0-21 |
| Named by nothing | 0.0% | 0-1.0 |

- Rooms that the win never enters, with what only they lead to, are over 1% of the file in 26 stories and over 5% in 12. The largest are A Mind Forever Voyaging (21%), Deadline (13%) and Border Zone (11%). Nord and Bert, Ballyhoo, Bureaucracy and Hitchhiker have under 0.3%.
- In 24 stories the win and the play around it reach at least 95% of the rooms. Under 80% are reached in Beyond Zork, Mini-Zork II, Moonmist, Witness and Zork III.
- A script that knows an answer does not read its clue, so a room that only holds a clue counts as not needed.
- One win is measured. Another win may need what this one does not.
- A word of data that equals a packed address counts as a reference, and a string counts as printed when its text is in the output of a turn. Both are approximations.

## Limits

* The winning plays come from scripts that a person wrote. Shorter or other wins may exist.
* Properties are in neither state key, and the wider key counts what the parser keeps of the last line.
* A play that survives a line is one that the fixed commands still win. A script that reacts would survive more.
* Version 6 stories have no script, so only their code is measured.
* The facts rest on the assumptions that the analysis names, and their format is not stable.
