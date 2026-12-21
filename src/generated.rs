//! Seeded finite-domain puzzles and cross-representation conformance checks.
pub(crate) mod adventure;
mod inform;
mod oracle;
use crate::{Goal, Outcome, advance, machine, play};
use anyhow::{Context, Result, ensure};
use rand::{Rng, SeedableRng, rngs::StdRng, seq::SliceRandom};
use rayon::prelude::*;
use serde_json::json;
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::Path,
    time::Instant,
};

type Facts = Vec<(usize, u8)>;
#[derive(Clone, Debug)]
struct Action {
    guard: Facts,
    set: Facts,
}
struct Game {
    initial: Vec<u8>,
    goal: Facts,
    actions: Vec<Action>,
    witness: Vec<usize>,
}

fn holds(state: &[u8], facts: &Facts) -> bool {
    facts.iter().all(|&(v, x)| state[v] == x)
}

impl Game {
    fn generate(seed: u64, n: usize, blocked: bool) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        // Position, key (two rooms or carried), intact fuse, then switches.
        let mut initial = vec![0, rng.random_range(0..2), 1];
        initial.extend((0..n).map(|_| rng.random_range(0..2)));
        let mut actions = Vec::new();
        let mut add = |guard, set| {
            actions.push(Action { guard, set });
            actions.len() - 1
        };
        for room in 0..2 {
            add(vec![(0, room)], vec![(0, 1 - room)]);
            add(vec![(0, room), (1, room)], vec![(1, 2)]);
            add(vec![(0, room), (1, 2)], vec![(1, room)]);
        }
        add(vec![(2, 1)], vec![(2, 0)]);
        let mut order: Vec<_> = (3..initial.len()).collect();
        order.shuffle(&mut rng);
        let mut witness = vec![];
        let mut position = 0;
        if initial[1] != 0 {
            witness.push(0);
            position = 1;
        }
        witness.push(3 * position + 1);
        let mut goal = vec![(2, 1)];
        for (index, &v) in order.iter().enumerate() {
            let room = rng.random_range(0..2);
            if room != position {
                witness.push(3 * position);
                position = room;
            }
            let desired = 1 - initial[v];
            let mut guard = vec![(0, room as u8), (v, initial[v])];
            if index == 0 || rng.random_bool(0.5) {
                guard.push((1, 2));
            }
            if index > 0 {
                let fan_in = rng.random_range(1..=index);
                let mut previous = order[..index].to_vec();
                let (dependencies, _) = previous.partial_shuffle(&mut rng, fan_in);
                guard.extend(dependencies.iter().map(|&p| (p, 1 - initial[p])));
            }
            let mut effect = vec![(v, desired)];
            if index + 1 == n && blocked {
                effect.push((2, 0));
            }
            witness.push(add(guard, effect));
            add(vec![(0, room as u8), (v, desired)], vec![(v, initial[v])]);
            if index + 1 == n || rng.random_bool(0.5) {
                goal.push((v, desired));
            }
        }
        if blocked {
            witness.clear();
        }
        Self {
            initial,
            goal,
            actions,
            witness,
        }
    }

    fn step(&self, s: &[u8], id: usize) -> Vec<u8> {
        let a = &self.actions[id];
        let mut next = s.to_vec();
        if holds(s, &a.guard) {
            for &(v, x) in &a.set {
                next[v] = x;
            }
        }
        next
    }

    fn wins(&self, path: &[usize]) -> bool {
        let mut state = self.initial.clone();
        for &id in path {
            state = self.step(&state, id);
            if holds(&state, &self.goal) {
                return true;
            }
        }
        false
    }

    fn verify(
        &self,
        story: &[u8],
        layout: &inform::Layout,
        plan: Option<&[usize]>,
    ) -> Result<usize> {
        let mut vm = machine(story, 1);
        let goal = Goal::Text("VICTORY".into());
        let Outcome::Next(start) = advance(&mut vm, &goal, false)? else {
            anyhow::bail!("no prompt")
        };
        let decode = layout.decoder(story, &vm, self.initial.len())?;
        ensure!(decode(&start.memory) == self.initial, "wrong initial state");
        if let Some(path) = plan {
            let mut replay = start.clone();
            for (step, &id) in path.iter().enumerate() {
                match play(&mut vm, &replay, &layout.words[id], &goal, false)? {
                    Outcome::Next(s) if step + 1 < path.len() => replay = s,
                    Outcome::Hit if step + 1 == path.len() => {}
                    _ => anyhow::bail!("oracle replay failed at step {step}"),
                }
            }
        }
        let mut seen = HashSet::from([self.initial.clone()]);
        let mut queue = VecDeque::from([(self.initial.clone(), start, 0usize)]);
        let mut distance = None;
        while let Some((state, prompt, depth)) = queue.pop_front() {
            for (id, cmd) in layout.words.iter().enumerate() {
                let next = self.step(&state, id);
                let won = holds(&next, &self.goal);
                match play(&mut vm, &prompt, cmd, &goal, false)? {
                    Outcome::Hit if won => {
                        distance.get_or_insert(depth + 1);
                    }
                    Outcome::Next(s) if !won && decode(&s.memory) == next => {
                        if seen.insert(next.clone()) {
                            queue.push_back((next, s, depth + 1));
                        }
                    }
                    _ => anyhow::bail!(
                        "transition mismatch at {state:?} via {cmd}, expected {next:?}, win={won}"
                    ),
                }
            }
        }
        ensure!(
            distance == plan.map(<[usize]>::len),
            "VM shortest distance {distance:?} differs from oracle"
        );
        Ok(seen.len())
    }
}

