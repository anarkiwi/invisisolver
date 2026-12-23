# Solver development

Use [Stoneburner](docs/stoneburner.md) to evaluate search changes. Keep the Rust game solver independent of the development coordinator.

* Before changing a solver policy, save a release build of the reference revision in ignored storage. Compare the same policy across builds with `--baseline-solver`. For a new policy compare it to its reference in the same build.
* Freeze the case list, stories, seeds, command order and bounds before evaluation. Run both checked-in suites with `--protect-work`. Add a reproducer for uncovered behavior. For capabilities outside the literal-command evaluator retain their native tests.
* Read each ledger decision and inspect losses with `stoneburner explain`. Record the hypothesis, reference, results and blockers in the PR. Keep raw story data, ledgers and evidence private. Preserve the study directory to resume an unfinished campaign.
* Keep blocked or unconfirmed policies experimental. Use independent cases and the locked confirmation workflow before proposing a change to the incumbent. Leave acceptance to the project owner.
