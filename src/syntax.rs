//! V3 ZIL VERBS, ACTIONS and PREACTIONS tables.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

type Names<'a> = BTreeMap<u8, Vec<&'a str>>;

fn word(s: &[u8], i: usize) -> usize {
    u16::from_be_bytes([s[i], s[i + 1]]) as usize
}

pub(crate) struct Tables<'a> {
    pub(crate) verbs: Names<'a>,
    pub(crate) preps: Names<'a>,
    pub(crate) directions: Names<'a>,
    pub(crate) rows: Vec<(u8, [u8; 8])>,
    pub(crate) actions: Vec<usize>,
    pub(crate) before: Vec<usize>,
    /// Address of ACTIONS, followed directly by PREACTIONS.
    pub(crate) at: usize,
}

// Compact ZIL packs the arity and first preposition into the leading byte.
fn compact_row(data: &[u8]) -> Result<([u8; 8], usize)> {
    let first = *data.first().context("missing compact syntax")?;
    let arity = first >> 6;
    let len = *[2, 4, 7].get(arity as usize).context("invalid arity")?;
    ensure!(data.len() >= len, "truncated compact syntax");
    let prep = |byte: u8| match byte & 0x3f {
        0 => 0,
        id => id | 0xc0,
    };
    let mut row = [arity, prep(first), 0, 0, 0, 0, 0, data[1]];
    if arity > 0 {
        row[3] = data[2];
        row[5] = data[3];
    }
    if arity == 2 {
        row[2] = prep(data[4]);
        row[4] = data[5];
        row[6] = data[6];
    }
    Ok((row, len))
}

/// The shortest word for each direction, in any story version.
pub(crate) fn directions(s: &[u8], entries: &HashMap<String, usize>) -> Vec<String> {
    let flags = if s[0] == 3 { 4 } else { 6 };
    let mut names = BTreeMap::<u8, &String>::new();
    for (name, &at) in entries.iter().filter(|(_, at)| s[**at + flags] & 16 != 0) {
        let id = s[at + flags + 1 + usize::from(s[at + flags] & 3 != 3)];
        let best = names.entry(id).or_insert(name);
        if (name.len(), name) < (best.len(), *best) {
            *best = name;
        }
    }
    names.into_values().rev().cloned().collect()
}

fn syntax_rows(
    s: &[u8],
    base: usize,
    actions: usize,
    trailing: bool,
    verbs: &Names,
) -> Result<Vec<(u8, [u8; 8])>> {
    // A synonym can rebind a verb without removing its dispatch slot.
    let first = word(s, base);
    let table_end = if trailing { actions } else { first };
    ensure!(
        table_end <= actions && table_end > base && (table_end - base).is_multiple_of(2),
        "invalid VERBS extent"
    );
    let slots = (table_end - base) / 2;
    ensure!(
        slots <= 256 && verbs.keys().all(|&id| usize::from(255 - id) < slots),
        "invalid verb slot"
    );
    let limit = if trailing { word(s, 4) } else { actions };
    ensure!(limit <= s.len(), "invalid syntax extent");
    let mut rows = Vec::new();
    let mut compact = None;
    for slot in 0..slots {
        let list = word(s, base + 2 * slot);
        let last = slot + 1 == slots;
        let next = if last {
            limit
        } else {
            word(s, base + 2 * slot + 2)
        };
        ensure!(list < next && next <= limit, "invalid syntax pointer");
        let count = s[list] as usize;
        let mut data = &s[list + 1..next];
        // Even the longest compact form occupies fewer bytes than a fixed row.
        let packed = *compact.get_or_insert(data.len() < count * 8);
        let verb = 255 - slot as u8;
        for _ in 0..count {
            let (row, len) = if packed {
                compact_row(data)?
            } else {
                (*data.first_chunk::<8>().context("truncated syntax")?, 8)
            };
            ensure!(row[0] <= 2, "invalid arity");
            rows.push((verb, row));
            data = &data[len..];
        }
        ensure!(
            (trailing && last) || data.is_empty() || (!packed && data == [0]),
            "invalid syntax record length"
        );
    }
    Ok(rows)
}

