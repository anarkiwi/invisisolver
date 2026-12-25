//! Behavior of the dependency tools on whole stories.
use super::{calls::*, why::Goal, *};

fn load(name: &str) -> (Vm, Vec<u8>) {
    let story = fs::read(format!("target/{name}.z3")).unwrap();
    (machine(&story, 1), story)
}

fn handlers(vm: &Vm, story: &[u8]) -> BTreeSet<usize> {
    let t = syntax::parse(story, vm.entries()).unwrap();
    let all = t.actions.into_iter().chain(t.before);
    all.filter(|&r| r != 0).collect()
}

fn world(name: &str) -> Value {
    let (vm, story) = load(name);
    let tables = syntax::parse(&story, vm.entries()).ok();
    let layout = Layout::new(&vm, &story, tables.as_ref());
    let (functions, opaque, calls) = close(&vm, &story, &layout, handlers(&vm, &story)).unwrap();
    assert!(opaque.is_empty());
    Resolver::new(&functions, &layout, &calls).stable(|r| {
        world::World {
            functions: &functions,
            resolver: r,
            tables: tables.as_ref(),
            roles: &world::Roles::new(&functions, r),
        }
        .report(&vm, &story)
    })
}

fn words(value: &Value) -> Vec<&str> {
    value["words"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

#[test]
fn timer_operations() {
    let w = world("planetfall");
    let clock = &w["timers"][0];
    assert_eq!(
        (&clock["routine"], &clock["pc"]),
        (&json!(23662), &json!(23722))
    );
    let rows = clock["callbacks"]["28164"].as_array().unwrap();
    let at = |pc: usize, column: u16| {
        let found = rows.iter().find(|o| o["pc"] == pc && o["column"] == column);
        words(&found.unwrap()["value"])
    };
    // Queued with a countdown that never expires, enabled, then disabled.
    assert_eq!(at(22142, 1), ["65535"]);
    assert_eq!(at(22151, 0), ["1"]);
    assert_eq!(at(28256, 0), ["0"]);
}

#[test]
fn rooms_and_vocabulary() {
    let w = world("zork1");
    let exits = w["map"]["rooms"]["75"].as_array().unwrap();
    let down = exits.iter().find(|e| e["directions"][0] == "d").unwrap();
    assert_eq!(down["routine"]["routine"], 44546);
    assert_eq!(down["returns"], json!({"rooms":[33],"open":false}));
    let roles = &w["roles"];
    assert_eq!(roles["direct"], json!([72]));
    assert_eq!(roles["actor"], json!([130]));
    let sources = w["actors"]["130"]["sources"].as_array().unwrap();
    assert!(sources.iter().any(|s| s["flags"] == json!([30])));
    let lamp = w["vocabulary"]["objects"]
        .as_object()
        .unwrap()
        .values()
        .find(|o| o["name"] == "brass lantern")
        .unwrap();
    let has = |key: &str, word: &str| lamp[key].as_array().unwrap().contains(&json!(word));
    assert!(has("nouns", "lamp") && lamp["adjectives"] == json!([["brass"]]));
    let open = &w["flags"]["attribute:11:direct"];
    assert!(open["set"].is_array() && open["cleared"].is_array());
    assert!(w["vocabulary"]["compared"]["all"].is_array());
}

#[test]
fn table_actors() {
    let w = world("suspended");
    let slot = &w["roles"]["actor"][0];
    let sources = &w["actors"][slot.to_string()]["sources"];
    let orders = sources
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["pc"] == 25091);
    let condition = orders.unwrap()["condition"].to_string();
    assert_eq!(w["nodes"][&condition]["all"].as_array().unwrap().len(), 2);
}

#[test]
fn observed_calls_are_predicted() -> Result<()> {
    let (vm, story) = load("zork1");
    let known = call_targets(&vm, &story, handlers(&vm, &story))?;
    let commands = ["open mailbox", "take leaflet", "north"].map(String::from);
    let trace = trace::collect(&story, 1, &commands)?;
    for (pc, targets) in &trace.calls {
        assert!(known[pc].is_superset(targets), "call at {pc}");
    }
    let graph = super::calls::Calls::default();
    let mut checks = json!({"mismatches":[]});
    graph.check(&trace.calls, &mut checks);
    assert_eq!(checks["calls"], 0);
    assert!(!checks["mismatches"].as_array().unwrap().is_empty());
    Ok(())
}

#[test]
fn false_writes_are_reported() -> Result<()> {
    let (vm, story) = load("zork1");
    let layout = Layout::new(&vm, &story, None);
    let (functions, _, calls) = close(&vm, &story, &layout, BTreeSet::from([44588]))?;
    let writes = |pc, word| BTreeMap::from([(pc, BTreeSet::from([word]))]);
    let mut resolver = Resolver::new(&functions, &layout, &calls);
    let mut check = |w| resolver.stable(|r| r.check(&w));
    assert_eq!(check(writes(44788, 1)), ([1, 0], vec![]));
    assert_eq!(check(writes(44788, 2)).1[0]["unpredicted_value"], 2);
    assert!(check(writes(1, 2)).1[0]["unlifted_write"].is_array());
    Ok(())
}

#[test]
fn goals() -> Result<()> {
    let (vm, _) = load("zork1");
    let parse = |text: &str| Goal::parse(text, &vm, 250);
    assert_eq!(parse("room=Cellar")?, parse("global:0=33")?);
    assert_ne!(parse("global:0=33")?, parse("global:0!=33")?);
    for text in [
        "room",
        "room=Nowhere",
        "room=251",
        "attribute:0:1=1",
        "global:240=1",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
    Ok(())
}
