//! Recover countdown scans and resolve their indirect calls from live records.
use super::{Code, Leaf, Value, aliases, guards, literal, rows};
use crate::{goal, objects};
use std::collections::{HashMap, HashSet};

pub(crate) struct Timer {
    pub command: String,
    costs: Costs,
    base: u8,
    starts: Vec<u8>,
    extent: usize,
    stride: usize,
    enabled: usize,
    delay: usize,
    threshold: Option<i16>,
    callback: usize,
    effects: HashMap<Leaf, HashSet<u16>>,
}

fn origin<'a>(body: &'a [Value], operand: &Value) -> Option<&'a Value> {
    let [source] = rows(operand) else { return None };
    let pc = source["result"].as_u64()?;
    body.iter().find(|i| i["pc"] == pc)
}

fn slot(operand: &Value) -> Option<u8> {
    u8::try_from(operand["variable"].as_u64()?)
        .ok()?
        .checked_sub(16)
}

fn field(load: &Value, cursor: &Value) -> Option<usize> {
    (load["op"] == "loadw" && load["operands"][0] == *cursor).then_some(())?;
    Some(usize::from(u16::try_from(literal(&load["operands"][1])?).ok()?) * 2)
}

fn fixed_cost(body: &[Value], clock: u8) -> Option<usize> {
    let mut writes = body
        .iter()
        .flat_map(|i| rows(&i["effects"]).iter().map(move |e| (i, e)))
        .filter(|(_, e)| {
            e["kind"] == "variable" && literal(&e["variable"]) == Some(u64::from(clock) + 16)
        });
    let (site, effect) = writes.next()?;
    if !rows(&site["guards"]).is_empty() || writes.next().is_some() {
        return None;
    }
    let amount = i16::try_from(literal(&effect["value"])?).ok()?;
    Some(amount as usize)
}

type Costs = [HashMap<String, usize>; 2];

fn actions(code: &Code, clock: u8) -> Option<(String, Costs)> {
    let mut costs: [HashMap<&str, Option<usize>>; 2] = Default::default();
    let mut advances = vec![];
    for row in rows(&code.ir["syntax"]["alternatives"]) {
        let Some(arity @ 0..=1) = row["arity"].as_u64() else {
            continue;
        };
        let body = row["handler"]["address"]
            .as_u64()
            .and_then(|id| code.bodies.get(&id));
        let amount = body.and_then(|b| fixed_cost(b, clock));
        for alias in aliases(row) {
            costs[arity as usize]
                .entry(alias)
                .and_modify(|old| {
                    if *old != amount {
                        *old = None;
                    }
                })
                .or_insert(amount);
        }
        if arity == 0
            && let Some(word) = aliases(row).next()
            && let Some(first) = body.and_then(|b| b.first())
            && fixed_cost(std::slice::from_ref(first), clock).is_some()
        {
            advances.push(word);
        }
    }
    let costs: Costs = costs.map(|entries| {
        entries
            .into_iter()
            .filter_map(|(word, cost)| Some((word.to_owned(), cost?)))
            .collect()
    });
    let command = advances
        .into_iter()
        .filter_map(|word| {
            let cost = *costs[0].get(word)?;
            (cost > 0).then_some((cost, word))
        })
        .max_by_key(|&(cost, _)| cost)?
        .1;
    Some((command.to_owned(), costs))
}

fn callee<'a>(code: &Code<'a>, call: &Value) -> Option<&'a [Value]> {
    let [target] = rows(&call["call"]["targets"]) else {
        return None;
    };
    code.bodies.get(&target.as_u64()?).copied()
}

// An enabled record returned by a delay setter whose lookup stores the callback.
fn registration(code: &Code, body: &[Value], store: &Value, fields: [usize; 3]) -> Option<u16> {
    let [enabled, delay, callback] = fields;
    let at = |i: &Value, offset: usize| {
        i["op"] == "storew" && literal(&i["operands"][1]) == Some((offset / 2) as u64)
    };
    if !at(store, enabled) || literal(&store["operands"][2])? == 0 {
        return None;
    }
    let call = origin(body, &store["origins"][0])?;
    let setter = callee(code, call)?;
    let write = setter
        .iter()
        .find(|i| at(i, delay) && i["operands"][2]["variable"] == 2)?;
    let lookup = origin(setter, &write["origins"][0])?;
    if lookup["call"]["arguments"][0]["variable"] != 1
        || !setter
            .iter()
            .any(|i| i["op"] == "ret" && origin(setter, &i["origins"][0]) == Some(lookup))
        || !callee(code, lookup)?
            .iter()
            .any(|i| at(i, callback) && i["operands"][2]["variable"] == 1)
    {
        return None;
    }
    u16::try_from(literal(&call["call"]["arguments"][0])?).ok()
}

