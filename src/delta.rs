//! Changes between V3 snapshots sharing the same story layout.
use crate::novelty::World;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

fn attrs(mut bits: u32) -> Vec<u32> {
    let mut ids = Vec::new();
    while bits != 0 {
        let id = bits.leading_zeros();
        ids.push(id);
        bits ^= 1 << (31 - id);
    }
    ids
}

pub fn changes(before: &[u8], after: &[u8]) -> Result<Value> {
    ensure!(
        before.first() == Some(&3)
            && before.len() == after.len()
            && after.first() == Some(&3)
            && before.get(10..16) == after.get(10..16),
        "incompatible V3 snapshots"
    );
    let left = World::read(before)?.objects.as_chunks::<9>().0;
    let right = World::read(after)?.objects.as_chunks::<9>().0;
    ensure!(left.len() == right.len(), "object count changed");
    let mut rows = Vec::new();
    for (index, (a, b)) in left.iter().zip(right).enumerate() {
        ensure!(a[7..] == b[7..], "object property pointer changed");
        let p = usize::from(u16::from_be_bytes([a[7], a[8]]));
        let mut pos = p + 1 + 2 * usize::from(*before.get(p).context("invalid property pointer")?);
        let mut props = Vec::new();
        loop {
            let h = *before.get(pos).context("missing property terminator")?;
            ensure!(h == after[pos], "property layout changed");
            if h == 0 {
                break;
            }
            pos += 1;
            let end = pos + 1 + usize::from(h >> 5);
            let old = before.get(pos..end).context("truncated property")?;
            let new = &after[pos..end];
            if old != new {
                props.push(json!({"id":h&31,"before":old,"after":new}));
            }
            pos = end;
        }
        if a == b && props.is_empty() {
            continue;
        }
        let flags = |row: &[u8; 9]| u32::from_be_bytes(row[..4].try_into().unwrap());
        let (old, new) = (flags(a), flags(b));
        let mut row = json!({"id":index+1,"set":attrs(new & !old),"cleared":attrs(old & !new),"properties":props});
        for (i, key) in ["parent", "sibling", "child"].iter().enumerate() {
            if a[i + 4] != b[i + 4] {
                row[*key] = json!([a[i + 4], b[i + 4]]);
            }
        }
        rows.push(row);
    }
    Ok(Value::Array(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Goal, Outcome, advance, machine, play};

    #[test]
    fn real_pickups() -> Result<()> {
        for (game, cmd, id, room, actor) in [
            ("zork2", "take lamp", 149, 51, 40),
            ("planetfall", "get card", 102, 240, 52),
        ] {
            let mut vm = machine(&std::fs::read(format!("target/{game}.z3"))?, 1);
            let goal = Goal::Pc(usize::MAX);
            let Outcome::Next(a) = advance(&mut vm, &goal, false)? else {
                panic!()
            };
            let Outcome::Next(b) = play(&mut vm, &a, cmd, &goal, false)? else {
                panic!()
            };
            let rows = changes(&a.memory, &b.memory)?;
            let row = |obj: i32| {
                rows.as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["id"] == obj)
                    .unwrap()
            };
            assert_eq!(row(id)["parent"], json!([room, actor]));
            assert_eq!(row(actor)["child"][1], id);
        }
        Ok(())
    }

    #[test]
    fn attributes_and_properties() -> Result<()> {
        let before = std::fs::read("target/zork2.z3")?;
        let mut after = before.clone();
        let entry = crate::entry(&before, 149);
        after[entry] ^= 0x80;
        after[entry + 3] ^= 1;
        let (prop, bytes) = crate::grammar::properties(&before, entry).next().unwrap();
        let offset = bytes.as_ptr() as usize - before.as_ptr() as usize;
        after[offset] ^= 1;
        let delta = changes(&before, &after)?;
        let row = &delta[0];
        assert_eq!(row["id"], 149);
        for (attr, index, mask) in [(0, entry, 128), (31, entry + 3, 1)] {
            let key = if before[index] & mask == 0 {
                "set"
            } else {
                "cleared"
            };
            assert!(row[key].as_array().unwrap().contains(&json!(attr)));
        }
        assert_eq!(row["properties"][0]["id"], prop);
        assert_eq!(row["properties"][0]["before"], json!(bytes));
        assert_eq!(row["properties"][0]["after"][0], bytes[0] ^ 1);
        assert!(changes(&before, &after[..entry]).is_err());
        Ok(())
    }
}
