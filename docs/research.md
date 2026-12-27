# Prior research on solving text adventures from the binary

No published system was found that solves a full Infocom game from its story file. The work below covers parts of the problem. *Checked* means that the stated finding was read in the paper, its abstract or the project's own page. Treat the other entries as leads.

## Closest work

| Work | Finding | Use here | Differs from this project |
| --- | --- | --- | --- |
| [Verbrugge and Zhang, *Analyzing Computer Game Narratives*, 2010](https://dl.ifip.org/db/conf/iwec/icec2010/VerbruggeZ10.pdf) (checked) | Dataflow analysis of game code finds which commands can follow each other. The average branching factor of *Return to Zork* chapter 2 fell from 122 to 10. | The same analysis on decoded story code | Games written in a small language made for analysis |
| [Lester, *Solving Interactive Fiction Games via Partial Evaluation and Bounded Model Checking*, 2020](https://arxiv.org/abs/2012.15365) (checked) | Replaced typed text with a choice of verb and noun numbers. The longest solution had 23 moves and took over five hours. The full Adventureland was not solved. | Input below the parser. Bounded model checking for local questions only | Two-word commands. The author calls the Z-machine a difficult target because each game brings its own parser |
| [PlotEx](https://eblong.com/zarf/plotex/) (checked) | Explores the outcomes of hand-written puzzle constraints. Includes a model of Enchanter. Public domain. | An independent check on constraints for Enchanter | Leaves out hunger, thirst and sleep, and models timed puzzles poorly |

## Playing through text

| Work | Finding |
| --- | --- |
| [Jericho, 2019](https://arxiv.org/abs/1909.05398) (checked) | Offers command templates filled with vocabulary words, and detects valid actions by trying them and looking for changes in the world |
| [XTX, 2022](https://arxiv.org/abs/2201.01251) (checked) | Averages 103 of 350 points on a deterministic Zork I |
| [TextQuests, 2025](https://arxiv.org/abs/2507.23701) (checked) | No language model finished any of 25 Infocom games in 500 steps without clues. The best finished five with clues |
| [MC-DML, 2025](https://arxiv.org/abs/2504.16855) (abstract checked) | Combines tree search with a language model on Jericho games |

## Planning

| Work | Finding | Use here |
| --- | --- | --- |
| [Francès et al., *Purely Declarative Action Representations are Overrated*, 2017](https://ijcai.org/proceedings/2017/0600.pdf) (checked) | Width-based search on a black-box simulator solved 282 of 380 planning problems. The planner LAMA solved 264. It struggles with tightly constrained plans whose subgoals do not serialize. | Facts from solutions can focus the search |
| [Hoffmann et al., *Ordered Landmarks in Planning*, 2004](https://arxiv.org/abs/1107.0052) (abstract checked) | A landmark is a fact that is true at some point in every valid plan | One solution cannot show that a fact is a landmark |
| [Steinmetz and Hoffmann, *Search and Learn*, 2017](https://ijcai.org/proceedings/2017/614) (abstract checked) | Learns compact descriptions of states that cannot be escaped, with the best results where resources are limited | Store dead ends as partial states |

### Planners

| Planner | Fits | Lacks |
| --- | --- | --- |
| [Fast Downward](https://www.fast-downward.org/latest/documentation/pddl-support/) (checked) | Conditional effects, disjunction, quantifiers, derived predicates | Numbers and time |
| [ENHSP](https://github.com/hstairs/enhsp) (checked) | Numbers, processes and events | Durative actions. Only one heuristic accepts general formulas, and the full action language is not stable |
| [Aries](https://github.com/plaans/aries) | Integers and scheduling | Conditional effects, in its adapter |

[unified-planning](https://github.com/aiplan4eu/unified-planning) describes a problem once for several planners.

## Deriving constraints

| Work | Finding | Use here |
| --- | --- | --- |
| [Zeller, *Isolating Cause-Effect Chains from Computer Programs*, 2002](https://www.st.cs.uni-saarland.de/papers/fse2002/p201-zeller.pdf) | Swaps parts of the state between a passing and a failing run until a minimal difference remains | Contrasts between whole tasks. Mixed states can be inconsistent and need a third verdict |
| [Muise et al., *Optimal Partial-Order Plan Relaxation via MaxSAT*, 2016](https://jair.org/index.php/jair/article/view/11024) (checked) | An existing heuristic consistently found the optimal way to remove orderings from a plan | Record why an order holds: a task supplies a fact, or would destroy it |
| [Conditional-SAM, 2024](https://arxiv.org/abs/2403.15251) (checked) | Learning action models with conditional effects can need a number of samples exponential in the size of the conditions | Take candidate conditions from the code and test them on forks |
| [DSFuzz, 2023](https://citation.thinkst.com/talk/87001) | Directs a fuzzer through chains of state dependencies | Compare with dependency queries on the story code |

## Consequences for a constraint record

* Give each constraint a strength: observed, sufficient to repair a failure, needed by this solution, or needed by every solution. Replay cannot show the last one.
* Keep alternatives and unknown conditions explicit.
* Give deadlines relative to the event that starts them, with the range of delays and what cancels them.
* Record failures along with successes, and whether a dead end is proven or only not escaped within a bound.
* An incomplete action model can still guide a search, because replay in the VM decides.

## Not found

* A planning model extracted from Z-machine, Inform or ZIL code.
* Width-based search on Infocom games.
* A complexity result for text adventures.
* A public tool for removing plan orderings with MaxSAT.

Karpas et al., *Temporal Landmarks*, 2015, was not read and may help with deadlines. ARMS, LOCM and FAMA, which learn action models, were not reviewed.