pub(super) fn fact(effect: &Value) -> Option<Leaf> {
    let number = |operand: &Value| u16::try_from(literal(operand)?).ok();
    match effect["kind"].as_str()? {
        "attribute" => Some(Leaf::Flag(
            number(&effect["object"])?,
            u8::try_from(number(&effect["attribute"])?).ok()?,
            effect["value"].as_bool()?,
        )),
        "variable" => Some(Leaf::Global(
            u8::try_from(number(&effect["variable"])?)
                .ok()?
                .checked_sub(16)?,
            goal::Compare::Eq,
            number(&effect["value"])? as i16,
        )),
        "move" => Some(Leaf::Parent(
            number(&effect["object"])?,
            number(&effect["parent"])?,
        )),
        _ => None,
    }
}

fn producers(code: &Code, fields: [usize; 3]) -> HashMap<Leaf, HashSet<u16>> {
    let mut effects = HashMap::<Leaf, HashSet<u16>>::new();
    let mut parents = HashMap::<u16, Vec<u16>>::new();
    for (&address, body) in &code.bodies {
        let Ok(packed) = u16::try_from(address / 2) else {
            continue;
        };
        if packed == 0 || !address.is_multiple_of(2) {
            continue;
        }
        for site in *body {
            if let Some(child) = registration(code, body, site, fields) {
                parents.entry(child).or_default().push(packed);
            }
            for leaf in rows(&site["effects"]).iter().filter_map(fact) {
                effects.entry(leaf).or_default().insert(packed);
            }
        }
    }
    for writers in effects.values_mut() {
        let mut pending: Vec<_> = writers.iter().copied().collect();
        while let Some(child) = pending.pop() {
            for &parent in parents.get(&child).into_iter().flatten() {
                if writers.insert(parent) {
                    pending.push(parent)
                }
            }
        }
    }
    effects
}

impl Timer {
    fn scan(code: &Code, body: &[Value], call: &Value) -> Option<Self> {
        let target = origin(body, &call["origins"][0])?;
        let cursor = &target["operands"][0];
        let callback = field(target, cursor)?;
        let guard = |op: &str| {
            guards(body, call)
                .find(|(i, when)| !when && i["op"] == op)
                .map(|(i, _)| i)
        };
        let expired = guard("jg")?;
        let threshold = literal(&expired["operands"][1]).and_then(|n| i16::try_from(n).ok());
        let sub = origin(body, &expired["origins"][0])?;
        if sub["op"] != "sub" {
            return None;
        }
        let clock = slot(&sub["operands"][1])?;
        let read = origin(body, &sub["origins"][0])?;
        let delay = field(read, cursor)?;
        let stored = body.iter().any(|i| {
            i["op"] == "storew"
                && i["operands"][0] == *cursor
                && i["operands"][1] == read["operands"][1]
                && origin(body, &i["origins"][2]) == Some(sub)
        });
        if !stored {
            return None;
        }
        let enabled = guards(body, call)
            .filter(|(i, when)| !when && i["op"] == "jz")
            .filter_map(|(i, _)| field(origin(body, &i["origins"][0])?, cursor))
            .find(|&offset| offset != delay && offset != callback)?;
        let bound = guard("je")?;
        if bound["operands"][0] != *cursor {
            return None;
        }
        let end = origin(body, &bound["origins"][1])?;
        let base = slot(&end["operands"][0])?;
        let extent = usize::from(u16::try_from(literal(&end["operands"][1])?).ok()?);
        let mut sources = rows(&target["origins"][0]).iter().filter_map(|s| {
            body.iter().find(|i| {
                i["pc"] == s["result"] && i["op"] == "add" && i["store"] == cursor["variable"]
            })
        });
        let initial = sources
            .clone()
            .find(|i| i["operands"][0] == end["operands"][0])?;
        let starts: Vec<_> = rows(&initial["origins"][1])
            .iter()
            .filter_map(slot)
            .collect();
        let step = sources.find(|i| i["operands"][0] == *cursor)?;
        let stride = usize::from(u16::try_from(literal(&step["operands"][1])?).ok()?);
        if end["op"] != "add"
            || starts.is_empty()
            || callback == delay
            || stride < enabled.max(delay).max(callback) + 2
            || stride > extent
        {
            return None;
        }
        let (command, costs) = actions(code, clock)?;
        let effects = producers(code, [enabled, delay, callback]);
        Some(Self {
            command,
            costs,
            base,
            starts,
            extent,
            stride,
            enabled,
            delay,
            threshold,
            callback,
            effects,
        })
    }