fn generate(dir: &Path, seed: u64, n: usize, blocked: bool) -> Result<()> {
    fs::create_dir(dir)?;
    let game = Game::generate(seed, n, blocked);
    ensure!(
        blocked || game.wins(&game.witness),
        "invalid generated witness"
    );
    let bound = if blocked {
        2 * n + 2
    } else {
        game.witness.len()
    };
    let plan = oracle::shortest(&game, bound)?;
    match &plan {
        Some(path) => ensure!(!blocked && game.wins(path), "invalid oracle plan"),
        None => ensure!(blocked, "oracle missed known win"),
    }
    let mut variants = Vec::new();
    for objects in [false, true] {
        let layout = inform::Layout::new(seed, game.actions.len(), objects);
        let name = if objects { "objects" } else { "globals" };
        let story = layout.compile(dir, name, &game)?;
        let states = game.verify(&story, &layout, plan.as_deref())?;
        let commands = plan
            .as_ref()
            .map(|path| path.iter().map(|&id| &layout.words[id]).collect::<Vec<_>>());
        variants.push(json!({"name":name,"states":states,"transitions":states*layout.words.len(),"vocabulary":layout.words,"plan":commands}));
    }
    let actions = game
        .actions
        .iter()
        .map(|a| json!({"guard":a.guard,"set":a.set}))
        .collect::<Vec<_>>();
    let reference = json!({"seed":seed,"blocked":blocked,"bound":bound,"initial":game.initial,"goal":game.goal,"actions":actions,"witness":game.witness,"shortest":plan,"variants":variants});
    fs::write(
        dir.join("reference.json"),
        serde_json::to_vec_pretty(&reference)?,
    )?;
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let [dir, seed, count, n, rest @ ..] = args else {
        anyhow::bail!("expected --generate DIR SEED COUNT SWITCHES [--blocked]")
    };
    let blocked = matches!(rest,[s] if s=="--blocked");
    ensure!(rest.is_empty() || blocked, "unknown generation flag");
    let seed = seed.parse::<u64>()?;
    let count = count.parse::<u64>()?;
    let n = n.parse::<usize>()?;
    ensure!(
        (1..=10).contains(&n) && count > 0,
        "expected 1..10 switches and positive count"
    );
    batch(dir, seed, count, |path, s| generate(path, s, n, blocked))
}

