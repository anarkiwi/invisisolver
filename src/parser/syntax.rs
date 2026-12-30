//! Bidirectional indexes over recovered grammar templates and parser vocabulary.
use super::{Intent, lexicon, rows, word};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn aliases(row: &Value, all: bool) -> Vec<&str> {
    let mut names: Vec<_> = rows(&row["aliases"]).iter().filter_map(word).collect();
    if !all {
        names.sort_unstable_by_key(|s| (s.len(), *s));
        names.truncate(1);
    }
    names
}

#[derive(Default)]
pub(super) struct Forms {
    pub(super) words: BTreeSet<String>,
    pub(super) unary: BTreeSet<String>,
    pub(super) binary: BTreeSet<(String, String)>,
}
fn alternatives(ir: &Value) -> impl Iterator<Item = (&Value, &[Value])> {
    rows(&ir["syntax"]["alternatives"])
        .iter()
        .filter_map(|row| {
            let slots = rows(&row["slots"]);
            (row["arity"] == slots.len()).then_some((row, slots))
        })
}

fn prep(slot: &Value, all: bool) -> Vec<&str> {
    if slot["preposition"].is_null() {
        vec![""]
    } else {
        aliases(slot, all)
    }
}

impl Forms {
    pub(super) fn new(ir: &Value, all: bool) -> Self {
        let mut forms = Self::default();
        forms.words.extend(
            rows(&ir["dictionary"])
                .iter()
                .filter_map(word)
                .map(str::to_owned),
        );
        for (row, slots) in alternatives(ir) {
            for verb in aliases(row, all) {
                forms.words.insert(verb.to_owned());
                forms.add(verb, slots, all);
            }
        }
        forms
    }

    fn add(&mut self, verb: &str, slots: &[Value], all: bool) {
        let [first, rest @ ..] = slots else {
            self.words.insert(verb.to_owned());
            return;
        };
        for a in prep(first, all) {
            let prefix = if a.is_empty() {
                format!("{verb} ")
            } else {
                format!("{verb} {a} ")
            };
            match rest {
                [] => {
                    self.unary.insert(prefix);
                }
                [second] => {
                    for b in prep(second, all) {
                        let join = if b.is_empty() {
                            " ".into()
                        } else {
                            format!(" {b} ")
                        };
                        self.binary.insert((prefix.clone(), join));
                    }
                }
                _ => (),
            }
        }
    }
}

#[derive(Default)]
struct Names {
    names: BTreeMap<u16, BTreeSet<String>>,
    ids: BTreeMap<String, BTreeSet<u16>>,
}

impl Names {
    fn add(&mut self, id: u16, name: &str) {
        self.names.entry(id).or_default().insert(name.into());
        self.ids.entry(name.into()).or_default().insert(id);
    }

    fn names(&self, id: u16) -> impl Iterator<Item = &String> {
        self.names.get(&id).into_iter().flatten()
    }

    fn ids(&self, name: &str) -> impl Iterator<Item = u16> {
        self.ids.get(name).into_iter().flatten().copied()
    }
}

#[derive(Default)]
pub(crate) struct Syntax {
    forms: BTreeMap<u16, Forms>,
    verbs: BTreeMap<String, BTreeSet<u16>>,
    objects: Names,
    directions: Names,
    movement: BTreeSet<u16>,
}