pub(crate) fn parse<'a>(s: &[u8], entries: &'a HashMap<String, usize>) -> Result<Tables<'a>> {
    ensure!(s.len() >= 64 && s[0] == 3, "expected V3");
    let d = word(s, 8);
    ensure!(
        d < s.len() && s.get(d + 1 + s[d] as usize) == Some(&7),
        "expected seven-byte ZIL vocabulary"
    );
    let mut verbs = Names::new();
    let mut preps = Names::new();
    let mut directions = Names::new();
    for (name, &at) in entries {
        let flags = s[at + 4];
        for (mask, part, map) in [
            (64, 1, &mut verbs),
            (8, 0, &mut preps),
            (16, 3, &mut directions),
        ] {
            if flags & mask != 0 {
                let id = s[at + 5 + usize::from(flags & 3 != part)];
                map.entry(id).or_default().push(name);
            }
        }
    }
    for names in verbs
        .values_mut()
        .chain(preps.values_mut())
        .chain(directions.values_mut())
    {
        names.sort_by_key(|n| (n.len(), *n));
    }
    let static_start = word(s, 14);
    let g = word(s, 12);
    ensure!(
        g + 480 <= s.len() && static_start < s.len(),
        "invalid globals"
    );
    let (base, actions, pre, trailing) = (g..g + 476)
        .step_by(2)
        .find_map(|i| {
            let a = word(s, i);
            let p = word(s, i + 2);
            let base = word(s, i + 4);
            let trailing = base > static_start
                && base + 2 * verbs.len() == a
                && a < p
                && p + (p - a) <= s.len()
                && word(s, base) == p + (p - a);
            ((base == static_start || trailing) && base < a && a < p && p <= s.len())
                .then_some((base, a, p, trailing))
        })
        .context("missing ZIL dispatch globals")?;
    ensure!(
        !verbs.is_empty() && base + 2 * verbs.len() <= actions,
        "invalid VERBS"
    );
    let mut rows = syntax_rows(s, base, actions, trailing, &verbs)?;
    let n = 1 + rows
        .iter()
        .map(|(_, row)| row[7] as usize)
        .max()
        .context("empty syntax")?;
    ensure!(
        actions + 2 * n == pre && pre + 2 * n <= s.len(),
        "invalid ACTIONS length"
    );
    rows.retain(|(id, _)| verbs.contains_key(id));
    let routines = |start| -> Result<Vec<usize>> {
        (start..start + 2 * n)
            .step_by(2)
            .map(|i| {
                let pc = 2 * word(s, i);
                ensure!(
                    (start == pre && pc == 0) || (pc >= word(s, 4) && pc < s.len() && s[pc] <= 15),
                    "invalid routine address"
                );
                Ok(pc)
            })
            .collect()
    };
    Ok(Tables {
        verbs,
        preps,
        directions,
        rows,
        actions: routines(actions)?,
        before: routines(pre)?,
        at: actions,
    })
}

impl Tables<'_> {
    pub fn template(&self, verb: u8, row: &[u8; 8]) -> Option<String> {
        let mut words = vec![self.verbs[&verb][0]];
        for i in 0..2 {
            if row[1 + i] != 0 {
                words.push(self.preps.get(&row[1 + i])?[0]);
            }
            if i < usize::from(row[0]) {
                words.push(["<direct>", "<indirect>"][i]);
            }
        }
        Some(words.join(" "))
    }
}

