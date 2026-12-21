//! Generated maps and item dependencies for a parser-based rescue game.
use super::{Action, Game, holds};
use crate::{Goal, Outcome, advance, machine, play};
use anyhow::{Result, ensure};
use rand::{Rng, SeedableRng, rngs::StdRng, seq::SliceRandom};
use serde_json::json;
use std::{
    collections::{BTreeSet, VecDeque},
    fmt::Write,
    fs,
    path::Path,
    process::Command,
};

const ROOMS: [(&str, &str); 7] = [
    (
        "Jetty",
        "Salt spray sweeps across the planks. Somewhere offshore an engine is idling.",
    ),
    (
        "Keeper's Office",
        "The watch schedule curls away from the wall. A desk stands beneath it.",
    ),
    (
        "Workshop",
        "Sawdust and iron filings cover the floor. An anchor marks the supply cabinet.",
    ),
    (
        "Horn House",
        "A brass trumpet points out to sea. Its cord runs through a gearbox.",
    ),
    ("Mess Hall", "The tea in the chipped mugs is still warm."),
    (
        "Cellar",
        "Your lantern picks out a dry patch between pools of black water.",
    ),
    (
        "Lantern Gallery",
        "The beacon socket is flanked by red and green buttons. Push one to select the channel.",
    ),
];
const SOUND: usize = 11;
const LOOT: [&str; 4] = ["key", "locket", "lens", "gear"];
const SOURCES: [&str; 4] = ["Desk", "Place5", "Cabinet", "Keeper"];

