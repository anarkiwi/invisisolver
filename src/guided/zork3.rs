//! Zork III, release 25. Resolve stochastic events against the current prompt.
use super::Game;
use anyhow::{Result, ensure};

const PLAYER: u8 = 35;
const AMULET: u8 = 90;
const OLD_MAN: u8 = 97;
const FIGURE: u8 = 110;
const HOOD: u8 = 148;
const VIEW: usize = 181;
const BOAT_SEEN: usize = 164;
const SHADOW_STRENGTH: usize = 16;
const CLEFT_OPEN: usize = 5;
const GUARDS_PRESENT: usize = 10;
const AQUEDUCT: usize = 66;
const REPELLENT: u8 = 195;
const MACHINE: u8 = 122;
const VAULT: u8 = 103;

fn encounter(g: &mut Game, condition: impl Fn(&Game) -> bool, cycle: &[&str]) -> Result<()> {
    while !condition(g) {
        ensure!(
            g.commands.len() < 1000,
            "Zork III event missing in room {}",
            g.room()
        );
        g.walk(cycle)?;
    }
    Ok(())
}

fn lake_crossing(g: &mut Game, route: &[&str]) -> Result<()> {
    loop {
        let save = g.checkpoint();
        g.walk(&route[16..22])?;
        g.step("jump in lake")?;
        g.walk(&route[23..26])?;
        if g.parent(AMULET) == PLAYER {
            g.walk(&route[26..29])?;
            encounter(g, |g| g.global(VIEW) == 2, &["wait"])?;
            g.walk(&route[32..35])?;
            encounter(g, |g| g.global(VIEW) == 3, &["wait"])?;
            g.walk(&route[36..40])?;
            g.step("jump in lake")?;
            g.walk(&route[41..44])?;
            if g.parent(REPELLENT) == PLAYER
                && g.parent(AMULET) == PLAYER
                && g.global(AQUEDUCT) != 0
            {
                return Ok(());
            }
        }
        g.restore(&save);
        g.walk(&["ne", "sw"])?;
        ensure!(
            g.global(AQUEDUCT) != 0,
            "aqueduct collapsed before crossing"
        );
    }
}

fn duel(g: &mut Game, direction: &str, attack: &str, unmask: &str) -> Result<()> {
    let ocean = g.room();
    loop {
        let saved = g.checkpoint();
        g.step(direction)?;
        let hill = g.room();
        ensure!(hill != ocean, "failed to enter the Land of Shadow");
        encounter(g, |g| u16::from(g.parent(FIGURE)) == hill, &["wait"])?;
        encounter(
            g,
            |g| g.room() != hill || g.global(SHADOW_STRENGTH) <= 1,
            &[attack],
        )?;
        if g.room() == hill {
            g.step(unmask)?;
            if g.parent(HOOD) == PLAYER {
                return Ok(());
            }
        }
        g.restore(&saved);
        g.step("wait")?;
    }
}

pub(super) fn solve(g: &mut Game, route: &[&str]) -> Result<()> {
    ensure!(route.len() == 273, "unexpected Zork III route");
    g.walk(&route[..9])?;
    g.step("drop bread")?;
    lake_crossing(g, route)?;
    g.walk(&route[44..56])?;
    ensure!(g.parent(18) == PLAYER, "failed to cross the aqueduct");
    g.walk(&["get bread", "ne"])?;
    encounter(
        g,
        |g| u16::from(g.parent(OLD_MAN)) == g.room(),
        &["sw", "ne"],
    )?;
    g.walk(&route[13..16])?;
    g.walk(&route[56..72])?;
    ensure!(
        g.room() == 181,
        "failed ocean approach in room {}",
        g.room()
    );
    encounter(g, |g| g.global(BOAT_SEEN) != 0, &["wait"])?;
    g.walk(&route[82..84])?;
    ensure!(g.parent(22) == PLAYER, "missed the sailor");
    duel(g, route[84], route[101], route[107])?;
    g.walk(&route[108..129])?;
    encounter(g, |g| g.global(CLEFT_OPEN) != 0, &["wait"])?;
    g.walk(&route[129..134])?;
    encounter(
        g,
        |g| g.parent(MACHINE) == VAULT,
        &[
            route[132],
            "w",
            "open wooden door",
            "n",
            route[131],
            route[132],
            route[133],
        ],
    )?;
    g.walk(&route[136..139])?;
    ensure!(
        g.global(43) == 776,
        "failed time travel in room {}",
        g.room()
    );
    encounter(g, |g| g.global(GUARDS_PRESENT) == 0, &["open stone door"])?;
    g.walk(&route[144..257])?;
    for obj in [59, HOOD, AMULET, 213, 111, 77, 13] {
        ensure!(
            g.parent(obj) == PLAYER,
            "missing object {obj} at Dungeon Master in room {}",
            g.room()
        );
    }
    g.walk(&route[257..])
}
