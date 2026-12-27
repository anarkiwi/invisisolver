//! The shortest walk to a place, found by trying directions.
use super::{Input, Outcome, Player, Shared, halt, predict, raise, react, turn};
use crate::objects;
use anyhow::{Context, Result, anyhow};
use rhai::{Array, Dynamic, NativeCallContext};
use std::collections::{BTreeSet, VecDeque};

impl Player {
    /// Find where to walk. A room comes before scenery with the same name.
    fn spot(&mut self, name: &str) -> Result<u16> {
        self.id(name).or_else(|error| {
            let mem = self.vm.memory();
            let rooms = objects::parent(mem, self.here());
            let mut found = (1..=self.game.objects()).filter(|&id| {
                rooms != 0 && objects::parent(mem, id) == rooms && self.name(id) == name
            });
            let room = found.next().filter(|_| found.next().is_none());
            room.ok_or(error)
        })
    }

    /// The room that holds an object now, or the room itself.
    fn place(&self, id: u16) -> Result<u16> {
        let mem = self.vm.memory();
        let found = Some(objects::room(mem, id)).filter(|&r| r != 0);
        found.with_context(|| format!("{} is nowhere", self.vm.name(id)))
    }
}

/// Find a walk by trying every direction on copies of the game, where handlers react as they
/// would in play. It holds as long as nothing else is typed on the way.
fn explore(
    player: &Shared,
    context: &NativeCallContext,
    to: u16,
    avoid: &BTreeSet<u16>,
) -> Outcome<Option<Vec<String>>> {
    let game = player.borrow().game.clone();
    let mut seen = avoid.clone();
    seen.insert(player.borrow().here());
    let mut queue = VecDeque::from([(player.borrow_mut().vm.state(), Vec::new())]);
    let mut found = None;
    let _ = predict(player, || {
        while let Some((state, path)) = queue.pop_front() {
            for word in &game.directions {
                {
                    let mut now = player.borrow_mut();
                    now.vm.restore(&state);
                    now.ended = false;
                }
                let refused = react(player, context, &Input::Line(word.clone())).is_err();
                let mut now = player.borrow_mut();
                if std::mem::take(&mut now.stuck) && now.steps > now.limit {
                    return raise(Err(anyhow!("found no walk in {} moves", now.limit)));
                }
                let room = now.here();
                if refused || now.ended || now.asks_key() || seen.contains(&room) {
                    continue;
                }
                let state = now.vm.state();
                drop(now);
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
    raise(player.borrow().placed())?;
    let mut plan = VecDeque::new();
    loop {
        let to = player.borrow().place(target);
        let to = halt(player, to)?;
        let room = player.borrow().here();
        if room == to {
            return Ok(());
        }
        if plan.is_empty() {
            plan = explore(player, context, to, &avoid)?
                .unwrap_or_default()
                .into();
        }
        let word = plan.pop_front();
        let word = word.with_context(|| {
            let now = player.borrow();
            format!("no open way from {} to {}", now.name(room), now.name(to))
        });
        let word = halt(player, word)?;
        let acts = player.borrow().acts;
        turn(player, context, &Input::Line(word))?;
        let now = player.borrow();
        if now.acts > acts + 1 || now.here() == room {
            plan.clear();
        }
    }
}
