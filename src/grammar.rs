//! Infocom V3 ZIL dictionary and packed SYNTAX records.
use anyhow::{Context, Result, ensure};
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

pub struct Grammar {
    directions: BTreeMap<u8, String>,
    pub on_mask: u32,
    forms: Vec<Form>,
    nouns: Vec<Vec<String>>,
    objects: usize,
}

fn remember(map: &mut BTreeMap<u8, String>, code: u8, name: &str) {
    if map
        .get(&code)
        .is_none_or(|old| (name.len(), name) < (old.len(), old.as_str()))
    {
        map.insert(code, name.into());
    }
}

impl Grammar {
    pub fn parse(s: &[u8], entries: &HashMap<String, usize>) -> Result<Self> {
        ensure!(s.len() >= 64 && s[0] == 3, "expected V3");
        let d = word(s, 8);
        ensure!(
            s.get(d + 1 + s[d] as usize) == Some(&7),
            "expected seven-byte ZIL vocabulary"
        );
        let (mut turn, mut off) = (None, None);
        let mut verbs = BTreeMap::new();
        let mut prep = BTreeMap::new();
        let mut directions = BTreeMap::new();
        let mut words = HashMap::new();
        for (name, &at) in entries {
            let flags = s[at + 4];
            let code = |part| s[at + 5 + usize::from(flags & 3 != part)];
            if flags & 64 != 0 {
                if name == "turn" {
                    turn = Some(code(1));
                }
                remember(&mut verbs, code(1), name);
            }
            if flags & 16 != 0 {
                remember(&mut directions, code(3), name);
            }
            if flags & 8 != 0 {
                if name == "off" {
                    off = Some(code(0));
                }
                remember(&mut prep, code(0), name);
            }
            if flags & 128 != 0 {
                words.insert(at, name);
            }
        }
        let count = verbs.len();
        ensure!(
            count > 0 && verbs.keys().rev().copied().eq((0..=255).rev().take(count)),
            "noncontiguous ZIL verbs"
        );
        // VERBS[255-id] points into consecutive count-prefixed lists.
        let base = (word(s, 14)..s.len().min(65536).saturating_sub(2 * count))
            .find(|&base| {
                let mut list = base + 2 * count;
                for pos in (base..list).step_by(2) {
                    if word(s, pos) != list || list >= s.len() || s[list] == 0 {
                        return false;
                    }
                    list += 1 + 8 * s[list] as usize;
                }
                list <= s.len()
            })
            .context("missing packed ZIL syntax table")?;
        let mut on_mask = 0;
        let mut forms = Vec::new();
        for (id, name) in verbs {
            let list = word(s, base + 2 * (255 - id) as usize);
            for j in 0..s[list] as usize {
                let start = list + 1 + 8 * j;
                let row: [u8; 8] = s[start..start + 8].try_into()?;
                ensure!(row[0] <= 2, "unsupported ZIL syntax");
                let prefix = |id| -> Result<String> {
                    if id == 0 {
                        Ok(String::new())
                    } else {
                        Ok(format!(
                            " {}",
                            prep.get(&id).context("missing preposition")?
                        ))
                    }
                };
                if Some(id) == turn
                    && Some(row[1]) == off
                    && row[0] == 1
                    && (1..32).contains(&row[3])
                {
                    on_mask = 1u32 << (31 - row[3]);
                }
                forms.push(Form {
                    verb: name.clone() + &prefix(row[1])?,
                    second: prefix(row[2])?,
                    row,
                });
            }
        }
        let objects = word(s, 10) + 62;
        let end = word(s, objects + 7);
        ensure!(
            end > objects && end <= s.len() && (end - objects).is_multiple_of(9),
            "invalid V3 object table"
        );
        let mut nouns = vec![Vec::new()];
        for entry in (objects..end).step_by(9) {
            let noun = properties(s, entry)
                .filter(|(id, _)| *id == 18)
                .flat_map(|(_, data)| data.as_chunks::<2>().0.iter())
                .filter_map(|w| words.get(&word(w, 0)).map(|s| (*s).clone()))
                .collect();
            nouns.push(noun);
        }
        Ok(Self {
            directions,
            on_mask,
            forms,
            nouns,
            objects,
        })
    }

    pub fn directions(&self) -> impl Iterator<Item = &String> {
        self.directions.values()
    }

    pub fn actions(&self, mem: &[u8]) -> Vec<String> {
        let room = word(mem, word(mem, 12));
        let entry = |id: usize| self.objects + 9 * (id - 1);
        let mut actions = Vec::new();
        let mut local = &[][..];
        for (id, value) in properties(mem, entry(room)) {
            if id == 5 {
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
                    scope.push((noun, flags));
                    break;
                }
                if parent == 0 {
                    break;
                }
                parent = mem[entry(parent) + 4] as usize;
            }
        }
        let mut counts = HashMap::new();
        for (names, _) in &scope {
            for name in *names {
                *counts.entry(name).or_insert(0usize) += 1;
            }
        }
        let scope = scope
            .into_iter()
            .map(|(names, flags)| {
                let name = names
                    .iter()
                    .find(|name| counts[name] == 1)
                    .unwrap_or(&names[0]);
                (name, flags)
            })
            .collect::<Vec<_>>();
        let mut preferred = std::collections::HashSet::new();
        for Form { verb, second, row } in &self.forms {
            if row[0] == 0 {
                actions.push(verb.clone());
                continue;
            }
            for &(noun, flags) in &scope {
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
                for &(other, bits) in &scope {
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
    fn recover_forms_and_update_scope() {
        let story = std::fs::read("target/zork1.z3").unwrap();
        let mut vm = crate::machine(&story, 1);
        let grammar = Grammar::parse(&story, vm.entries()).unwrap();
        vm.step();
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
            vm.step();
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