pub fn report(t: &Tables<'_>, dictionary_entries: usize) -> Value {
    let mut groups = BTreeMap::<(u8, u8), Vec<Value>>::new();
    for &(verb, row) in &t.rows {
        groups
            .entry((row[7], row[0]))
            .or_default()
            .push(json!({"template":t.template(verb,&row),"verb":verb,"syntax":row}));
    }
    let forms=groups.into_iter().map(|((action,arity),templates)|{
        let id=action as usize;
        json!({"action":action,"arity":arity,"routine":t.actions[id],"preaction":t.before[id],"templates":templates})
    }).collect::<Vec<_>>();
    json!({"dictionary_entries":dictionary_entries,"verbs":t.verbs,"prepositions":t.preps,"directions":t.directions,"syntax_rows":t.rows.len(),"action_count":t.actions.len(),"form_count":forms.len(),"forms":forms})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_records_and_rebound_verb() {
        let mut s = [0u8; 608];
        s[0] = 3;
        let mut put = |at: usize, value: u16| s[at..at + 2].copy_from_slice(&value.to_be_bytes());
        for (at, value) in [
            (4, 590),
            (8, 64),
            (12, 80),
            (14, 560),
            (80, 582),
            (82, 586),
            (84, 560),
            (560, 566),
            (562, 569),
            (564, 574),
            (582, 295),
            (584, 296),
        ] {
            put(at, value);
        }
        s[65] = 7;
        s[104..106].copy_from_slice(&[65, 255]);
        s[111..113].copy_from_slice(&[65, 253]);
        s[566..582].copy_from_slice(&[1, 0, 0, 1, 0x40, 1, 12, 16, 1, 0x81, 1, 2, 3, 63, 4, 5]);
        let dict = HashMap::from([("look".into(), 100), ("put".into(), 107)]);
        let tables = parse(&s, &dict).unwrap();
        assert_eq!(tables.actions, [590, 592]);
        assert_eq!(
            tables.rows,
            [(255, [0; 8]), (253, [2, 193, 255, 2, 4, 3, 5, 1])]
        );
        assert_eq!(
            compact_row(&s[570..574]).unwrap().0,
            [1, 0, 0, 12, 0, 16, 0, 1]
        );
        for (at, bad) in [(112, 252), (565, 61), (570, 0xc0), (575, 0x40)] {
            let mut invalid = s;
            invalid[at] = bad;
            assert!(parse(&invalid, &dict).is_err());
        }
    }

    #[test]
    fn padded_list_at_odd_address() {
        let mut s = [0u8; 13];
        s[2] = 3;
        s[3] = 1;
        let verbs = Names::from([(255, vec!["look"])]);
        assert_eq!(
            syntax_rows(&s, 1, s.len(), false, &verbs).unwrap(),
            [(255, [0; 8])]
        );
        s[12] = 1;
        assert!(syntax_rows(&s, 1, s.len(), false, &verbs).is_err());
    }

    #[test]
    fn packed_and_aligned_syntax() {
        for (name, count, rows, n) in [
            ("zork1", 135, 267, 148),
            ("suspended", 104, 236, 119),
            ("planetfall", 104, 252, 138),
            ("zork2", 135, 269, 148),
            ("zork3", 135, 267, 148),
        ] {
            let s = std::fs::read(format!("target/{name}.z3")).unwrap();
            let vm = crate::machine(&s, 1);
            let t = parse(&s, vm.entries()).unwrap();
            let r = report(&t, vm.entries().len());
            assert_eq!(r["verbs"].as_object().unwrap().len(), count);
            assert_eq!(r["syntax_rows"], rows);
            assert_eq!(r["action_count"], n);
            assert!(r["form_count"].as_u64().unwrap() < rows);
            let pcs = t.actions;
            assert_eq!(pcs.len() as u64, n);
            assert!(r["forms"].as_array().unwrap().iter().any(|f| {
                f["templates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["template"] == "get <direct>")
            }));
            let mut invalid = s.clone();
            let base = word(&s, 14);
            invalid[base] = 0;
            assert!(parse(&invalid, vm.entries()).is_err());
        }
    }
}