type Map = Vec<Vec<(&'static str, usize)>>;

fn map(rng: &mut StdRng) -> Map {
    let mut edges = vec![vec![]; ROOMS.len()];
    let dirs = [
        (0, 1, "north"),
        (1, 0, "east"),
        (0, -1, "south"),
        (-1, 0, "west"),
    ];
    let mut places = vec![(0, 0)];
    while places.len() < 5 {
        let border = places
            .iter()
            .flat_map(|&(x, y)| dirs.iter().map(move |&(dx, dy, _)| (x + dx, y + dy)))
            .filter(|p| !places.contains(p))
            .collect::<BTreeSet<_>>();
        places.push(
            *border
                .iter()
                .nth(rng.random_range(0..border.len()))
                .unwrap(),
        );
    }
    for (id, &(x, y)) in places.iter().enumerate() {
        for (dx, dy, dir) in dirs {
            if let Some(to) = places.iter().position(|p| *p == (x + dx, y + dy)) {
                edges[id].push((dir, to));
            }
        }
    }
    let mut connect = |a: usize, b: usize, out, back| {
        edges[a].push((out, b));
        edges[b].push((back, a));
    };
    connect(rng.random_range(1..5), 5, "down", "up");
    connect(rng.random_range(1..5), 6, "up", "down");
    edges
}

fn rooms(map: &Map) -> String {
    let mut text = String::new();
    for (id, exits) in map.iter().enumerate() {
        let (title, description) = ROOMS[id];
        let dirs = exits.iter().map(|e| e.0).collect::<Vec<_>>().join(", ");
        write!(
            &mut text,
            "Object Place{id} \"{title}\" with description \"{description} Exits: {dirs}.\""
        )
        .unwrap();
        for &(dir, dest) in exits {
            write!(&mut text, ", {}_to Place{dest}", &dir[..1]).unwrap();
        }
        text.push_str(if id == 5 { ";\n" } else { " has light;\n" });
    }
    text
}

struct Island {
    map: Map,
    lamp: usize,
    keeper: usize,
    log: usize,
    source: [usize; 4],
    red: bool,
    window: u8,
}
impl Island {
    fn new(seed: u64) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut source = [0; 4];
        let mut open = vec![0, 1];
        let mut tools = [0, 1];
        tools.shuffle(&mut rng);
        for item in tools {
            source[item] = open.swap_remove(rng.random_range(0..open.len()));
            open.push(item + 2);
        }
        open.shuffle(&mut rng);
        source[2..].copy_from_slice(&open);
        let mut sites = [0, 1, 2, 3, 4];
        sites.shuffle(&mut rng);
        let map = map(&mut rng);
        let mut distance = [u8::MAX; ROOMS.len()];
        distance[3] = 0;
        let mut queue = VecDeque::from([3]);
        while let Some(p) = queue.pop_front() {
            for &(_, to) in &map[p] {
                if distance[to] == u8::MAX {
                    distance[to] = distance[p] + 1;
                    queue.push_back(to);
                }
            }
        }
        Self {
            map,
            window: distance[6] + rng.random_range(1..=4),
            lamp: sites[0],
            keeper: sites[1],
            log: sites[2],
            source,
            red: rng.random(),
        }
    }
    fn color(&self) -> &'static str {
        if self.red { "red" } else { "green" }
    }
    fn source(&self) -> String {
        let gift = self.source.iter().position(|&s| s == 3).unwrap();
        let mut text = include_str!("signal.inf")
            .replace("@ROOMS", &rooms(&self.map))
            .replace("@KEEPER", &self.keeper.to_string())
            .replace("@LOG", &self.log.to_string())
            .replace("@LAMP", &self.lamp.to_string())
            .replace("@TURNS", &self.window.to_string())
            .replace("@START", &(self.window + 1).to_string())
            .replace("@COLOR", self.color())
            .replace("@SAFE", if self.red { "1" } else { "2" })
            .replace("@REWARD", ["BrassKey", "Locket", "Lens", "Gear"][gift])
            .replace("@GIFT", LOOT[gift]);
        for (name, src) in LOOT.iter().zip(self.source) {
            text = text.replace(&format!("@{}", name.to_uppercase()), SOURCES[src]);
        }
        text
    }

    fn model(&self) -> (Game, Vec<String>) {
        const ROOM: usize = 0;
        const LAMP: usize = 1;
        const LIGHT: usize = 2;
        const DRAWER: usize = 3;
        const UNLOCKED: usize = 4;
        const OPEN: usize = 5;
        const LOG: usize = 6;
        const KEY: usize = 7;
        const LOCKET: usize = 8;
        const LENS: usize = 9;
        const GEAR: usize = 10;

        const SAFE: usize = 12;
        let mut actions = Vec::new();
        let mut commands = Vec::new();
        let mut add = |cmd: &str, guard, set| {
            commands.push(cmd.to_string());
            actions.push(Action { guard, set });
        };
        for (room, exits) in self.map.iter().enumerate() {
            for &(dir, dest) in exits {
                let mut guard = vec![(ROOM, room as u8)];
                if dest == 5 {
                    guard.push((LIGHT, 1));
                }
                add(dir, guard, vec![(ROOM, dest as u8)]);
            }
        }
        add(
            "take lantern",
            vec![(ROOM, self.lamp as u8)],
            vec![(LAMP, 1)],
        );
        add("switch on lantern", vec![(LAMP, 1)], vec![(LIGHT, 1)]);
        add("open desk", vec![(ROOM, 1)], vec![(DRAWER, 1)]);
        add(
            "unlock cabinet with key",
            vec![(ROOM, 2), (KEY, 1)],
            vec![(UNLOCKED, 1)],
        );
        add(
            "open cabinet",
            vec![(ROOM, 2), (UNLOCKED, 1)],
            vec![(OPEN, 1)],
        );
        add("read log", vec![(ROOM, self.log as u8)], vec![(LOG, 1)]);
        for (item, src) in self.source.iter().enumerate() {
            let v = KEY + item;
            if *src == 3 {
                add(
                    "give locket to mara",
                    vec![(ROOM, self.keeper as u8), (LOCKET, 1)],
                    vec![(v, 1), (LOCKET, 2)],
                );
            } else {
                let mut guard = match src {
                    0 => vec![(ROOM, 1), (DRAWER, 1)],
                    1 => vec![(ROOM, 5), (LIGHT, 1)],
                    _ => vec![(ROOM, 2), (OPEN, 1)],
                };
                guard.push((v, 0));
                add(&format!("take {}", LOOT[item]), guard, vec![(v, 1)]);
            }
        }
        add(
            "put gear in gearbox",
            vec![(ROOM, 3), (GEAR, 1)],
            vec![(GEAR, 2)],
        );
        add(
            "pull cord",
            vec![(ROOM, 3), (GEAR, 2), (SOUND, 0)],
            vec![(SOUND, self.window)],
        );
        add(
            "put lens in socket",
            vec![(ROOM, 6), (LENS, 1)],
            vec![(LENS, 2)],
        );
        for remaining in 1..=self.window {
            add(
                &format!("push {} button", self.color()),
                vec![(ROOM, 6), (LENS, 2), (SOUND, remaining), (LOG, 1)],
                vec![(SAFE, 1), (SOUND, 0)],
            );
        }
        (
            Game {
                initial: vec![0; SAFE + 1],
                goal: vec![(SAFE, 1)],
                actions,
                witness: vec![],
            },
            commands,
        )
    }
}

