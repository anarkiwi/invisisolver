//! The shortest walk to a place, over the map of a V3 story or by trying directions.
use super::{Input, Outcome, PREDICTIONS, Player, Shared, halt, predict, raise, turn};
use crate::{
    goal,
    ir::{Exit, Model},
    objects,
};
use anyhow::{Context, Result, anyhow};
use rhai::{Array, Dynamic, NativeCallContext};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

impl Player {
    /// Find where to walk. A room comes before scenery with the same name.
    fn spot(&mut self, name: &str) -> Result<u16> {
        self.id(name).or_else(|error| {
            let mem = self.vm.debug_memory();
            let rooms = objects::parent(mem, self.here());
            let mut found = (1..=self.game.objects).filter(|&id| {
                rooms != 0 && objects::parent(mem, id) == rooms && self.name(id) == name
            });
            let room = found.next().filter(|_| found.next().is_none());
            room.ok_or(error)
        })
    }

    /// The first exit of a shortest walk whose doors and flags allow passage now.
    fn next(
        &self,
        model: &Model,
        to: u16,
        avoid: &BTreeSet<u16>,
        blocked: &BTreeSet<(u16, String)>,
    ) -> Option<String> {
        let mem = self.vm.debug_memory();
        let usable = |e: &&Exit| {
            !blocked.contains(&(e.room.into(), e.word.clone()))
                && e.global.is_none_or(|slot| goal::global(mem, slot) != 0)
                && e.door.is_none_or(|id| match model.open[..] {
                    [mask] => objects::flag(mem, id.into(), mask.leading_zeros() as u8),
                    _ => true,
                })
        };
        // Exits computed by a routine only help when the fixed ones do not connect.
        [1, usize::MAX].into_iter().find_map(|limit| {
            let mut first = BTreeMap::from([(self.here(), None)]);
            let mut queue = VecDeque::from([self.here()]);
            while let Some(room) = queue.pop_front() {
                if room == to {
                    return first[&room].map(str::to_owned);
                }
                let exits = model.exits.iter().filter(|e| u16::from(e.room) == room);
                for e in exits.filter(usable).filter(|e| !e.computed || limit > 1) {
                    for dest in e.to.iter().map(|&id| id.into()) {
                        if avoid.contains(&dest) {
                            continue;
                        }
                        if !first.contains_key(&dest) {
                            first.insert(dest, first[&room].or(Some(e.word.as_str())));
                            queue.push_back(dest);
                        }
                    }
                }
            }
            None
        })
    }

    /// The room that holds an object now, or the room itself.
    fn place(&self, id: u16) -> Result<u16> {
        let mem = self.vm.debug_memory();
        let found = match &self.game.map {
            Some(map) => std::iter::successors(Some(id), |&id| {
                Some(objects::parent(mem, id)).filter(|&p| p != 0)
            })
            .take(self.game.objects.into())
            .find(|id| map.rooms.contains(id)),
            None => Some(objects::room(mem, id)).filter(|&r| r != 0),
        };
        found.with_context(|| format!("{} is nowhere", self.vm.get_object_name(id)))
    }
}

/// Find a walk by trying every direction on copies of the game. It holds as long as nothing
/// else is typed on the way.
fn explore(
    player: &Shared,
    context: &NativeCallContext,
    to: u16,
    avoid: &BTreeSet<u16>,
) -> Outcome<Option<Vec<String>>> {
    let (game, lose) = {
        let now = player.borrow();
        (now.game.clone(), now.rules.lose.clone())
    };
    let mut seen = avoid.clone();
    seen.insert(player.borrow().here());
    let mut queue = VecDeque::from([(player.borrow().vm.prompt(), Vec::new())]);
    let mut found = None;
    let _ = predict(player, || {
        while let Some((state, path)) = queue.pop_front() {
            for word in &game.directions {
                let mut now = player.borrow_mut();
                now.vm.resume_prompt(&state);
                now.ended = false;
                let refused = now.advance(Some(&Input::Line(word.clone()))).is_err();
                if refused && now.steps > PREDICTIONS {
                    return raise(Err(anyhow!("found no walk in {PREDICTIONS} moves")));
                }
                let room = now.here();
                if refused || now.ended || now.asks_key() || seen.contains(&room) {
                    continue;
                }
                let state = now.vm.prompt();
                drop(now);
                if let Some(lose) = &lose
                    && lose.call_within_context::<bool>(context, ())?
                {
                    continue;
                }
                seen.insert(room);
                let path: Vec<_> = path.iter().chain([word]).cloned().collect();
                if room == to {
                    found = Some(path);
                    return Ok(Dynamic::UNIT);
                }
                queue.push_back((state, path));
            }
        }
        Ok(Dynamic::UNIT)
    })?;
    Ok(found)
}

/// Walk to a room or to the room that holds an object, planning again when something else moves the
/// player and going round exits that lead nowhere.
pub(super) fn walk(
    player: &Shared,
    context: &NativeCallContext,
    to: &str,
    avoid: &Array,
) -> Outcome<()> {
    let target = raise(player.borrow_mut().spot(to))?;
    let avoid = avoid
        .iter()
        .map(|name| raise(player.borrow_mut().spot(&name.to_string())))
        .collect::<Outcome<BTreeSet<_>>>()?;
    raise(player.borrow().actor())?;
    let mut blocked = BTreeSet::new();
    let mut plan = VecDeque::new();
    loop {
        let to = player.borrow().place(target);
        let to = halt(player, to)?;
        let (room, acts) = (player.borrow().here(), player.borrow().acts);
        if room == to {
            return Ok(());
        }
        let game = player.borrow().game.clone();
        let word = if let Some(map) = &game.map {
            player.borrow().next(&map.model, to, &avoid, &blocked)
        } else {
            if plan.is_empty() {
                plan = explore(player, context, to, &avoid)?
                    .unwrap_or_default()
                    .into();
            }
            plan.pop_front()
        };
        let word = word.with_context(|| {
            let now = player.borrow();
            format!("no open way from {} to {}", now.name(room), now.name(to))
        });
        let word = halt(player, word)?;
        turn(player, context, &Input::Line(word.clone()))?;
        let now = player.borrow();
        if now.acts > acts + 1 {
            blocked.clear();
            plan.clear();
        } else if now.here() == room {
            blocked.insert((room, word));
        }
    }
}
