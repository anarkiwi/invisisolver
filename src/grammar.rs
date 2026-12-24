//! Infocom V3 ZIL dictionary and packed SYNTAX records.
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, HashMap};

fn word(mem: &[u8], at: usize) -> usize {
    u16::from_be_bytes([mem[at], mem[at + 1]]) as usize
}

pub(crate) fn properties(mem: &[u8], entry: usize) -> impl Iterator<Item = (u8, &[u8])> {
    let p = word(mem, entry + 7);
    let mut data = &mem[p + 1 + 2 * mem[p] as usize..];
    std::iter::from_fn(move || {
        let (&header, rest) = data.split_first()?;
        if header == 0 {
            return None;
        }
        let (value, next) = rest.split_at_checked(1 + (header >> 5) as usize)?;
        data = next;
        Some((header & 31, value))
    })
}

struct Form {
    verb: String,
    second: String,
    row: [u8; 8],
}

struct Referent<'a> {
    name: &'a str,
    id: u8,
    parent: u8,
    flags: u32,
}

pub struct Grammar {
    pub weapon_mask: u32,
    pub actor_mask: u32,
    container_mask: u32,
    take_mask: u32,
    light_mask: u32,
    climb_mask: u32,
    tool_mask: u32,
    directions: BTreeMap<u8, String>,
    pub on_mask: u32,
    forms: Vec<Form>,
    pub(crate) nouns: Vec<Vec<String>>,
    objects: usize,
    locals: Option<u8>,
}

/// A synonym list must cover every object with a candidate vocabulary field.
fn synonym_field(candidates: u32, owners: &[u32]) -> Result<u8> {
    let common = owners
        .iter()
        .filter(|&&mask| mask & candidates != 0)
        .fold(candidates, |mask, fields| mask & fields);
    ensure!(common.is_power_of_two(), "ambiguous ZIL noun property");
    Ok(common.trailing_zeros() as u8)
}

