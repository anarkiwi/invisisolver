# invisisolver

Automated solving of Infocom and other Z-machine interactive fiction, working from ZIL recovered
by the Deity Informant decompiler. The project is at the scoping stage: it has a ZIL reader
and static analyses, and no solver yet.

```
pip install -e .[test]
invisisolver-cone story.zil cone.json
invisisolver-rules story.zil rules.json
pytest -n auto --dist=worksteal
```

## Documentation

- [Z-machine architecture](docs/z-machine.md): memory, objects, input and what state is
- [Game model](docs/game-model.md): how Infocom and Inform stories parse commands, take turns
  and run timers
- [Tools](docs/tools.md): using dezorkify and Deity Informant, and building a local corpus
- [Approaches](docs/approaches.md): published and adjacent methods for solving these games, and
  how they fit this project

- [Cone of influence](docs/cone.md): which state the endings depend on, measured for Suspended
- [Rules](docs/rules.md): guarded state changes priced by what they require, and the plan
  behind each ending

## License

Apache License 2.0. See [LICENSE](LICENSE).
