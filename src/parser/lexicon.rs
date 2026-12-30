//! Parser vocabulary from Infocom dictionary roles and object property vectors.
use super::{rows, word};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn byte(v: &Value) -> Option<u8> {
    v.as_u64()?.try_into().ok()
}

type Words<'a> = BTreeMap<u16, Vec<&'a str>>;

// Vocabulary properties have a common number across objects. A single
// unrelated property can happen to contain a valid address or adjective.
fn vectors<'a>(
    objects: &[Value],
    words: &Words<'a>,
    bytes: bool,
    exclude: Option<u8>,
) -> (Option<u8>, BTreeMap<usize, Vec<&'a str>>) {
    let mut groups = BTreeMap::<_, BTreeMap<_, Vec<_>>>::new();
    for (i, obj) in objects.iter().enumerate() {
        for p in rows(&obj["properties"]) {
            let id = byte(&p["id"]);
            if id.is_some() && id == exclude {
                continue;
            }
            let data = rows(&p["data"]);
            if data.is_empty() {
                continue;
            }
            let group = data
                .chunks(if bytes { 1 } else { 2 })
                .map(|chunk| {
                    let key = if bytes {
                        u16::from(byte(&chunk[0])?)
                    } else {
                        u16::from_be_bytes([byte(&chunk[0])?, byte(chunk.get(1)?)?])
                    };
                    words.get(&key)
                })
                .collect::<Option<Vec<_>>>();
            if let Some(group) = group {
                groups
                    .entry(id)
                    .or_default()
                    .entry(i)
                    .or_default()
                    .extend(group.into_iter().flatten().copied());
            }
        }
    }
    groups
        .into_iter()
        .max_by_key(|(_, g)| g.len())
        .unwrap_or_default()
}

pub(super) fn phrases(ir: &Value) -> Vec<String> {
    let mut out = BTreeSet::new();
    visit(ir, |_, phrase| {
        out.insert(phrase.to_owned());
    });
    out.into_iter().collect()
}

pub(super) fn visit(ir: &Value, mut emit: impl FnMut(Option<u16>, &str)) {
    let mut nouns = Words::new();
    let mut modifiers = Words::new();
    let mut codes = Words::new();
    for w in rows(&ir["dictionary"]) {
        let data = &w["data"];
        let (Some(text), Some(flags)) = (word(w), byte(&data[0])) else {
            continue;
        };
        if !text.chars().any(char::is_alphanumeric) {
            continue;
        }
        let addr = w["address"].as_u64().and_then(|n| u16::try_from(n).ok());
        if flags & 128 != 0 {
            emit(None, text);
            if let Some(addr) = addr {
                nouns.entry(addr).or_default().push(text);
            }
        }
        if flags & 32 != 0 {
            if let Some(addr) = addr {
                modifiers.entry(addr).or_default().push(text);
            }
            // Old parsers encode adjective numbers in the first or second role slot.
            if let Some(code @ 1..) = byte(&data[if flags & 3 == 2 { 1 } else { 2 }]) {
                codes.entry(code.into()).or_default().push(text);
            }
        }
    }
    let objects = rows(&ir["objects"]);
    let (prop, names) = vectors(objects, &nouns, false, None);
    let (_, mut adjectives) = vectors(objects, &modifiers, false, prop);
    if !codes.is_empty() {
        let (_, old) = vectors(objects, &codes, true, prop);
        if old.len() > adjectives.len() {
            adjectives = old;
        }
    }
    for (i, words) in names {
        let id = objects[i]["id"]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .filter(|&n| n != 0);
        for noun in &words {
            emit(id, noun);
        }
        for adj in adjectives.get(&i).into_iter().flatten() {
            for noun in &words {
                if adj != noun {
                    emit(id, &format!("{adj} {noun}"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn adjective_roles_and_synonyms_disambiguate_shared_nouns() {
        let ir = json!({"dictionary":[
            {"address":257,"text":"box","data":[128,1,0]},
            {"address":258,"text":"case","data":[128,1,0]},
            {"address":259,"text":"red","data":[34,9,0]},
            {"address":260,"text":"gold","data":[160,1,11]},
            {"address":261,"text":"ghost","data":[128,1,0]},
            {"text":"bad.word","data":[128]}, {"text":"two words","data":[128]},
            {"text":"look","data":[65,1,0]}
        ],"objects":[
            {"properties":[{"id":18,"data":[1,1,1,2]},{"id":16,"data":[9]},{"id":5,"data":[11]}]},
            {"properties":[{"id":18,"data":[1,1]},{"id":16,"data":[11]}]}
        ]});
        assert_eq!(
            phrases(&ir),
            [
                "box", "case", "ghost", "gold", "gold box", "red box", "red case"
            ]
        );
    }

    #[test]
    fn later_parser_uses_dictionary_addresses_for_modifiers() {
        let ir = json!({"dictionary":[
            {"address":32769,"text":"key","data":[128,0]},
            {"address":32770,"text":"brass","data":[32,0]},
            {"address":32771,"text":"spare","data":[34,4,0]}
        ],"objects":[
            {"properties":[{"id":44,"data":[128,1]},{"id":43,"data":[128,2]}]},
            {"properties":[{"id":44,"data":[128,1,0]},{"id":43,"data":[128,2]}]}
        ]});
        assert_eq!(phrases(&ir), ["brass key", "key"]);
    }
}