impl Syntax {
    pub(crate) fn new(ir: &Value) -> Self {
        let mut index = Self::default();
        lexicon::visit(ir, |id, name| {
            if let Some(id) = id {
                index.objects.add(id, name)
            }
        });
        let exits = &ir["exits"];
        let readers: BTreeSet<_> = rows(&exits["readers"])
            .iter()
            .filter_map(|r| r["routine"].as_u64())
            .collect();
        let number = |v: &Value| v.as_u64().and_then(|n| u16::try_from(n).ok());
        for (row, slots) in alternatives(ir) {
            let Some(action) = number(&row["action"]) else {
                continue;
            };
            for verb in aliases(row, true) {
                index.verbs.entry(verb.into()).or_default().insert(action);
                index
                    .forms
                    .entry(action)
                    .or_default()
                    .add(verb, slots, true);
            }
            if slots.len() == 1
                && row["handler"]["address"]
                    .as_u64()
                    .is_some_and(|n| readers.contains(&n))
            {
                index.movement.insert(action);
            }
        }
        // A direction in the direct slot occupies a separate namespace from objects.
        for d in rows(&exits["directions"]) {
            let Some(id @ 1..) = number(&d["number"]) else {
                continue;
            };
            for name in rows(&d["words"]).iter().filter_map(super::token) {
                index.directions.add(id, name);
                for &action in &index.movement {
                    index.verbs.entry(name.into()).or_default().insert(action);
                    index
                        .forms
                        .entry(action)
                        .or_default()
                        .unary
                        .insert(String::new());
                }
            }
        }
        index
            .forms
            .retain(|_, f| !(f.words.is_empty() && f.unary.is_empty() && f.binary.is_empty()));
        index
    }

    fn direct(&self, action: u16) -> &Names {
        if self.movement.contains(&action) {
            &self.directions
        } else {
            &self.objects
        }
    }

    pub(crate) fn distinct(&self, id: u16) -> Option<String> {
        self.objects
            .names(id)
            .filter(|n| self.objects.ids(n).count() == 1)
            .min_by_key(|n| (n.len(), *n))
            .cloned()
    }

    pub(super) fn movement(&self, action: u16) -> bool {
        self.movement.contains(&action)
    }

    pub(super) fn supports(&self, action: u16) -> bool {
        self.forms.contains_key(&action)
    }
    pub(super) fn actions(&self) -> usize {
        self.forms.len()
    }

    /// Try both ordinary and addressed forms when the actor is known.
    pub(crate) fn candidates(&self, intent: Intent) -> Vec<String> {
        let mut out = self.render(intent);
        if intent.actor.is_some() {
            out.extend(self.render(Intent {
                actor: None,
                ..intent
            }));
            out.sort_unstable_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
        }
        out
    }

    fn render(&self, intent: Intent) -> Vec<String> {
        let Intent {
            actor,
            action,
            direct,
            indirect,
        } = intent;
        let Some(forms) = self.forms.get(&action) else {
            return vec![];
        };
        let mut out = Vec::new();
        let mut emit = |body: String| {
            if let Some(id) = actor {
                out.extend(self.objects.names(id).map(|name| format!("{name}, {body}")));
            } else {
                out.push(body);
            }
        };
        if direct == 0 && indirect == 0 {
            forms.words.iter().cloned().for_each(emit);
        } else {
            for noun in self.direct(action).names(direct) {
                if indirect == 0 {
                    for prefix in &forms.unary {
                        emit(format!("{prefix}{noun}"))
                    }
                } else {
                    for target in self.objects.names(indirect) {
                        for (prefix, join) in &forms.binary {
                            emit(format!("{prefix}{noun}{join}{target}"))
                        }
                    }
                }
            }
        }
        out.sort_unstable_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
        out.dedup();
        out
    }