fn plan(game: &Game) -> Result<Vec<usize>> {
    let mut queue = VecDeque::from([0]);
    let mut states = vec![(game.initial.clone(), None::<(usize, usize)>)];
    let mut seen = std::collections::HashSet::from([game.initial.clone()]);
    while let Some(node) = queue.pop_front() {
        if holds(&states[node].0, &game.goal) {
            let mut path = Vec::new();
            let mut curr = node;
            while let Some((prev, id)) = states[curr].1 {
                path.push(id);
                curr = prev;
            }
            path.reverse();
            return Ok(path);
        }
        for (id, action) in game.actions.iter().enumerate() {
            if !holds(&states[node].0, &action.guard) {
                continue;
            }
            let mut next = game.step(&states[node].0, id);
            if next == states[node].0 {
                continue;
            }
            if states[node].0[SOUND] > 0 {
                next[SOUND] = next[SOUND].saturating_sub(1);
            }
            if seen.insert(next.clone()) {
                queue.push_back(states.len());
                states.push((next, Some((node, id))));
            }
        }
    }
    anyhow::bail!("unreachable rescue")
}

fn generate(dir: &Path, seed: u64) -> Result<()> {
    fs::create_dir(dir)?;
    let island = Island::new(seed);
    let (game, commands) = island.model();
    let path = plan(&game)?;
    let solution = path
        .iter()
        .map(|&id| commands[id].clone())
        .collect::<Vec<_>>();
    fs::write(dir.join("win.txt"), solution.join("\n") + "\n")?;
    let source = dir.join("signal.inf");
    fs::write(&source, island.source())?;
    let bin = dir.join("signal.z3");
    let out = Command::new("inform6")
        .args(["-v3", "+include_path=target/puny/lib"])
        .arg(source)
        .arg(&bin)
        .output()?;
    ensure!(
        out.status.success(),
        "inform6: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let story = fs::read(bin)?;
    let mut vm = machine(&story, 1);
    let goal = Goal::Text("You have won".into());
    let mut state = advance(&mut vm, &goal, false)?;
    for (i, cmd) in solution.iter().enumerate() {
        let Outcome::Next(p) = state else {
            anyhow::bail!("ended before {cmd}")
        };
        if i + 1 == solution.len() {
            let wrong = if island.red {
                "push green button"
            } else {
                "push red button"
            };
            ensure!(
                matches!(
                    play(
                        &mut vm,
                        &p,
                        wrong,
                        &Goal::Text("The ferry is lost".into()),
                        false
                    )?,
                    Outcome::Hit
                ),
                "wrong signal did not lose"
            );
        }
        state = play(&mut vm, &p, cmd, &goal, false)?;
    }
    ensure!(matches!(state, Outcome::Hit), "witness failed");
    let actions = commands
        .iter()
        .zip(game.actions)
        .map(|(cmd, a)| json!({"command":cmd,"guard":a.guard,"set":a.set}))
        .collect::<Vec<_>>();
    let reference = json!({"variables":["room","has_lantern","lit","desk_open","cabinet_unlocked","cabinet_open","read_log","key","locket","lens","gear","turns_remaining","rescued"],"window":island.window,"rooms":ROOMS.map(|r|r.0),"seed":seed,"map":island.map,"initial":game.initial,"actions":actions,"goal":game.goal,"witness":solution});
    fs::write(
        dir.join("reference.json"),
        serde_json::to_vec_pretty(&reference)?,
    )?;
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let [dir, seed, count] = args else {
        anyhow::bail!("expected --adventures DIR SEED COUNT")
    };
    ensure!(
        Path::new("target/puny/lib/puny.h").exists(),
        "run tests/puny.sh first"
    );
    super::batch(dir, seed.parse()?, count.parse()?, generate)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connected_islands() -> Result<()> {
        let mut colors = BTreeSet::new();
        let mut arrangements = BTreeSet::new();
        for seed in 0..32 {
            let island = Island::new(seed);
            colors.insert(island.red);
            arrangements.insert(island.source);
            let (game, commands) = island.model();
            let path = plan(&game)?;
            let horn = path
                .iter()
                .position(|&id| commands[id] == "pull cord")
                .unwrap();
            assert!(path.len() - horn - 1 <= usize::from(island.window));
            assert!(path.iter().any(|&id| commands[id] == "give locket to mara"));
            assert!(
                path.iter()
                    .any(|&id| commands[id] == "unlock cabinet with key")
            );
            for (from, exits) in island.map.iter().enumerate() {
                let directions = exits.iter().map(|&(dir, _)| dir).collect::<BTreeSet<_>>();
                assert_eq!(directions.len(), exits.len());
                for &(_, to) in exits {
                    assert!(island.map[to].iter().any(|&(_, other)| other == from));
                }
            }
        }
        assert_eq!(colors.len(), 2);
        assert!(arrangements.iter().any(|s| s[0] == 3));
        assert!(arrangements.iter().any(|s| s[1] == 2));
        Ok(())
    }
}
