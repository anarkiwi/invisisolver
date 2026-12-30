//! Bind recovered action numbers to parser vocabulary and object names.
use crate::vm::Vm;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn number(v: &Value) -> Option<u16> {
    v.as_u64()?.try_into().ok()
}
fn word(v: &Value) -> Option<&str> {
    v.as_str()
        .filter(|s| !s.is_empty() && !s.contains(char::is_whitespace) && !s.contains([',', '.']))
}
fn aliases(v: &Value) -> impl Iterator<Item = &str> {
    rows(&v["aliases"]).iter().filter_map(|a| word(&a["text"]))
}

#[derive(Default)]
pub(super) struct Grammar {
    forms: HashMap<(u16, usize), Vec<Vec<String>>>,
    names: HashMap<u16, Vec<String>>,
    directions: HashMap<u16, String>,
}

impl Grammar {
    pub(super) fn new(ir: &Value, vm: &Vm) -> Self {
        Self::compile(ir, |id| vm.name(id))
    }

    fn compile(ir: &Value, name: impl Fn(u16) -> String) -> Self {
        let mut grammar = Self::default();
        for d in rows(&ir["exits"]["directions"]) {
            if let (Some(n), Some(s)) = (
                number(&d["number"]),
                rows(&d["words"])
                    .iter()
                    .filter_map(word)
                    .min_by_key(|w| (w.len(), *w)),
            ) {
                grammar.directions.insert(n, s.into());
            }
        }
        for row in rows(&ir["syntax"]["alternatives"]) {
            let slots = rows(&row["slots"]);
            let Some(action) = number(&row["action"]) else {
                continue;
            };
            if row["arity"] != slots.len() || slots.len() > 2 {
                continue;
            }
            let mut forms: Vec<_> = aliases(row).map(|s| vec![s.to_owned()]).collect();
            for slot in slots {
                if slot["preposition"].is_null() {
                    for form in &mut forms {
                        form.push(String::new())
                    }
                } else {
                    forms = forms
                        .into_iter()
                        .flat_map(|form| {
                            aliases(slot).map(move |p| {
                                let mut next = form.clone();
                                next.push(p.to_owned());
                                next
                            })
                        })
                        .collect();
                }
            }
            grammar
                .forms
                .entry((action, slots.len()))
                .or_default()
                .extend(forms);
        }
        for forms in grammar.forms.values_mut() {
            forms.sort_by_key(|f| {
                (
                    f.iter().skip(1).filter(|p| !p.is_empty()).count(),
                    f.iter().map(String::len).sum::<usize>(),
                )
            });
            let mut seen = BTreeSet::new();
            forms.retain(|f| seen.insert(f.clone()));
        }
        let mut nouns = HashMap::new();
        let mut adjectives = HashMap::<u16, Vec<&str>>::new();
        for w in rows(&ir["dictionary"]) {
            let (Some(addr), Some(text)) = (number(&w["address"]), word(&w["text"])) else {
                continue;
            };
            let data = &w["data"];
            let flags = number(&data[0]);
            if flags.is_none_or(|v| v & 128 != 0) {
                nouns.insert(addr, text);
            }
            // The low two bits select the first role in an old-parser word.
            if let Some(bits) = flags
                && bits & 32 != 0
                && let Some(code) = number(&data[if bits & 3 == 2 { 1 } else { 2 }])
            {
                adjectives.entry(code).or_default().push(text);
            }
        }
        let mut objects = vec![];
        let mut counts = HashMap::<&str, usize>::new();
        for obj in rows(&ir["objects"]) {
            let Some(id @ 1..) = number(&obj["id"]) else {
                continue;
            };
            let label = obj["name"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| name(id))
                .to_lowercase();
            let mut words = vec![];
            let mut modifiers = vec![];
            for prop in rows(&obj["properties"]) {
                let data = rows(&prop["data"]);
                let (pairs, tail) = data.as_chunks::<2>();
                if tail.is_empty()
                    && let Some(group) = pairs
                        .iter()
                        .map(|[hi, lo]| {
                            let addr = u16::from_be_bytes([
                                number(hi)?.try_into().ok()?,
                                number(lo)?.try_into().ok()?,
                            ]);
                            nouns.get(&addr).copied()
                        })
                        .collect::<Option<Vec<_>>>()
                {
                    words.extend(group);
                } else if let Some(group) = data
                    .iter()
                    .map(|n| adjectives.get(&number(n)?))
                    .collect::<Option<Vec<_>>>()
                {
                    modifiers.extend(group.into_iter().flatten().copied());
                }
            }
            if words.is_empty() {
                words.extend(
                    nouns
                        .values()
                        .copied()
                        .filter(|&w| label.split_whitespace().any(|s| s.starts_with(w))),
                );
                words.sort_unstable();
            }
            let mut seen = BTreeSet::new();
            words.retain(|w| seen.insert(*w));
            for &w in &words {
                *counts.entry(w).or_default() += 1;
            }
            objects.push((id, label, words, modifiers));
        }
        for (id, label, mut words, modifiers) in objects {
            let parts: Vec<_> = label.split_whitespace().collect();
            let position = |w: &str| parts.iter().position(|s| s.starts_with(w));
            words.sort_by_key(|w| (position(w).is_none(), counts[w]));
            let mut phrases = vec![];
            for noun in words {
                if counts[noun] == 1 {
                    phrases.push(noun.to_owned());
                }
                if let Some(i) =
                    position(noun).or_else(|| (counts[noun] > 1).then_some(parts.len()))
                {
                    for part in &parts[..i] {
                        if let Some(adj) = modifiers
                            .iter()
                            .filter(|&&w| part.starts_with(w))
                            .max_by_key(|w| w.len())
                        {
                            phrases.push(format!("{adj} {noun}"));
                        }
                    }
                }
                if counts[noun] > 1 {
                    phrases.push(noun.to_owned());
                }
            }
            grammar.names.insert(id, phrases);
        }
        grammar
    }

