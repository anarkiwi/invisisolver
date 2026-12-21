//! Zork I release 119 score sources in the initial story image.
use crate::{Vm, entry, grammar::properties, novelty::World, treasure::Treasures};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub const SHAFT_BONUS: u8 = 127;

pub(crate) fn prop(story: &[u8], id: u8, key: u8) -> Option<&[u8]> {
    properties(story, entry(story, id))
        .find(|(p, _)| *p == key)
        .map(|(_, v)| v)
}

pub fn sources(story: &[u8], vm: &Vm) -> Result<Value> {
    ensure!(
        story.get(2..4) == Some(&[0, 119]) && story.get(18..24) == Some(b"880429"),
        "unsupported score layout"
    );
    let model = Treasures::parse(story, vm)?;
    let count = World::read(story)?.objects.len() / 9;
    let name = |id: u8| vm.get_object_name(id.into());
    let points = |id, key| -> usize {
        prop(story, id, key).map_or(0, |bytes| {
            bytes.iter().fold(0, |n, b| n * 256 + usize::from(*b))
        })
    };
    let mut rooms = Vec::new();
    let mut treasures = Vec::new();
    let mut lit_room = None;
    let (mut collect, mut deposit, mut visit) = (0, 0, 0);
    let globals = u16::from_be_bytes([story[12], story[13]]) as usize;
    let global = usize::from(SHAFT_BONUS);
    let addr = globals + global * 2;
    let bonus = u16::from_be_bytes([story[addr], story[addr + 1]]) as usize;
    for id in 1..=count as u8 {
        let value = points(id, 13);
        if value == 0 {
            if name(id) == "Drafty Room" {
                lit_room = Some(json!({"id":id,"name":name(id),"global":global,"points":bonus}));
            }
            continue;
        }
        let case = points(id, 12);
        if case == 0 {
            rooms.push(json!({"id":id,"name":name(id),"visit":value}));
            visit += value;
            continue;
        }
        collect += value;
        deposit += case;
        let mut item = json!({"id":id,"name":name(id),"collect":value,"deposit":case});
        if let Some(&broken) = model
            .items
            .iter()
            .find(|&&other| points(other, 13) == 0 && prop(story, id, 18) == prop(story, other, 18))
        {
            item["broken"] = json!({"id":broken,"name":name(broken),"deposit":points(broken,12)});
        }
        treasures.push(item);
    }
    let lit_room = lit_room.context("missing shaft room")?;
    Ok(
        json!({"total":collect+deposit+visit+bonus,"collect":collect,"deposit":deposit,"visit":visit,"case":model.case,"treasures":treasures,"rooms":rooms,"lit_room":lit_room}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_score() -> Result<()> {
        let mut story = std::fs::read("target/zork1.z3")?;
        let vm = crate::machine(&story, 1);
        let report = sources(&story, &vm)?;
        assert_eq!(report["total"], 350);
        assert_eq!(report["collect"], 143);
        assert_eq!(report["deposit"], 129);
        assert_eq!(report["visit"], 65);
        assert_eq!(report["lit_room"]["points"], 13);
        assert_eq!(report["rooms"].as_array().unwrap().len(), 4);
        let items = report["treasures"].as_array().unwrap();
        assert_eq!(items.len(), 19);
        let broken = items
            .iter()
            .filter_map(|item| item.get("broken"))
            .collect::<Vec<_>>();
        assert_eq!(broken.len(), 2);
        assert!(
            broken
                .iter()
                .any(|item| item["name"] == "broken clockwork canary" && item["deposit"] == 1)
        );
        story[3] = 0;
        assert!(sources(&story, &vm).is_err());
        Ok(())
    }
}