    fn live<'a>(&self, mem: &'a [u8]) -> impl Iterator<Item = (u16, i16)> + 'a {
        let word = |slot| usize::from(goal::global(mem, slot) as u16);
        let base = word(self.base);
        // All valid starting offsets select suffixes of the same record array.
        let records = self
            .starts
            .iter()
            .map(|&slot| word(slot))
            .filter(|&start| {
                start <= self.extent && (self.extent - start).is_multiple_of(self.stride)
            })
            .min()
            .and_then(|start| mem.get(base + start..base + self.extent))
            .unwrap_or_default();
        let (enabled, delay, callback) = (self.enabled, self.delay, self.callback);
        records.chunks_exact(self.stride).filter_map(move |record| {
            let delay = objects::word(record, delay) as i16;
            (objects::word(record, enabled) != 0 && delay != 0)
                .then(|| (objects::word(record, callback), delay))
        })
    }

    pub(crate) fn pending(&self, mem: &[u8], fact: &Leaf) -> bool {
        self.effects.get(fact).is_some_and(|writers| {
            self.live(mem)
                .any(|(callback, _)| writers.contains(&callback))
        })
    }

    pub(crate) fn cost(&self, command: &str) -> Option<usize> {
        let mut words = command
            .rsplit_once(',')
            .map_or(command, |(_, phrase)| phrase)
            .split_whitespace();
        let verb = words.next()?;
        self.costs.get(words.count())?.get(verb).copied()
    }

    /// Clock units until the first firing. Nonpositive delays fire on the next scan.
    pub(super) fn windows<'a>(&self, mem: &'a [u8]) -> impl Iterator<Item = (u16, usize)> + 'a {
        let threshold = self.threshold;
        self.live(mem).filter_map(move |(callback, delay)| {
            let ticks = delay.saturating_sub(threshold?).max(0) as usize;
            (callback != 0).then_some((callback, ticks))
        })
    }
}