    pub(super) fn direction(&self, number: u16) -> Option<String> {
        self.directions.get(&number).cloned()
    }

    pub(super) fn commands(&self, action: u16, args: &[u16]) -> Vec<String> {
        let Some(forms) = self.forms.get(&(action, args.len())) else {
            return vec![];
        };
        let Some(names) = args
            .iter()
            .map(|id| self.names.get(id).filter(|v| !v.is_empty()))
            .collect::<Option<Vec<_>>>()
        else {
            return vec![];
        };
        let mut out = vec![];
        for (i, form) in forms.iter().enumerate() {
            let mut variants = vec![form[0].clone()];
            for (p, words) in form[1..].iter().zip(&names) {
                let words = if i == 0 { &words[..] } else { &words[..1] };
                variants = variants
                    .into_iter()
                    .flat_map(|prefix| {
                        words.iter().map(move |w| {
                            if p.is_empty() {
                                format!("{prefix} {w}")
                            } else {
                                format!("{prefix} {p} {w}")
                            }
                        })
                    })
                    .collect();
            }
            out.extend(variants);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn grammar() -> Grammar {
        let ir = json!({
            "dictionary":[
                {"address":256,"text":"rod","data":[128,1,0]},
                {"address":257,"text":"pole","data":[128,1,0]},
                {"address":258,"text":"blue","data":[34,9,0]},
                {"address":259,"text":"red","data":[160,1,10]},
                {"address":260,"text":"basket","data":[128,1,0]},
                {"address":261,"text":"marker","data":[128,1,0]},
                {"address":262,"text":"blink","data":[65,4,0]}
            ],
            "objects":[
                {"id":1,"name":"blue rod","properties":[{"data":[1,1,1,0]},{"data":[9]}]},
                {"id":2,"name":"red rod","properties":[{"data":[1,0]},{"data":[10]}]},
                {"id":3,"name":"blue basket","properties":[{"data":[1,4]},{"data":[9]}]},
                {"id":4,"properties":[{"data":[1,6]}]}
            ],
            "syntax":{"alternatives":[
                {"action":1,"arity":0,"slots":[],"aliases":[{"text":"blink"},{"text":"b"}]},
                {"action":2,"arity":1,"slots":[{"preposition":4,"aliases":[{"text":"at"}]}],"aliases":[{"text":"l"}]},
                {"action":2,"arity":1,"slots":[{}],"aliases":[{"text":"inspect"},{"text":"scan"},{"text":"scan"}]},
                {"action":3,"arity":2,"slots":[{},{"preposition":5,"aliases":[{"text":"into"},{"text":"in"}]}],"aliases":[{"text":"place"}]},
                {"action":4,"arity":1,"slots":[{"preposition":3}],"aliases":[{"text":"pick"}]}
            ]},
            "exits":{"directions":[{"number":8,"words":["down","d",""]}]}
        });
        Grammar::compile(&ir, |_| "marker".into())
    }

    #[test]
    fn selects_dictionary_roles_and_distinguishes_siblings() {
        let g = grammar();
        assert_eq!(
            g.commands(2, &[1]),
            [
                "scan blue rod",
                "scan rod",
                "scan pole",
                "inspect blue rod",
                "l at blue rod"
            ]
        );
        assert_eq!(g.commands(2, &[2])[0], "scan red rod");
        assert_eq!(g.commands(2, &[3])[0], "scan basket");
        assert_eq!(g.commands(2, &[4])[0], "scan marker");
        assert_eq!(
            g.commands(3, &[2, 3]),
            [
                "place red rod in basket",
                "place red rod in blue basket",
                "place rod in basket",
                "place rod in blue basket",
                "place red rod into basket"
            ]
        );
    }

    #[test]
    fn label_can_be_just_an_adjective() {
        let ir = json!({
            "dictionary":[{"address":1,"text":"blue","data":[34,9,0]},
                {"address":2,"text":"key","data":[128,1,0]}],
            "objects":[{"id":1,"name":"BLUE","properties":[{"data":[0,2]},{"data":[9]}]},
                {"id":2,"name":"RED","properties":[{"data":[0,2]}]}],
            "syntax":{"alternatives":[{"action":1,"arity":1,"aliases":[{"text":"push"}],"slots":[{}]}]}
        });
        let g = Grammar::compile(&ir, |_| String::new());
        assert_eq!(g.commands(1, &[1]), ["push blue key", "push key"]);
    }

    #[test]
    fn respects_arity_and_missing_bindings() {
        let g = grammar();
        assert_eq!(g.direction(8).as_deref(), Some("d"));
        assert!(g.direction(9).is_none());
        assert_eq!(g.commands(1, &[]), ["b", "blink"]);
        assert!(g.commands(1, &[2]).is_empty());
        assert!(g.commands(3, &[2, 0]).is_empty());
        assert!(g.commands(4, &[2]).is_empty());
    }
}