    pub(crate) fn intents(&self, line: &str) -> Vec<Intent> {
        let line = line.trim().to_ascii_lowercase();
        let (actors, body) = match line.split_once(',') {
            Some((who, rest)) => (
                self.objects.ids(who.trim()).map(Some).collect(),
                rest.trim(),
            ),
            None => (vec![None], line.as_str()),
        };
        let Some(verb) = body.split_whitespace().next() else {
            return vec![];
        };
        let mut out = BTreeSet::new();
        for &action in self.verbs.get(verb).into_iter().flatten() {
            let Some(forms) = self.forms.get(&action) else {
                continue;
            };
            let mut emit = |direct, indirect| {
                out.extend(actors.iter().map(|&actor| Intent {
                    actor,
                    action,
                    direct,
                    indirect,
                }));
            };
            if forms.words.contains(body) {
                emit(0, 0)
            }
            for prefix in &forms.unary {
                if let Some(noun) = body.strip_prefix(prefix) {
                    for id in self.direct(action).ids(noun) {
                        emit(id, 0)
                    }
                }
            }
            for (prefix, join) in &forms.binary {
                let Some(args) = body.strip_prefix(prefix) else {
                    continue;
                };
                for (i, _) in args.match_indices(join) {
                    for id in self.direct(action).ids(&args[..i]) {
                        for target in self.objects.ids(&args[i + join.len()..]) {
                            emit(id, target)
                        }
                    }
                }
            }
        }
        out.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn addressed_binary_forms_preserve_ambiguity_and_slot_order() {
        let index = Syntax::new(&json!({
            "dictionary":[
                {"address":257,"text":"ada","data":[128]},
                {"address":258,"text":"box","data":[128]},
                {"address":259,"text":"red","data":[34,9,0]},
                {"address":260,"text":"key","data":[128]}
            ],
            "objects":[
                {"id":23,"properties":[{"id":18,"data":[1,1]}]},
                {"id":11,"properties":[{"id":18,"data":[1,2]},{"id":16,"data":[9]}]},
                {"id":22,"properties":[{"id":18,"data":[1,2]}]},
                {"id":13,"properties":[{"id":18,"data":[1,4]}]}
            ],
            "syntax":{"alternatives":[
                {"action":0,"arity":0,"slots":[],"aliases":[{"text":"wait"}]},
                {"action":4,"arity":2,"slots":[{},{"preposition":4,"aliases":[{"text":"in"},{"text":"into"}]}],
                    "aliases":[{"text":"put"},{"text":"put"},{"text":"place"}]},
                {"action":5,"arity":2,"slots":[{},{}],"aliases":[{"text":"give"}]},
                {"action":6,"arity":1,"slots":[{"preposition":1}],"aliases":[{"text":"at"}]}
            ]}
        }));
        assert_eq!(index.actions(), 3);
        assert_eq!(index.distinct(11).as_deref(), Some("red box"));
        assert_eq!(index.distinct(22), None);
        let place = Intent {
            actor: Some(23),
            action: 4,
            direct: 13,
            indirect: 11,
        };
        let lines = index.render(place);
        assert_eq!(lines.len(), 8);
        assert_eq!(lines[0], "ada, put key in box");
        assert_eq!(
            index.intents(&lines[0]),
            [
                place,
                Intent {
                    indirect: 22,
                    ..place
                }
            ]
        );
        assert_eq!(index.intents("Ada, place key into red box"), [place]);
        assert!(index.intents("unknown, put key in box").is_empty());
        assert!(
            index
                .render(Intent {
                    indirect: 0,
                    ..place
                })
                .is_empty()
        );
        assert_eq!(
            index.intents("give red box key"),
            [Intent {
                actor: None,
                action: 5,
                direct: 11,
                indirect: 13
            }]
        );
        let wait = Intent {
            actor: None,
            action: 0,
            direct: 0,
            indirect: 0,
        };
        assert_eq!(index.render(wait), ["wait"]);
        assert_eq!(index.intents("wait"), [wait]);
    }

    #[test]
    fn direction_codes_are_separate_from_object_ids() {
        let index = Syntax::new(&json!({
            "dictionary":[{"address":259,"text":"coin","data":[128]}],
            "objects":[{"id":7,"properties":[{"id":18,"data":[1,3]}]}],
            "syntax":{"alternatives":[
                {"action":8,"arity":1,"slots":[{}],"aliases":[{"text":"go"}],"handler":{"address":100}},
                {"action":9,"arity":1,"slots":[{}],"aliases":[{"text":"get"}],"handler":{"address":200}}
            ]},
            "exits":{"readers":[{"routine":100}],"directions":[{"number":7,"words":["north","n"]}]}
        }));
        let movement = Intent {
            actor: None,
            action: 8,
            direct: 7,
            indirect: 0,
        };
        assert_eq!(index.render(movement), ["n", "go n", "north", "go north"]);
        assert_eq!(index.intents("north"), [movement]);
        assert_eq!(index.intents("go n"), [movement]);
        assert!(index.intents("go coin").is_empty());
        assert_eq!(
            index.render(Intent {
                action: 9,
                ..movement
            }),
            ["get coin"]
        );
    }
}
