//! Disjunctive masked writes guarded by facts at the preceding prompt.
use super::{Outcome, Rule, State, Vm};
use crate::{Goal, advance, advance_output, entry};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
struct Fact {
    object: u8,
    field: usize,
    mask: u8,
    after: u8,
}

impl Fact {
    fn valid(&self, count: usize) -> bool {
        self.object != 0
            && usize::from(self.object) <= count
            && match self.field {
                0..=3 => self.mask != 0 && self.after & !self.mask == 0,
                4 => self.mask == u8::MAX && usize::from(self.after) <= count,
                _ => false,
            }
    }

    fn holds(&self, state: &State) -> bool {
        state.memory[entry(&state.memory, self.object) + self.field] & self.mask == self.after
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub(super) struct Alternative {
    #[serde(flatten)]
    effect: Fact,
    guards: Vec<Fact>,
}

impl Alternative {
    pub(super) fn valid(&self, count: usize) -> bool {
        self.effect.valid(count) && self.guards.iter().all(|g| g.valid(count))
    }

    pub(super) fn produces(&self, actor: u8, room: u8) -> bool {
        self.effect.field == 4 && self.effect.object == actor && self.effect.after == room
    }

    pub(super) fn enabled(&self, state: &State) -> bool {
        !self.effect.holds(state) && self.guards.iter().all(|g| g.holds(state))
    }
}

// Delay goal recognition until a matching alternative has a next prompt witness.
pub(super) fn probe(vm: &mut Vm, state: &State, rule: &Rule, goal: &Goal) -> Result<Outcome> {
    vm.resume_prompt(state);
    vm.handle_input(rule.cmd.clone());
    let prompt = Goal::Pc(usize::MAX);
    let stop = if matches!(goal, Goal::Pc(_)) {
        goal
    } else {
        &prompt
    };
    let (mut out, text) = advance_output(vm, stop, false)?;
    let pc_hit = out == Outcome::Hit;
    if pc_hit {
        out = advance(vm, &prompt, false)?;
    }
    let Outcome::Next(next) = &out else {
        return Ok(Outcome::End);
    };
    if rule.changes.iter().any(|e| e.value(next) != e.after)
        || !rule
            .outcomes
            .iter()
            .any(|alt| alt.enabled(state) && alt.effect.holds(next))
    {
        return Ok(Outcome::End);
    }
    if pc_hit
        || matches!(goal,Goal::Text(s) if text.contains(s))
        || matches!(goal,Goal::Room(name) if vm.get_current_room().1 == *name)
    {
        return Ok(Outcome::Hit);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::oracle::{Mode, refine, report};
    use anyhow::Result;
    use serde_json::{Value, json};

    fn model(story: &[u8], goal: &str, cmd: &str, alternatives: Value) -> Value {
        json!({"story": refine::identity(story), "seed": 1,"goal":goal,
            "rules":[{"id":0,"cmd":cmd,"requires":[],"locations":[],"changes":[],
                "duration":1,"goal":true,"outcomes":alternatives}]})
    }

    #[test]
    fn parent_root_needs_the_same_alternative() -> Result<()> {
        let story = std::fs::read("target/suspended.z3")?;
        let guard = json!({"object":146,"field":4,"mask":255,"after":151});
        let arrival = json!({"object":146,"field":4,"mask":255,"after":157,"guards":[guard]});
        let mut request = model(&story, "another goal", "poet,w", json!([arrival]));
        let solve = |m: &Value| {
            report(
                &story,
                "in=Poet:Weather Monitors",
                &m.to_string(),
                1,
                Mode::Regress,
            )
        };
        assert_eq!(solve(&request)?["commands"], json!(["poet,w"]));

        // The first guard fails at entry. The second effect fails on arrival.
        let options = &mut request["rules"][0]["outcomes"];
        options[0]["guards"][0]["after"] = json!(157);
        options
            .as_array_mut()
            .unwrap()
            .push(json!({"object":146,"field":4,"mask":255,"after":152,"guards":[]}));
        assert_eq!(solve(&request).unwrap_err().to_string(), "no schedule");

        // Neither a false guard nor an already satisfied write spends a trial.
        request["trial_limit"] = json!(0);
        request["rules"][0]["outcomes"][1]["after"] = json!(151);
        assert_eq!(solve(&request).unwrap_err().to_string(), "no schedule");
        Ok(())
    }

    #[test]
    fn text_hit_requires_a_changed_flag() -> Result<()> {
        let story = std::fs::read("target/zork1.z3")?;
        let goal = "reveals a leaflet";
        let flag = json!({"object":230,"field":1,"mask":16,"after":16,"guards":[
            {"object":230,"field":1,"mask":16,"after":0}
        ]});
        let mut request = model(&story, goal, "open mailbox", json!([flag]));
        let solve = |m: &Value| report(&story, goal, &m.to_string(), 1, Mode::Regress);
        assert_eq!(solve(&request)?["trials"], 1);
        request["rules"][0]["changes"] =
            json!([{"object":44,"field":4,"mask":255,"before":64,"after":137}]);
        assert_eq!(solve(&request).unwrap_err().to_string(), "no schedule");
        request["rules"][0]["changes"] = json!([]);
        request["rules"][0]["outcomes"][0]["object"] = json!(76);
        assert_eq!(solve(&request).unwrap_err().to_string(), "no schedule");

        for (key, value) in [
            ("object", 0),
            ("object", 251),
            ("field", 5),
            ("mask", 0),
            ("mask", 8),
            ("field", 4),
        ] {
            let mut bad = flag.clone();
            bad[key] = json!(value);
            request["rules"][0]["outcomes"] = json!([bad]);
            assert_eq!(solve(&request).unwrap_err().to_string(), "invalid rule 0");
        }
        request["rules"][0]["outcomes"] = json!([flag]);
        request["rules"][0]["outcomes"][0]["guards"][0]["object"] = json!(0);
        assert_eq!(solve(&request).unwrap_err().to_string(), "invalid rule 0");
        Ok(())
    }
}
