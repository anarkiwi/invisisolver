//! Combat timing and trophy delivery for release 119.
use super::Game;
use anyhow::{Result, bail, ensure};

const TROLL: u8 = 150;
const THIEF: u8 = 164;
const TREASURE_ROOM: u8 = 82;
const EGG: u8 = 105;
const PAINTING: u8 = 92;
const TRUNK: u8 = 229;
const PLAYER: u8 = 44;

fn booty(g: &Game) -> bool {
    [EGG, PAINTING, TRUNK]
        .into_iter()
        .all(|id| g.parent(id) == TREASURE_ROOM)
}

fn fight(g: &mut Game, route: &[&str]) -> Result<bool> {
    let mut safe = g.checkpoint();
    for _ in 0..route.len() {
        if booty(g) {
            g.walk(&route[257..260])?;
            while g.room() == u16::from(TREASURE_ROOM)
                && g.parent(THIEF) == TREASURE_ROOM
                && g.commands.len() - safe.1 < route.len()
            {
                let text = g.step(route[260])?;
                if text.contains("You have died") || text.contains("don't have") || g.ended {
                    break;
                }
            }
            if g.parent(THIEF) == 0 && g.room() == u16::from(TREASURE_ROOM) {
                g.walk(&route[266..268])?;
                g.walk(&route[264..266])?;
                if [EGG, PAINTING].into_iter().all(|id| g.parent(id) == PLAYER) {
                    g.walk(&route[268..])?;
                    if g.win() {
                        return Ok(true);
                    }
                }
            }
            g.restore(&safe);
        }
        g.step("hello")?;
        safe = g.checkpoint();
    }
    Ok(false)
}

pub(super) fn solve(g: &mut Game, route: &[&str]) -> Result<()> {
    ensure!(route.len() == 396, "unexpected Zork I route");
    g.walk(&route[..24])?;
    let mut safe = g.checkpoint();
    for _ in 0..route.len() {
        g.walk(&route[24..28])?;
        if g.parent(TROLL) == 0 {
            g.walk(&route[28..257])?;
            if g.room() == 75 && g.global(1) == 208 && fight(g, route)? {
                return Ok(());
            }
        }
        g.restore(&safe);
        g.step("hello")?;
        safe = g.checkpoint();
    }
    bail!("no winning combat schedule")
}