impl Grammar {
    pub fn parse(s: &[u8], entries: &HashMap<String, usize>) -> Result<Self> {
        let t = crate::syntax::parse(s, entries)?;
        let directions: BTreeMap<u8, String> = t
            .directions
            .into_iter()
            .map(|(code, names)| (code, names[0].to_owned()))
            .collect();
        let words = entries
            .iter()
            .map(|(name, &at)| (at, name))
            .collect::<HashMap<_, _>>();
        let mut on_mask = 0;
        let mut forms = Vec::new();
        let prefix = |id| {
            if id == 0 {
                Some(String::new())
            } else {
                t.preps.get(&id).map(|names| format!(" {}", names[0]))
            }
        };
        let mut rows = t.rows;
        rows.sort_by_key(|&(id, _)| id);
        for (id, row) in rows {
            let (Some(first), Some(second)) = (prefix(row[1]), prefix(row[2])) else {
                continue;
            };
            if t.verbs[&id].contains(&"turn")
                && t.preps
                    .get(&row[1])
                    .is_some_and(|names| names.contains(&"off"))
                && row[0] == 1
                && (1..32).contains(&row[3])
            {
                on_mask = 1u32 << (31 - row[3]);
            }
            forms.push(Form {
                verb: t.verbs[&id][0].to_owned() + &first,
                second,
                row,
            });
        }
        let objects = word(s, 10) + 62;
        let end = word(s, objects + 7);
        ensure!(
            end > objects && end <= s.len() && (end - objects).is_multiple_of(9),
            "invalid V3 object table"
        );
        let mut noun_fields = 0u32;
        let mut owners = Vec::with_capacity((end - objects) / 9);
        let mut invalid = 0u32;
        let mut local_fields = u32::MAX;
        for entry in (objects..end).step_by(9) {
            let mut fields = 0u32;
            for (p, data) in properties(s, entry) {
                let (pairs, tail) = data.as_chunks::<2>();
                if tail.is_empty() && pairs.iter().all(|v| words.contains_key(&word(v, 0))) {
                    fields |= 1 << p;
                    if pairs.iter().any(|v| s[word(v, 0) + 4] & 128 != 0) {
                        noun_fields |= 1 << p;
                    }
                } else {
                    invalid |= 1 << p;
                }
                if directions.contains_key(&p)
                    && let [_, door, _, _, _] = data
                {
                    let mut possible = 0u32;
                    for (q, items) in properties(s, entry) {
                        if !directions.contains_key(&q) && items.contains(door) {
                            possible |= 1 << q;
                        }
                    }
                    local_fields &= possible;
                }
            }
            owners.push(fields);
        }
        let synonyms = synonym_field(noun_fields & !invalid, &owners)?;
        let locals = local_fields
            .is_power_of_two()
            .then(|| local_fields.trailing_zeros() as u8);
        let mut nouns = vec![Vec::new()];
        for entry in (objects..end).step_by(9) {
            let noun = properties(s, entry)
                .filter(|(id, _)| *id == synonyms)
                .flat_map(|(_, data)| data.as_chunks::<2>().0.iter())
                .filter(|w| s[word(*w, 0) + 4] & 128 != 0)
                .filter_map(|w| words.get(&word(w, 0)).map(|s| (*s).clone()))
                .collect();
            nouns.push(noun);
        }
        let hint = |verb: &str, arity: u8, slot: usize| {
            forms
                .iter()
                .find(|f| f.verb == verb && f.row[0] == arity)
                .map(|f| f.row[3 + slot])
                .filter(|attr| (1..32).contains(attr))
                .map_or(0, |attr| 1u32 << (31 - attr))
        };
        Ok(Self {
            weapon_mask: hint("hit", 2, 1),
            actor_mask: hint("hit", 2, 0),
            container_mask: hint("fill", 1, 0),
            take_mask: hint("get", 1, 0),
            light_mask: hint("light", 1, 0),
            climb_mask: hint("sit", 1, 0),
            tool_mask: hint("unlock", 2, 1),
            directions,
            on_mask,
            forms,
            nouns,
            objects,
            locals,
        })
    }

    pub(crate) fn direction(&self, id: u8) -> Option<&String> {
        self.directions.get(&id)
    }

    pub fn directions(&self) -> impl Iterator<Item = &String> {
        self.directions.values()
    }

    fn scope(&self, mem: &[u8]) -> (Vec<String>, Vec<Referent<'_>>) {
        let room = word(mem, word(mem, 12));
        let entry = |id: usize| self.objects + 9 * (id - 1);
        let mut actions = Vec::new();
        let mut local = &[][..];
        for (id, value) in properties(mem, entry(room)) {
            if Some(id) == self.locals {
                local = value;
            }
            if let Some(dir) = self.directions.get(&id) {
                actions.push(dir.clone());
            }
        }
        let mut scope = Vec::new();
        for (id, noun) in self.nouns.iter().enumerate().skip(1) {
            if noun.is_empty() {
                continue;
            }
            let mut parent = mem[entry(id) + 4] as usize;
            for _ in 0..self.nouns.len() {
                if parent == room || local.contains(&(id as u8)) {
                    let offset = entry(id);
                    let flags = u32::from_be_bytes(mem[offset..offset + 4].try_into().unwrap());
                    scope.push((noun, flags, id as u8, mem[offset + 4]));
                    break;
                }
                if parent == 0 {
                    break;
                }
                parent = mem[entry(parent) + 4] as usize;
            }
        }
        let mut counts = HashMap::new();
        for (names, ..) in &scope {
            for name in *names {
                *counts.entry(name).or_insert(0usize) += 1;
            }
        }
        let scope = scope
            .into_iter()
            .map(|(names, flags, id, parent)| {
                let name = names
                    .iter()
                    .find(|name| counts[name] == 1)
                    .unwrap_or(&names[0]);
                Referent {
                    name,
                    flags,
                    id,
                    parent,
                }
            })
            .collect::<Vec<_>>();
        (actions, scope)
    }

