//! Release 63 carousel, balloon and baseball puzzle transitions.
use super::Game;
use anyhow::{Result, bail, ensure};

const PLAYER: u8 = 40;
const CAROUSEL: u16 = 144;
const LAMP_TURNS: usize = 300 + 100 + 50;

fn block(g: &mut Game, actions: &[&str]) -> Result<()> {
    for cmd in actions {
        g.step(cmd)?;
        ensure!(!g.text.contains("You have died"), "death after {cmd}");
    }
    Ok(())
}

fn spin(g: &mut Game, target: u16, heading: &str) -> Result<()> {
    let start = g.room();
    while g.room() != target {
        ensure!(
            g.room() == start && g.commands.len() < LAMP_TURNS,
            "lost in spinning room"
        );
        g.step(heading)?;
        let back = match g.room() {
            r if r == target || r == start => continue,
            159 => "n",
            212 => "sw",
            218 | 87 => "w",
            207 => "e",
            172 => "se",
            206 => "ne",
            238 => "nw",
            30 => "s",
            room => bail!("unexpected carousel exit {room}"),
        };
        g.step(back)?;
    }
    Ok(())
}

fn diamond(g: &mut Game, club: &str) -> Result<()> {
    while g.room() == 19 && g.commands.len() < LAMP_TURNS {
        g.step("n")?;
    }
    ensure!(g.room() == u16::from(g.parent(68)), "missed home plate");
    g.step(club)?;
    let bases = usize::from(g.global(117));
    for i in 0..4 {
        let p = bases + 2 * i;
        let m = g.vm.debug_memory();
        let direction = match u16::from_be_bytes([m[p], m[p + 1]]) {
            24 => "sw",
            25 => "se",
            26 => "nw",
            27 => "ne",
            _ => bail!("invalid base path"),
        };
        g.step(direction)?;
    }
    ensure!(
        g.global(13) != 0 && g.parent(68) == PLAYER,
        "diamond incomplete"
    );
    let exit = match g.room() {
        121 => "s",
        75 => "n",
        202 => "w",
        242 => "e",
        _ => bail!("invalid home plate"),
    };
    g.step(exit)?;
    Ok(())
}

fn princess(g: &mut Game, route: &[&str]) -> Result<()> {
    spin(g, 30, "n")?;
    g.step("n")?;
    block(g, &route[21..70])?;
    ensure!(
        g.global(1) == 60
            && g.parent(107) == PLAYER
            && g.parent(23) == PLAYER
            && g.parent(223) != PLAYER,
        "incomplete dragon rescue"
    );
    ensure!(
        g.room() == CAROUSEL && [127, 33, 3, 181].iter().all(|&id| g.parent(id) == PLAYER),
        "missing key or sphere"
    );
    Ok(())
}

fn robot(g: &mut Game, route: &[&str]) -> Result<()> {
    spin(g, 238, "se")?;
    block(g, &route[79..105])?;
    ensure!(
        g.room() == 187 && g.parent(29) == PLAYER,
        "missing red sphere"
    );
    spin(g, 190, "se")?;
    block(g, &route[110..129])?;
    ensure!(
        g.room() == CAROUSEL
            && g.global(1) == 125
            && [33, 29, 181, 23].iter().all(|&id| g.parent(id) == PLAYER)
            && [134, 3, 127, 131]
                .iter()
                .all(|&id| u16::from(g.parent(id)) == CAROUSEL),
        "missing robot supplies"
    );
    Ok(())
}

fn balloon(g: &mut Game, route: &[&str]) -> Result<()> {
    block(g, &route[129..160])?;
    ensure!(
        g.global(1) == 170 && g.room() == 13 && g.parent(225) == PLAYER,
        "missed balloon payload"
    );
    while g.room() != 177 && g.commands.len() < LAMP_TURNS {
        g.step("wait")?;
        ensure!(
            matches!(g.room(), 13 | 113 | 86 | 177),
            "balloon off course"
        );
    }
    block(g, &route[165..167])?;
    block(g, &route[172..197])?;
    ensure!(
        g.room() == CAROUSEL
            && [78, 97, 146, 246, 3, 134, 127, 131]
                .iter()
                .all(|&id| u16::from(g.parent(id)) == CAROUSEL),
        "failed to assemble treasures"
    );
    Ok(())
}

fn bank(g: &mut Game, route: &[&str]) -> Result<()> {
    block(g, &route[197..226])?;
    ensure!(
        g.room() == 19 && g.parent(56) == PLAYER && g.parent(179) == PLAYER,
        "bank extraction failed"
    );
    diamond(g, route[227])?;
    block(g, &route[233..238])?;
    ensure!(
        g.room() == CAROUSEL
            && g.global(1) == 240
            && [29, 33, 56, 68, 127, 131, 179]
                .iter()
                .all(|&id| g.parent(id) == PLAYER),
        "missing wizard supplies"
    );
    Ok(())
}

fn ending(g: &mut Game, route: &[&str]) -> Result<()> {
    block(g, &route[241..281])?;
    ensure!(g.room() == 159 && g.parent(24) == PLAYER, "missing wand");
    g.step("wave wand at menhir")?;
    block(g, &route[282..])?;
    ensure!(g.room() == 230 && g.global(1) == 400, "missed ending");
    Ok(())
}

// A spell queues its expiry five turns after a draw of at most thirty.
const SPELL_WINDOW: usize = 5 + 30;

fn attempt(g: &mut Game, route: &[&str]) -> Result<()> {
    block(g, &route[..4])?;
    g.step("sw")?;
    block(g, &route[4..13])?;
    for stage in [princess, robot, balloon, bank, ending] {
        let start = g.commands.len();
        loop {
            let delay = g.checkpoint();
            if stage(g, route).is_ok() {
                break;
            }
            g.restore(&delay);
            ensure!(
                g.room() == CAROUSEL && delay.1 - start < SPELL_WINDOW,
                "no safe wizard window"
            );
            let spell = g.global(95);
            g.step("wait")?;
            if g.global(95) != 0 && g.global(95) != spell {
                g.restore(&delay);
                g.step("hello")?;
                ensure!(g.global(95) == 0, "unsafe spell");
            }
        }
    }
    Ok(())
}

pub(super) fn solve(g: &mut Game, route: &[&str]) -> Result<()> {
    ensure!(route.len() == 296, "unexpected Zork II route");
    for _ in 0..SPELL_WINDOW {
        let root = g.checkpoint();
        if attempt(g, route).is_ok() {
            return Ok(());
        }
        g.restore(&root);
        g.step("hello")?;
    }
    bail!("no safe wizard schedule")
}
