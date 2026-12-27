# Infocom catalog

[The Obsessively Complete Infocom Catalog](https://eblong.com/infocom/) supplies one compiled story per title. The [fixture manifest](../tests/infocom.toml) pins a release of each by SHA-256, the PC compilation releases for the four commercial V6 games, and Mini-Zork I and II, the Zork Zero demo, the three-game sampler, Hypochondriac, The Abyss and Restaurant. Zork I release 119 and Suspended release 8 come from the [historical source archive](https://github.com/historicalsource) through `tests/fixtures.sh`.

| Format | Stories |
| --- | --- |
| V3 | Zork II, Deadline, Zork III, Starcross, Suspended, The Witness, Planetfall, Enchanter, Infidel, Sorcerer, Seastalker, Cutthroats, The Hitchhiker's Guide to the Galaxy, Suspect, Wishbringer, Spellbreaker, Ballyhoo, Leather Goddesses of Phobos, Moonmist, Hollywood Hijinx, Stationfall, The Lurking Horror, Plundered Hearts, Mini-Zork I, Mini-Zork II, Sampler, Hypochondriac |
| V4 | A Mind Forever Voyaging, Trinity, Bureaucracy, Nord and Bert |
| V5 | Beyond Zork, Border Zone, Sherlock |
| V6 | Zork Zero, Shogun, Journey, Arthur, Zork Zero demo, The Abyss, Restaurant at the End of the Universe |

The solver plays V3, V4 and V5. Each of those stories has a [script](scripts.md#solutions) in [tests/scripts](../tests/scripts). The V6 stories are pinned only.

## Fetch

Install the [Python dependencies](stoneburner.md) and work from the project root.

```sh
fixturecache fetch tests/infocom.toml
fixturecache verify tests/infocom.toml
tests/fixtures.sh
```

`fixturecache` keeps stories in its cache, which `FIXTURECACHE_DIR` places, and tests look them up by digest. Use `fixturecache prime tests/infocom.toml --from-dir PATH` to seed the cache from local copies and `FIXTURECACHE_OFFLINE=1` to forbid downloads. `tests/fixtures.sh` needs Inform 6 and curl. It compiles the test stories and downloads Zork I and Suspended into `target/`, checking their digests.

Story files are copyrighted. Keep the cache, the stories and logs of their text out of the repository.