    pub(crate) fn noun(&self, mem: &[u8], id: u8) -> Option<&str> {
        self.scope(mem)
            .1
            .into_iter()
            .find(|o| o.id == id)
            .map(|o| o.name)
    }

    pub fn expedition(&self, mem: &[u8], player: u8) -> Vec<String> {
        let (mut actions, scope) = self.scope(mem);
        let held: Vec<_> = scope.iter().filter(|o| o.parent == player).collect();
        for o in scope.iter().filter(|o| o.id != player) {
            let noun = o.name;
            let has = |mask| o.flags & mask != 0;
            if o.parent == player {
                actions.push(format!("drop {noun}"));
                actions.push(format!("wave {noun}"));
            } else {
                if has(self.take_mask) {
                    actions.push(format!("get {noun}"));
                }
                actions.push(format!("move {noun}"));
                actions.push(format!("push {noun}"));
                actions.push(format!("enter {noun}"));
            }
            if has(self.light_mask) && !has(self.on_mask) {
                actions.push(format!("light {noun}"));
            }
            if has(self.climb_mask) {
                actions.push(format!("climb {noun}"));
            }
            if has(self.actor_mask) {
                for tool in &held {
                    if tool.flags & self.weapon_mask != 0 {
                        actions.push(format!("attack {noun} with {}", tool.name));
                    }
                    actions.push(format!("give {} to {noun}", tool.name));
                }
            } else {
                actions.push(format!("open {noun}"));
                for tool in held.iter().filter(|h| h.id != o.id) {
                    if has(self.container_mask) {
                        actions.push(format!("put {} in {noun}", tool.name));
                    }
                    if tool.flags & self.tool_mask != 0 {
                        actions.push(format!("unlock {noun} with {}", tool.name));
                        actions.push(format!("turn {noun} with {}", tool.name));
                    }
                }
            }
        }
        actions.sort_unstable_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
        actions.dedup();
        actions
    }