pub(super) fn discover(code: &Code) -> Vec<Timer> {
    let mut scans = vec![];
    for (&address, body) in &code.bodies {
        for call in body
            .iter()
            .filter(|i| i["call"]["target"]["variable"].is_u64())
        {
            if let Some(scan) = Timer::scan(code, body, call) {
                scans.push((address, scan));
                break;
            }
        }
    }
    scans.sort_by_key(|(address, _)| *address);
    scans.into_iter().map(|(_, timer)| timer).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../../../tests/plans/timer.json")).unwrap()
    }

    fn scans(ir: &Value) -> Vec<Timer> {
        discover(&Code {
            ir,
            dispatcher: &ir["dispatch"]["candidates"][0],
            bodies: rows(&ir["routines"])
                .iter()
                .map(|r| (r["id"].as_u64().unwrap(), rows(&r["instructions"])))
                .collect(),
        })
    }

    fn memory() -> Vec<u8> {
        let mut mem = vec![0; 512];
        mem[12..14].copy_from_slice(&64u16.to_be_bytes());
        mem[70..72].copy_from_slice(&256u16.to_be_bytes());
        mem[266..272].copy_from_slice(&[0, 1, 0, 7, 1, 44]);
        mem
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn scheduled_route_and_retry_share_the_budget() -> anyhow::Result<()> {
        let story = std::fs::read("target/scheduled.z3")?;
        let mut vm = goal::boot(&story, 1)?;
        crate::begin(&mut vm, &[])?;
        let base = goal::global(vm.memory(), 3) as usize;
        let packed = objects::word(vm.memory(), base + 14);
        let mut ir = fixture();
        ir["dictionary"] = json!([]);
        ir["story"] = json!({"sha256":vm.game.program.story().sha256()});
        let write = json!({"kind":"variable","variable":{"small":22},"value":{"small":1}});
        ir["routines"][3]["id"] = json!(2 * u32::from(packed));
        ir["routines"][3]["instructions"][0]["effects"] = json!([write]);
        let solve = |data: &Value, depth, budget| {
            crate::plan::solve(&story, &data.to_string(), "global:6=1", depth, 1, budget)
        };
        assert_eq!(solve(&ir, 2, 2)?, ["rest", "rest"]);
        assert!(solve(&ir, 1, 4).is_err());
        ir["routines"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":750,"entry":751,"instructions":[{"pc":751,"effects":[write]}]}));
        ir["syntax"]["alternatives"].as_array_mut().unwrap().push(
            json!({"arity":0,"slots":[],"handler":{"address":750},"aliases":[{"text":"press"}]}),
        );
        assert!(solve(&ir, 1, 1).is_err());
        assert_eq!(solve(&ir, 1, 3)?, ["press"]);
        Ok(())
    }

    #[test]
    fn live_queue_tracks_activation_expiry_and_replacement() {
        let timer = scans(&fixture()).pop().unwrap();
        assert_eq!(timer.command, "rest");
        let mut mem = memory();
        let active = |m: &[u8]| timer.pending(m, &Leaf::Flag(3, 4, true));
        assert!(active(&mem));
        assert!(!timer.pending(&mem, &Leaf::Flag(3, 4, false)));
        mem[267] = 0;
        assert!(!active(&mem));
        mem[267] = 1;
        mem[269] = 0;
        assert!(!active(&mem));
        mem[268..270].fill(255);
        assert!(active(&mem));
        mem[271] = 45;
        assert!(!active(&mem));
        mem[271] = 44;
        mem[73] = 16;
        assert!(!active(&mem));
        mem[73] = 8;
        assert!(active(&mem));
        mem[73] = 9;
        assert!(!active(&mem));
        mem[70] = 2;
        assert!(!active(&mem));
    }

    #[test]
    fn windows_and_command_costs_use_the_scan_clock() {
        let mut ir = fixture();
        let timer = scans(&ir).pop().unwrap();
        let mut mem = memory();
        assert_eq!(timer.cost("pause"), Some(1));
        assert_eq!(timer.cost("rest"), Some(3));
        assert_eq!(timer.cost("rest lamp"), None);
        assert_eq!(timer.windows(&mem).next(), Some((300, 6)));
        ir["routines"][0]["instructions"][10]["operands"][1] = json!({"small":0});
        assert_eq!(scans(&ir)[0].windows(&mem).next(), Some((300, 7)));
        for (delay, ticks) in [
            (0i16, None),
            (1, Some(0)),
            (2, Some(1)),
            (3, Some(2)),
            (-1, Some(0)),
        ] {
            mem[268..270].copy_from_slice(&delay.to_be_bytes());
            assert_eq!(timer.windows(&mem).next(), ticks.map(|n| (300, n)));
        }
        mem[298..304].copy_from_slice(&[0, 1, 0, 4, 1, 45]);
        assert_eq!(
            timer.windows(&mem).collect::<Vec<_>>(),
            [(300, 0), (301, 3)]
        );
        mem[73] = 16;
        assert_eq!(timer.windows(&mem).next(), Some((301, 3)));
        assert_eq!(timer.windows(&mem[..303]).next(), None);
    }

    #[test]
    fn conditional_and_ambiguous_costs_are_unknown() {
        let mut ir = fixture();
        let syntax = &mut ir["syntax"]["alternatives"];
        syntax.as_array_mut().unwrap().extend([
            json!({"arity":0,"aliases":[{"text":"pause"}],"handler":{"address":520}}),
            json!({"arity":1,"aliases":[{"text":"use"}],"handler":{"address":500}}),
        ]);
        let timer = scans(&ir).pop().unwrap();
        assert_eq!(timer.cost("pause"), None);
        assert_eq!(timer.cost("robot, use lever"), Some(1));
        ir["routines"][1]["instructions"][0]["effects"][0]["value"] = json!({"small":0});
        assert_eq!(scans(&ir)[0].cost("use lever"), Some(0));
        ir["routines"][1]["instructions"][0]["guards"] = json!([{"pc":2,"when":true}]);
        assert_eq!(scans(&ir)[0].cost("use lever"), None);
    }

    #[test]
    fn registration_links_a_later_callback() {
        let mut ir = fixture();
        ir["routines"].as_array_mut().unwrap().extend([
            json!({"id":700,"instructions":[
                {"pc":701,"call":{"targets":[800],"arguments":[{"large":300},{"small":7}]}},
                {"op":"storew","operands":[{},{"small":1},{"small":1}],"origins":[[{"result":701}]]}]}),
            json!({"id":800,"instructions":[
                {"pc":801,"call":{"targets":[900],"arguments":[{"variable":1}]}},
                {"op":"storew","operands":[{},{"small":2},{"variable":2}],"origins":[[{"result":801}]]},
                {"op":"ret","origins":[[{"result":801}]]}]}),
            json!({"id":900,"instructions":[{"op":"storew","operands":[{},{"small":3},{"variable":1}]}]})
        ]);
        let mut mem = memory();
        mem[270..272].copy_from_slice(&350u16.to_be_bytes());
        let active = |ir: &Value| scans(ir)[0].pending(&mem, &Leaf::Flag(3, 4, true));
        assert!(active(&ir));
        ir["routines"][4]["instructions"][1]["operands"][2]["small"] = json!(0);
        assert!(!active(&ir));
    }

    #[test]
    fn rejects_unrelated_fields_and_inconsistent_origins() {
        for (index, key, value) in [
            (9, "origins", json!([])),
            (14, "operands", json!([{"variable":1},{"small":6}])),
            (13, "guards", json!([])),
        ] {
            let mut ir = fixture();
            ir["routines"][0]["instructions"][index][key] = value;
            assert!(scans(&ir).is_empty());
        }
        let mut ir = fixture();
        ir["routines"][2]["instructions"][0]["effects"][0]["variable"] = json!({"small":36});
        assert_eq!(scans(&ir)[0].command, "pause");
    }
}
