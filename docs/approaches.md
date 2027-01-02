# Approaches to automated solving

What published work and adjacent fields offer for solving Z-machine games, and how each fits
what this project has: an exact, batchable [virtual machine](tools.md) and the game's own
[recovered source](tools.md#reading-recovered-zil). Background is in the
[Z-machine](z-machine.md) and [game model](game-model.md) pages.

## Why these games are hard

- **Action space.** Commands are free text. [Jericho][jericho] counts 98 million template
  actions for Zork I, of which a handful change state in any given turn.
- **Sparse, delayed reward.** Score changes are rare and often many moves after the deciding
  action.
- **Bottlenecks.** Progress passes through states that need one exact sequence, such as
  carrying a lit lamp into the dark cellar in Zork I ([Ammanabrolu et al.][grue]).
- **Irreversibility.** Items are consumed, timers expire and actors die. A state can be
  unwinnable long before the game says so.
- **Hidden inputs.** Random draws and, in some stories, wall-clock time.
- **Knowledge in prose.** Some puzzles are only hinted at in room and object text, or in the
  printed material sold with the game. A solver that does not read prose has to find these by
  search.

## What prior work assumes

Nearly all published agents treat the game as a black box that returns text and a score. Most
use Jericho, which wraps the Frotz interpreter and adds "handicaps": save and restore, the
object tree, a world-state hash, and valid-action detection by trying candidate commands and
keeping those that change the state. The [survey by Osborne et al.][survey] covers the field.

This project starts from a different place. The interpreter runs batches of turns from shared
snapshots, states compare exactly under a mask, and the program that decides every outcome is
available as ZIL. That makes search cheap and makes program analysis possible, which the
learning literature could not assume.

## Families of approach

### Search over the interpreter

Exact snapshots turn the game into a graph to be searched.

- **Breadth-first search with deduplication** is complete for what the command set can reach
  and needs only a state mask. It is limited by branching, not by depth of reasoning.
- **Novelty search.** Width-based planning ([Lipovetzky et al.][iw], [Bandres et al.][iwpix])
  prunes a breadth-first search to states that make some feature true for the first time. It
  needs a simulator, not an action model, and matched tree search on Atari. Object locations,
  attributes and global values are natural features here.
- **Go-Explore** ([Ecoffet et al.][goexplore]) keeps an archive of distinct "cells", returns to
  a promising one by restoring it, and explores from there. [Madotto et al.][goexploretext]
  applied it to text games. Snapshots make the "return" step exact and free.
- **Monte-Carlo tree search.** [MC-LAVE][mclave] combines it with learned value estimates over
  language actions.
- **Fuzzing.** A [coverage-guided fuzzer][fuzz] fed from the game's dictionary plays Mini-Zork
  with no model of the game. [IJON][ijon] shows that naming a few state variables as feedback
  lets a fuzzer solve mazes and game levels that code coverage alone does not.

All of these depend on the candidate commands and on what counts as a new state.

### Shrinking the action space

- **Templates and vocabulary.** Jericho extracts verb templates and the dictionary, then
  filters by state change. [NAIL][nail] is a hand-built agent using such heuristics.
- **From the program.** The grammar table lists every command shape and its action, and each
  object's name words are in its properties. Candidates can be built as action, direct object
  and indirect object over the objects in scope, then rendered to text.
- **Learned proposers.** [CALM][calm] trains a language model on human transcripts to propose a
  few plausible commands per state.

### Learning agents

Reinforcement learners ([DRRN][drrn], [KG-A2C][kga2c], [Q\*BERT and MC!Q\*BERT][qbert],
[XTX][xtx]) learn a policy from the text. They establish the benchmarks and name the
obstacles, but do not solve these games: XTX reports 103 of 350 points on Zork I with a
deterministic game, against about 40 for earlier agents. Knowledge graphs built from the text
and explicit return-to-frontier phases are the ideas that helped most. Both are direct here:
the object tree is the knowledge graph, and a snapshot is the frontier.

### Language-model agents

Current benchmarks run large language models on these games with no tools.
[TALES][tales] finds the best models under 15% on games written for people, and
[TextQuests][textquests] uses 25 Infocom games to test long-context reasoning. An
[independent run][affine] reports 222 of 350 on Zork I for the strongest model tried. The
models bring common sense about what to try, and lose track of maps, inventory and long plans.

This project does not use a language model. These results are the comparison, not a component.

### Program analysis

Two papers solve text adventures from their code. Both use Scott Adams games, which are far
smaller than Infocom's.

- **Symbolic execution.** [ScottCheck][scottcheck] executes the game with symbolic player
  input and asks an SMT solver for an input sequence that reaches the winning state.
- **Bounded model checking.** [Lester][lester] translates a game to C and uses a model checker.
  Off-the-shelf tools fail on the interpreter loop until it is removed by partial evaluation:
  specialising the interpreter to one game's script.

No published work does this for the Z-machine. Recovered ZIL is already the result of that
partial evaluation: the game's logic as routines, without the interpreter.

The parser is the obstacle. An earlier experiment here ran recovered ZIL with symbolic input
words and counted about 7 thousand paths for a two-word command and 150 thousand for three
([deity-informant-zil#6][di6]). The [game model](game-model.md) suggests the cut: treat the
parser's result (action, direct object, indirect object) as the symbolic input and analyse the
handlers from there.

Related techniques from software testing:

- **Concolic execution** ([KLEE][klee]) follows a concrete run and solves for inputs that flip
  one branch. Applied to one handler it answers "what state makes this succeed?".
- **Forced branches.** `dezorkify explore` already takes untaken branch sides by changing
  memory. Each forced side names a condition some real state must meet.
- **Dependency analysis.** Find the instructions that write the score or end the game, then
  the conditions guarding them, then the writers of those conditions. The result is a partial
  order of subgoals, close to the landmarks of classical planning.

## A combined design

The strongest design uses each family where it is cheap:

1. **Actions from the grammar.** Enumerate (action, object, object) over objects in scope, not
   text over the dictionary.
2. **Exact graph search** with novelty or an archive, over masked states.
3. **Subgoals from the code.** Dependency analysis from score and ending writes orders the
   search and says which state features matter for novelty.
4. **Targeted solving.** Where search stalls at a guard, solve for the state that passes it and
   make that a subgoal.

Step 1 needs the parser's behaviour recovered, which the next section covers.

## Recovering the parser

Concrete play never needs a model of the parser: the story parses its own input. A model is
needed for two things. Search needs the inverse, a command text for an intended action. Analysis
needs the boundary, so that handlers can be studied with the action as input and the parser
left out.

### The boundary

The parser's result is a few globals (action, direct object, indirect object) read by the
dispatcher. They are found from the code, not from names:

- The dispatcher is the routine that loads a routine address from a table indexed by a value
  and calls it, on every turn that parses.
- The index traces back to a global written after `READ`. That global is the action. The
  object globals are those the dispatcher copies or passes alongside it.
- The [virtual machine](tools.md) can stop at the dispatcher's address, so the action and
  objects of any command can be read exactly, without interpreting output text.

### Static recovery

Follow the code that consumes the parse buffer:

1. **Word classes.** The parser reads data bytes of each dictionary entry and branches on
   them. Those bytes partition the dictionary into classes (verb, preposition, noun, adjective,
   direction, ignored) and give each verb and preposition a number.
2. **Grammar lines.** The verb number indexes a table. Running the matching code over that
   table with only table contents and constants known, and branching both ways elsewhere, shows
   which bytes are compared with preposition numbers, which count objects, which are tested as
   attributes and which become the action.
3. **Object words.** The properties that the object matcher compares with input words are the
   noun and adjective lists.

dezorkify 0.4.0 implemented steps 1 and 2 this way ([idioms][idioms]) before the feature was
removed. Inform stories need none of it for grammar: the compiler's table format is documented.

### Learning by query

The parser can also be treated as an unknown machine and learned from the outside:

- **Alphabet.** One symbol per word class and number from step 1, not per word. Words that the
  story cannot tell apart are one symbol.
- **Output.** What is read at the dispatcher: the action, and which slot each object went to, or
  a rejection.
- **Method.** Active automata learning ([Angluin][lstar]; tools such as [AALpy][aalpy] and
  [LearnLib][learnlib]) asks membership queries, here commands run in a batch from one
  snapshot, and builds the smallest machine consistent with the answers.

This needs no understanding of the code and gives a checked model, but only of what was
queried. The grammar is finite and small, so static recovery bounds the queries and learning
confirms them.

### What stays in the story

Scope, disambiguation, implicit takes and orphaned commands depend on game state. They are not
worth modelling. A candidate command is rendered from the grammar and the object's words, run,
and accepted if the dispatcher is reached with the intended action and objects. The story is
the oracle and the model only has to propose.

## Cases that need care

- **Randomness.** A solution found under one seed may fail under another. Either fix the
  draws, which gives a replay for one interpreter, or require success over all draws and treat
  chance as an opponent.
- **Timers and resources.** The lamp, hunger and similar count moves. They make move count
  part of the state and rule out masking it entirely.
- **Dead ends.** Detecting that a state cannot reach the goal prunes most of the graph.
  Consumed items and expired timers are the usual causes.
- **Mazes and large maps.** They multiply states without progress. Position is one feature
  among many for novelty, not the whole state.
- **Questions from the parser.** Disambiguation and "what do you want to...?" prompts are
  turns with a different input meaning.
- **Timed input.** Stories that interrupt input make the wall clock an input.
- **Outside knowledge.** Copy protection and puzzles that depend on packaged material cannot be
  derived from the story file alone.

## Measuring

Score is the common measure, with completion and command count for full solutions. Published
results distinguish deterministic from stochastic play, so a result should state how random
draws were handled. Jericho's supported games and the Infocom titles in TextQuests are the sets
others report on.

## References

### Environments and surveys

- [Interactive Fiction Games: A Colossal Adventure][jericho], Hausknecht et al., 2020 (Jericho)
- [TextWorld: A Learning Environment for Text-based Games](https://arxiv.org/abs/1806.11532), Côté et al., 2018
- [A Survey of Text Games for Reinforcement Learning informed by Natural Language][survey], Osborne et al., 2022
- [TALES: Text Adventure Learning Environment Suite][tales], Cui et al., 2025
- [TextQuests: How Good are LLMs at Text-Based Video Games?][textquests], Phan et al., 2025
- [LLMs Playing Zork][affine], Affine Layer

### Agents

- [Deep Reinforcement Learning with a Natural Language Action Space][drrn], He et al., 2016 (DRRN)
- [NAIL: A General Interactive Fiction Agent][nail], Hausknecht et al., 2019
- [Graph Constrained Reinforcement Learning for Natural Language Action Spaces][kga2c], Ammanabrolu and Hausknecht, 2020 (KG-A2C)
- [How To Avoid Being Eaten By a Grue: Exploration Strategies for Text-Adventure Agents][grue], Ammanabrolu et al., 2020
- [How to Avoid Being Eaten by a Grue: Structured Exploration Strategies for Textual Worlds][qbert], Ammanabrolu et al., 2020 (Q\*BERT, MC!Q\*BERT)
- [Keep CALM and Explore][calm], Yao et al., 2020
- [Monte-Carlo Planning and Learning with Language Action Value Estimates][mclave], Jang et al., 2021
- [Multi-Stage Episodic Control for Strategic Exploration in Text Games][xtx], Tuyls et al., 2022 (XTX)

### Search

- [Classical Planning with Simulators: Results on the Atari Video Games][iw], Lipovetzky, Ramírez and Geffner, 2015
- [Planning with Pixels in (Almost) Real Time][iwpix], Bandres, Bonet and Geffner, 2018
- [Go-Explore: a New Approach for Hard-Exploration Problems][goexplore], Ecoffet et al., 2019
- [Exploration Based Language Learning for Text-Based Games][goexploretext], Madotto et al., 2020
- [Fuzzing the Z-Machine][fuzz], 8bitworkshop
- [IJON: Exploring Deep State Spaces via Fuzzing][ijon], Aschermann et al., 2020

### Program analysis

- [Solving Interactive Fiction Games via Partial Evaluation and Bounded Model Checking][lester], Lester, 2020
- [An Adventure in Symbolic Execution][scottcheck], Érdi, 2020 (ScottCheck)
- [KLEE][klee], symbolic execution engine
- [Learning regular sets from queries and counterexamples][lstar], Angluin, 1987
- [AALpy][aalpy] and [LearnLib][learnlib], automata learning libraries
- [dezorkify 0.4.0 idioms][idioms]: exits and grammar recovered from compiled code

[jericho]: https://arxiv.org/abs/1909.05398
[survey]: https://arxiv.org/abs/2109.09478
[tales]: https://arxiv.org/abs/2504.14128
[textquests]: https://arxiv.org/abs/2507.23701
[affine]: https://affinelayer.com/zork/
[drrn]: https://arxiv.org/abs/1511.04636
[nail]: https://arxiv.org/abs/1902.04259
[kga2c]: https://arxiv.org/abs/2001.08837
[grue]: https://arxiv.org/abs/2002.08795
[qbert]: https://arxiv.org/abs/2006.07409
[calm]: https://arxiv.org/abs/2010.02903
[mclave]: https://mlanthology.org/iclr/2021/jang2021iclr-montecarlo
[xtx]: https://arxiv.org/abs/2201.01251
[iw]: https://www.ijcai.org/Abstract/15/230
[iwpix]: https://arxiv.org/abs/1801.03354
[goexplore]: https://arxiv.org/abs/1901.10995
[goexploretext]: https://arxiv.org/abs/2001.08868
[fuzz]: https://8bitworkshop.com/blog/misc/fuzzing-the-z-machine.md.html
[ijon]: https://github.com/RUB-SysSec/ijon
[lester]: https://arxiv.org/abs/2012.15365
[scottcheck]: https://erdi.dev/papers/2020-ifl-symbolic-adventure/2020-ifl-symbolic-adventure.pdf
[klee]: https://klee-se.org/
[di6]: https://github.com/anarkiwi/deity-informant-zil/issues/6
[lstar]: https://doi.org/10.1016/0890-5401(87)90052-6
[aalpy]: https://github.com/DES-Lab/AALpy
[learnlib]: https://learnlib.de/
[idioms]: https://github.com/anarkiwi/dezorkify/blob/v0.4.0/docs/idioms.md
