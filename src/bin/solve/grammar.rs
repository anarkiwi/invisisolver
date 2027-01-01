//! Ground recovered grammar slots using dictionary references on live objects.
use super::*;
use serde::Deserialize;
use std::path::Path;
#[derive(Deserialize)]
struct Ir {
    story: Identity,
    dictionary: Vec<Word>,
    #[serde(default)]
    syntax: Option<Syntax>,
    #[serde(default)]
    exits: Option<Exits>,
}
#[derive(Deserialize)]
struct Identity {
    sha256: String,
}
#[derive(Deserialize)]
struct Word {
    address: u32,
    text: String,
}
#[derive(Deserialize)]
struct Exits {
    directions: Vec<Direction>,
    exits: Vec<Exit>,
}
#[derive(Deserialize)]
struct Direction {
    number: u16,
    words: Vec<String>,
}
#[derive(Deserialize)]
struct Condition {
    object: u16,
}
#[derive(Deserialize)]
struct Exit {
    attribute: Option<Condition>,
    global: Option<u8>,
    object: u16,
    direction: u16,
}
#[derive(Deserialize)]
struct Syntax {
    alternatives: Vec<Verb>,
}
#[derive(Deserialize)]
struct Verb {
    aliases: Vec<Word>,
    slots: Vec<Slot>,
}
#[derive(Deserialize)]
struct Slot {
    aliases: Vec<Word>,
    find: Option<u16>,
}
pub(super) struct Grammar {
    pub(super) sha256: String,
    pub(super) globals: BTreeSet<u8>,
    fixed: BTreeSet<String>,
    pub(super) directions: BTreeMap<u16, BTreeSet<String>>,
    nearby: BTreeMap<u16, BTreeSet<u16>>,
    verbs: Vec<Verb>,
    names: BTreeMap<u16, String>,
}
impl Grammar {
    pub(super) fn read(story: &Story, path: &Path) -> Result<Self> {
        let ir: Ir = serde_json::from_slice(&fs::read(path)?)?;
        if story.sha256() != ir.story.sha256 {
            return Err("story hash mismatch".into());
        }
        let words: BTreeMap<_, _> = ir
            .dictionary
            .into_iter()
            .map(|w| (w.address, w.text))
            .collect();
        let mut directions = BTreeMap::<u16, BTreeSet<_>>::new();
        let mut globals = BTreeSet::new();
        let mut nearby = BTreeMap::<u16, BTreeSet<u16>>::new();
        if let Some(exits) = ir.exits {
            for e in exits.exits {
                globals.extend(e.global);
                if let Some(a) = e.attribute {
                    nearby.entry(e.object).or_default().insert(a.object);
                }
                if let Some(word) = exits
                    .directions
                    .iter()
                    .find(|d| d.number == e.direction)
                    .and_then(|d| d.words.first())
                {
                    directions.entry(e.object).or_default().insert(word.clone());
                }
            }
        }
        let objects = story.objects()?;
        let mut frequency = BTreeMap::<&str, usize>::new();
        let mut candidates = BTreeMap::new();
        for obj in &objects {
            let mut terms = vec![];
            for field in &obj.properties {
                let addresses = field.data.as_chunks::<2>().0;
                if !field.data.len().is_multiple_of(2)
                    || !addresses
                        .iter()
                        .all(|&w| words.contains_key(&u32::from(u16::from_be_bytes(w))))
                {
                    continue;
                }
                for &addr in addresses {
                    let name = &words[&u32::from(u16::from_be_bytes(addr))];
                    *frequency.entry(name).or_default() += 1;
                    terms.push(name);
                }
            }
            candidates.insert(obj.id, terms);
        }
        let mut names = BTreeMap::new();
        for obj in objects {
            let title = obj.name.to_lowercase();
            if let Some(&name) = candidates[&obj.id].iter().min_by_key(|w| {
                (
                    frequency[w.as_str()],
                    !title.split_whitespace().any(|t| t.starts_with(w.as_str())),
                )
            }) {
                names.insert(obj.id, name.clone());
            }
        }
        let mut fixed = BTreeSet::new();
        let mut verbs = Vec::new();
        for v in ir.syntax.into_iter().flat_map(|s| s.alternatives) {
            if v.slots.is_empty() {
                if let Some(w) = v.aliases.first() {
                    fixed.insert(w.text.clone());
                }
            } else {
                verbs.push(v);
            }
        }
        if fixed.is_empty() && verbs.is_empty() {
            fixed.extend(words.into_values());
        }
        Ok(Self {
            sha256: ir.story.sha256,
            globals,
            fixed,
            directions,
            nearby,
            verbs,
            names,
        })
    }
    pub(super) fn requirements(&self, m: &Machine) -> BTreeSet<(u16, u16)> {
        let visible = self.scope(m);
        let mut pairs = BTreeSet::new();
        for verb in &self.verbs {
            let [first, second] = verb.slots.as_slice() else {
                continue;
            };
            let (Some(left), Some(right)) = (first.find, second.find) else {
                continue;
            };
            let matches = |attribute| {
                visible.iter().copied().filter(move |&id| {
                    self.names.contains_key(&id) && m.objects().attribute(id, attribute)
                })
            };
            for id in matches(left) {
                pairs.extend(
                    matches(right)
                        .filter(|&other| other != id)
                        .map(|other| (id, other)),
                );
            }
        }
        pairs
    }
    fn scope(&self, m: &Machine) -> BTreeSet<u16> {
        let room = m.global(16);
        let objects = m.objects();
        let mut visible = BTreeSet::from([room]);
        let mut frontier = vec![room];
        while let Some(parent) = frontier.pop() {
            let mut child = objects.child(parent);
            while child != 0 && visible.insert(child) {
                frontier.push(child);
                child = objects.sibling(child);
            }
        }
        if let Some(ids) = self.nearby.get(&room) {
            visible.extend(ids);
        }
        visible
    }
    pub(super) fn commands(&self, m: &Machine) -> BTreeSet<String> {
        let room = m.global(16);
        let mut lines = self.fixed.clone();
        if let Some(dirs) = self.directions.get(&room) {
            lines.extend(dirs.iter().cloned());
        }
        let objects = m.objects();
        let visible = self.scope(m);
        for verb in &self.verbs {
            let Some(word) = verb.aliases.first() else {
                continue;
            };
            let mut phrases = vec![word.text.clone()];
            for slot in &verb.slots {
                let mut next = vec![];
                for &id in &visible {
                    if let Some(name) = self.names.get(&id)
                        && slot.find.is_none_or(|a| objects.attribute(id, a))
                    {
                        for phrase in &phrases {
                            let mut line = phrase.clone();
                            if let Some(prep) = slot.aliases.first() {
                                line.push(' ');
                                line.push_str(&prep.text);
                            }
                            line.push(' ');
                            line.push_str(name);
                            next.push(line);
                        }
                    }
                }
                phrases = next;
            }
            lines.extend(phrases);
        }
        lines
    }
}
