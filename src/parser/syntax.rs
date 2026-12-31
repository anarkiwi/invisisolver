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

// Follow an actor assignment back to the input token enabling collective dispatch.
fn joint_actor(ir: &Value) -> Option<(u16, String, String)> {
    let dispatch = &ir["dispatch"];
    let candidate = rows(&dispatch["candidates"])
        .iter()
        .find(|d| d["routine"] == dispatch["perform"])?;
    let [actor] = rows(&candidate["actor"]) else {
        return None;
    };
    let literal = |v: &Value| v["small"].as_u64().or_else(|| v["large"].as_u64());
    let words = rows(&ir["dictionary"]);
    let comma = words.iter().find(|w| w["text"] == ",")?["address"].as_u64()?;
    let name = |n| word(words.iter().find(|w| w["address"] == n)?);
    let bodies = rows(&ir["routines"])
        .iter()
        .map(|r| rows(&r["instructions"]));
    for body in bodies
        .clone()
        .filter(|b| b.iter().any(|s| s["op"] == "sread"))
    {
        let separator = body.iter().find_map(|s| {
            let [_, a, b] = rows(&s["operands"]) else {
                return None;
            };
            if s["op"] != "je" {
                return None;
            }
            let (a, b) = (literal(a)?, literal(b)?);
            if a == comma {
                name(b)
            } else if b == comma {
                name(a)
            } else {
                None
            }
        });
        let Some(separator) = separator else { continue };
        for set in body
            .iter()
            .filter(|s| s["op"] == "store" && literal(&s["operands"][1]) == Some(1))
        {
            let Some(mode @ 16..=255) = literal(&set["operands"][0]) else {
                continue;
            };
            let marker = rows(&set["guards"])
                .iter()
                .filter(|g| g["when"] == true)
                .find_map(|g| {
                    let test = body
                        .iter()
                        .find(|i| i["pc"] == g["pc"] && i["op"] == "je")?;
                    rows(&test["operands"])
                        .iter()
                        .skip(1)
                        .filter_map(literal)
                        .filter_map(name)
                        .min_by_key(|w| w.len())
                });
            let Some(marker) = marker else { continue };
            for main in bodies.clone() {
                for write in main
                    .iter()
                    .filter(|s| s["op"] == "store" && literal(&s["operands"][0]) == actor.as_u64())
                {
                    if rows(&write["guards"]).iter().any(|g| {
                        g["when"] == false
                            && main.iter().any(|i| {
                                i["pc"] == g["pc"]
                                    && i["op"] == "jz"
                                    && i["operands"][0]["variable"] == mode
                            })
                    }) && let Some(id @ 1..=255) = literal(&write["operands"][1])
                    {
                        return Some((id as u16, marker.to_string(), separator.to_string()));
                    }
                }
            }
        }
    }
    None
}

#[derive(Default)]
pub(crate) struct Syntax {
    pub(crate) joint: Option<(u16, String, String)>,
    forms: BTreeMap<u16, Forms>,
    verbs: BTreeMap<String, BTreeSet<u16>>,
    objects: Names,
    directions: Names,
    movement: BTreeSet<u16>,
}

impl Syntax {
    pub(crate) fn new(ir: &Value) -> Self {
        let mut index = Self {
            joint: joint_actor(ir),
            ..Default::default()
        };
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

    fn pair(&self, prefix: &str) -> Option<u16> {
        let (id, marker, separator) = self.joint.as_ref()?;
        let mut terms = prefix.split_whitespace();
        let (tag, a, join, b) = (terms.next()?, terms.next()?, terms.next()?, terms.next()?);
        (tag == marker
            && join == separator
            && a != b
            && terms.next().is_none()
            && self
                .objects
                .ids(a)
                .any(|i| self.objects.ids(b).any(|j| i != j)))
        .then_some(*id)
    }

    pub(crate) fn intents(&self, line: &str) -> Vec<Intent> {
        let line = line.trim().to_ascii_lowercase();
        let (actors, body) = match line.split_once(',') {
            Some((who, rest)) => (
                self.objects
                    .ids(who.trim())
                    .chain(self.pair(who))
                    .map(Some)
                    .collect(),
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
    fn collective_dispatch_requires_two_distinct_names_and_the_recovered_join() {
        let index = Syntax::new(&json!({
            "dispatch":{"perform":1,"candidates":[{"routine":1,"actor":[30]}]},
            "dictionary":[
                {"address":30,"text":","},{"address":31,"text":"plus"},{"address":32,"text":"team"},
                {"address":1,"text":"eva","data":[128]}, {"address":2,"text":"tom","data":[128]},
                {"address":3,"text":"crate","data":[128]}, {"address":4,"text":"ev","data":[128]}
            ],
            "objects":[
                {"id":1,"properties":[{"id":8,"data":[0,1,0,4]}]},
                {"id":2,"properties":[{"id":8,"data":[0,2]}]},
                {"id":3,"properties":[{"id":8,"data":[0,3]}]}
            ],
            "routines":[{"instructions":[
                {"op":"sread"},{"op":"je","operands":[{},{"large":30},{"large":31}]},
                {"pc":15,"op":"je","operands":[{"variable":3},{"large":32}]},
                {"op":"store","operands":[{"small":40},{"small":1}],"guards":[{"pc":15,"when":true}]}
            ]},{"instructions":[
                {"pc":16,"op":"jz","operands":[{"variable":40}]},
                {"op":"store","operands":[{"small":30},{"small":4}],"guards":[{"pc":16,"when":false}]}
            ]}],
            "syntax":{"alternatives":[{"action":5,"arity":1,"aliases":[{"text":"lift"}],"slots":[{}]}]}
        }));
        assert_eq!(
            index.intents("team eva plus tom, lift crate"),
            [Intent {
                actor: Some(4),
                action: 5,
                direct: 3,
                indirect: 0
            }]
        );
        assert!(index.intents("team eva plus ev, lift crate").is_empty());
        assert!(index.intents("team eva or tom, lift crate").is_empty());
    }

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