    pub fn guarded(&self, mem: &[u8], rules: &crate::victory::Bindings, actions: &mut Vec<String>) {
        let (_, scope) = self.scope(mem);
        for o in &scope {
            let Some(ids) = rules.get(&o.id) else {
                continue;
            };
            for Form { verb, second, row } in &self.forms {
                if !ids.iter().any(|(action, _)| *action == row[7]) {
                    continue;
                }
                match row[0] {
                    1 => actions.push(format!("{verb} {}", o.name)),
                    2 => {
                        for other in &scope {
                            if ids.iter().any(|(action, ids)| {
                                *action == row[7] && (ids.is_empty() || ids.contains(&other.id))
                            }) && o.id != other.id
                                && (row[4] == 0
                                    || (row[4] < 32 && other.flags & (1 << (31 - row[4])) != 0))
                            {
                                actions.push(format!("{verb} {}{second} {}", o.name, other.name));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn actions(&self, mem: &[u8]) -> Vec<String> {
        let (mut actions, scope) = self.scope(mem);
        let mut preferred = std::collections::HashSet::new();
        for Form { verb, second, row } in &self.forms {
            if row[0] == 0 {
                actions.push(verb.clone());
                continue;
            }
            for &Referent {
                name: noun, flags, ..
            } in &scope
            {
                if row[0] == 1 {
                    let cmd = format!("{verb} {noun}");
                    if (1..32).contains(&row[3]) && flags & (1 << (31 - row[3])) != 0 {
                        preferred.insert(cmd.clone());
                    }
                    actions.push(cmd);
                    continue;
                }
                // Restrict binary combinations using the parser's GWIM attributes.
                let fits = |attr: u8, flags: u32| {
                    attr == 0 || (attr < 32 && flags & (1 << (31 - attr)) != 0)
                };
                if !fits(row[3], flags) {
                    continue;
                }
                for &Referent {
                    name: other,
                    flags: bits,
                    ..
                } in &scope
                {
                    if noun != other && fits(row[4], bits) {
                        actions.push(format!("{verb} {noun}{second} {other}"));
                    }
                }
            }
        }
        actions.retain(|s| !s.starts_with('#'));
        actions.sort_unstable_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
        actions.dedup();
        actions.sort_by_cached_key(|cmd| (cmd.len(), !preferred.contains(cmd), cmd.find(' ')));
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synonym_coverage() {
        let fields = (1 << 4) | (1 << 9);
        assert_eq!(synonym_field(fields, &[0, fields, 1 << 9]).unwrap(), 9);
        assert!(synonym_field(fields, &[fields, fields]).is_err());
        assert!(synonym_field(fields, &[1 << 4, 1 << 9]).is_err());
    }

    #[test]
    fn mixed_vocabulary() {
        let mut story = std::fs::read("target/zork1.z3").unwrap();
        let vm = crate::machine(&story, 1);
        let entries = vm.entries();
        story[entries["mailbo"] + 4] &= !128;
        let grammar = Grammar::parse(&story, entries).unwrap();
        let names = grammar.nouns.iter().flatten();
        assert!(names.clone().any(|s| s == "window"));
        assert!(!names.clone().any(|s| s == "mailbo"));
    }

    #[test]
    fn scoped_expedition() {
        let story = std::fs::read("target/zork1.z3").unwrap();
        let mut vm = crate::machine(&story, 1);
        let g = Grammar::parse(&story, vm.entries()).unwrap();
        vm.step().unwrap();
        let player = vm.find_yourself().unwrap() as u8;
        for command in [
            "n",
            "n",
            "u",
            "get egg",
            "d",
            "s",
            "e",
            "open window",
            "w",
            "w",
            "open case",
            "put egg in case",
            "move rug",
            "get sword",
            "light lamp",
            "open trapdo",
            "d",
            "n",
            "attack troll with sword",
        ] {
            let actions = g.expedition(&vm.prompt().memory, player);
            assert!(!actions.iter().any(|s| s == "attack troll with lamp"));
            if command == "get sword" {
                assert!(
                    !actions
                        .iter()
                        .any(|s| s == "drop sword" || s == "put sword in case")
                );
            }
            if command == "light lamp" {
                assert!(actions.iter().any(|s| s == "drop sword"));
            }
            assert!(
                actions.iter().any(|s| s == command),
                "missing {command} in {actions:?}"
            );
            vm.handle_input(command.into());
            vm.step().unwrap();
        }
    }

    #[test]
    fn recover_forms_and_update_scope() {
        let story = std::fs::read("target/zork1.z3").unwrap();
        let mut vm = crate::machine(&story, 1);
        let grammar = Grammar::parse(&story, vm.entries()).unwrap();
        vm.step().unwrap();
        let start = grammar.actions(&vm.prompt().memory);
        assert!(start.iter().any(|cmd| cmd == "open mailbo"));
        assert!(!start.iter().any(|cmd| cmd == "open window"));
        for command in ["n", "e"] {
            assert!(
                grammar
                    .actions(&vm.prompt().memory)
                    .iter()
                    .any(|cmd| cmd == command)
            );
            vm.handle_input(command.into());
            vm.step().unwrap();
        }
        let actions = grammar.actions(&vm.prompt().memory);
        assert!(actions.iter().any(|cmd| cmd == "open window"));
        assert!(
            actions
                .iter()
                .any(|cmd| cmd.starts_with("put ") && cmd.contains(" in "))
        );
        assert_eq!(
            actions
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            actions.len()
        );
        assert_ne!(grammar.on_mask, 0);
        assert!(!actions.iter().any(|s| s.starts_with('#')));
        let mut broken = story.clone();
        let base = word(&story, 14);
        broken[base] = 0;
        assert!(Grammar::parse(&broken, vm.entries()).is_err());
    }
}