fn batch(
    dir: &str,
    seed: u64,
    count: u64,
    make: impl Fn(&Path, u64) -> Result<()> + Sync,
) -> Result<()> {
    ensure!(count > 0, "expected positive count");
    let end = seed.checked_add(count - 1).context("seed overflow")?;
    let dir = Path::new(dir);
    fs::create_dir_all(dir)?;
    let start = Instant::now();
    let done = std::sync::atomic::AtomicU64::new(0);
    (seed..=end)
        .into_par_iter()
        .try_for_each(|s| -> Result<()> {
            make(&dir.join(s.to_string()), s).with_context(|| format!("seed {s}"))?;
            let i = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            eprintln!(
                "games={i}/{count} {:.1} games/s",
                i as f64 / start.elapsed().as_secs_f64()
            );
            Ok(())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig{cases:16, ..ProptestConfig::default()})]
        #[test]
        fn shrinkable_games(seed in any::<u64>(),n in 1usize..=4, extras in prop::collection::btree_set(0usize..15,0..=15)){
            let mut game=Game::generate(seed,n,false);
            let mut indices=vec![0;game.actions.len()];
            let mut kept=Vec::new();
            for (id,action) in game.actions.into_iter().enumerate(){
                if game.witness.contains(&id)||extras.contains(&id){
                    indices[id]=kept.len();
                    kept.push(action);
                }
            }
            game.actions=kept;
            game.witness.iter_mut().for_each(|id|*id=indices[*id]);
            prop_assert!(game.wins(&game.witness));
            let plan=oracle::shortest(&game,game.witness.len()).unwrap().unwrap();
            prop_assert!(game.wins(&plan));
            let dir=tempfile::tempdir_in("target")?;
            for objects in [false,true]{
                let layout=inform::Layout::new(seed,game.actions.len(),objects);
                let story=layout.compile(dir.path(),"puzzle",&game).unwrap();
                game.verify(&story,&layout,Some(&plan)).unwrap();
            }
        }
    }

    #[test]
    fn binary_only_search() -> Result<()> {
        let dir = tempfile::tempdir_in("target")?;
        for blocked in [false, true] {
            let seed = if blocked { "2" } else { "1" };
            let mut args = vec![dir.path().to_str().unwrap(), seed, "1", "2"];
            if blocked {
                args.push("--blocked");
            }
            let args = args.into_iter().map(str::to_owned).collect::<Vec<_>>();
            run(&args)?;
            assert!(run(&args).is_err());
            let case = dir.path().join(seed);
            let reference: serde_json::Value =
                serde_json::from_slice(&fs::read(case.join("reference.json"))?)?;
            for name in ["globals", "objects"] {
                let story = fs::read(case.join(format!("{name}.z3")))?;
                assert_eq!(story[0], 3);
                let route = crate::solve(
                    &story,
                    Goal::Text("VICTORY".into()),
                    8,
                    1,
                    vec!["--graph".into(), "--compact".into()],
                );
                if blocked {
                    assert!(route.unwrap_err().to_string().contains("no winning policy"));
                    assert!(reference["shortest"].is_null());
                } else {
                    assert_eq!(
                        route?.len(),
                        reference["shortest"].as_array().unwrap().len()
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn rejects_divergent_effect() -> Result<()> {
        let mut game = Game::generate(3, 2, false);
        let layout = inform::Layout::new(3, game.actions.len(), true);
        let dir = tempfile::tempdir_in("target")?;
        let story = layout.compile(dir.path(), "puzzle", &game)?;
        game.actions[0].set.clear();
        let error = game.verify(&story, &layout, None).unwrap_err();
        assert!(error.to_string().contains("transition mismatch"));
        Ok(())
    }
}
