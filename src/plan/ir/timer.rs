//! Resolve story queue callbacks against live records and scanner arithmetic.
mod effects;
use super::{Code, Leaf, Value, aliases, guards, literal, rows};
use crate::{goal, objects};
use std::collections::{HashMap, HashSet};

pub(crate) struct Timer {
    pub command: Option<String>,
    costs: Costs,
    base: u8,
    starts: Vec<Start>,
    extent: usize,
    stride: usize,
    enabled: usize,
    delay: usize,
    threshold: i16,
    callback: usize,
    effects: effects::Effects,
    pub(crate) unit: bool,
}

pub(super) fn origin<'a>(body: &'a [Value], operand: &Value) -> Option<&'a Value> {
    let [source] = rows(operand) else { return None };
    let pc = source["result"].as_u64()?;
    body.iter().find(|i| i["pc"] == pc)
}

pub(super) fn slot(operand: &Value) -> Option<u8> {
    u8::try_from(operand["variable"].as_u64()?)
        .ok()?
        .checked_sub(16)
}

enum Offset {
    Fixed(u16),
    Global(u8),
}

struct Gate {
    slot: u8,
    delta: i16,
    op: goal::Compare,
    value: i16,
    when: bool,
}

impl Gate {
    fn parse(body: &[Value], test: &Value, when: bool) -> Option<Self> {
        let variable = &test["operands"][0];
        let slot = slot(variable)?;
        let delta = if let Some(write) = origin(body, &test["origins"][0]) {
            let [effect] = rows(&write["effects"]) else {
                return None;
            };
            if effect["kind"] != "adjust"
                || literal(&effect["variable"]) != variable["variable"].as_u64()
            {
                return None;
            }
            effect["delta"].as_i64()?.try_into().ok()?
        } else if rows(&test["origins"][0]).iter().all(|v| v == variable) {
            0
        } else {
            return None;
        };
        let (op, value) = match test["op"].as_str()? {
            "jz" => (goal::Compare::Eq, 0),
            "jg" => (
                goal::Compare::Gt,
                u16::try_from(literal(&test["operands"][1])?).ok()? as i16,
            ),
            _ => return None,
        };
        Some(Self {
            slot,
            delta,
            op,
            value,
            when,
        })
    }

    fn holds(&self, mem: &[u8]) -> bool {
        let actual = goal::global(mem, self.slot).wrapping_add(self.delta);
        self.op.holds(actual, self.value) == self.when
    }
}

struct Start {
    offset: Offset,
    tests: Vec<Gate>,
}

impl Start {
    fn parse(body: &[Value], site: &Value, source: &Value) -> Option<Self> {
        let offset = if let Some(n) = source["constant"].as_u64() {
            Offset::Fixed(n.try_into().ok()?)
        } else {
            Offset::Global(slot(source)?)
        };
        let tests = guards(body, site)
            .map(|(test, when)| Gate::parse(body, test, when))
            .collect::<Option<Vec<_>>>()?;
        if tests.len() != rows(&site["guards"]).len() {
            return None;
        }
        Some(Self { offset, tests })
    }

    fn active(&self, mem: &[u8]) -> Option<usize> {
        self.tests.iter().all(|gate| gate.holds(mem)).then(|| {
            usize::from(match self.offset {
                Offset::Fixed(n) => n,
                Offset::Global(v) => goal::global(mem, v) as u16,
            })
        })
    }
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

fn actions(code: &Code, clock: u8) -> (Option<String>, Costs) {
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
        .max_by_key(|&(cost, _)| cost)
        .map(|(_, word)| word.to_owned());
    (command, costs)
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

fn advance(code: &Code, scanner: u64) -> Option<String> {
    rows(&code.ir["syntax"]["alternatives"])
        .iter()
        .find_map(|row| {
            if row["arity"] != 0 || !aliases(row).any(|a| a == "wait") {
                return None;
            }
            code.bodies
                .get(&row["handler"]["address"].as_u64()?)?
                .iter()
                .any(|i| matches!(rows(&i["call"]["targets"]), [id] if *id == scanner))
                .then(|| "wait".to_owned())
        })
}

impl Timer {
    fn scan(code: &Code, q: &Value) -> Option<Self> {
        let scanner = q["scanner"].as_u64()?;
        let body = *code.bodies.get(&scanner)?;
        let at = |pc: &Value| body.iter().find(|i| i["pc"] == *pc);
        let bytes = |v: &Value| u16::try_from(v.as_u64()?).ok().map(usize::from);
        let base = slot(&q["base"])?;
        let extent = bytes(&q["limit"])?;
        let stride = bytes(&q["stride"])?;
        let callback = bytes(&q["callback_offset"])?;
        let enabled = bytes(&q["enabled"]["offset"])?;
        let delay = bytes(&q["delay"]["offset"])?;
        let initial = at(&q["start"])?;
        let step = at(&q["advance"])?;
        if initial["operands"][0] != q["base"]
            || literal(&step["operands"][1]) != Some(stride as u64)
            || callback == delay
            || enabled == callback
            || enabled == delay
            || stride < enabled.max(delay).max(callback) + 2
            || stride > extent
        {
            return None;
        }
        let starts = match rows(&initial["origin_paths"]) {
            [] => {
                let [source] = rows(&initial["origins"][1]) else {
                    return None;
                };
                vec![Start::parse(body, initial, source)?]
            }
            paths => paths
                .iter()
                .filter_map(|p| Start::parse(body, p, &p["origins"][1]))
                .collect(),
        };
        if starts.is_empty() {
            return None;
        }
        let store = at(&q["countdown"])?;
        let sub = origin(body, &store["origins"][2])?;
        let read = origin(body, &sub["origins"][0])?;
        if sub["op"] != "sub" || read["pc"] != q["delay"]["read"] {
            return None;
        }
        let expiry = rows(&q["invocations"]).iter().find_map(|inv| {
            let call = at(&inv["pc"])?;
            guards(body, inv).find_map(|(test, when)| {
                if when
                    || test["op"] != "jg"
                    || !guards(body, call).any(|(i, w)| i == test && w == when)
                {
                    return None;
                }
                let source = origin(body, &test["origins"][0])?;
                let threshold = i16::try_from(literal(&test["operands"][1])?).ok()?;
                if source == sub {
                    Some((false, threshold))
                } else if source == read {
                    Some((true, threshold))
                } else {
                    None
                }
            })
        })?;
        let (before, threshold) = expiry;
        let unit = literal(&sub["operands"][1]) == Some(1);
        let (command, costs, threshold) = if unit {
            // A pre-decrement comparison consumes one more scan at the boundary.
            (
                advance(code, scanner),
                Costs::default(),
                threshold.checked_sub(i16::from(before))?,
            )
        } else {
            if before {
                return None;
            }
            let (command, costs) = actions(code, slot(&sub["operands"][1])?);
            (command, costs, threshold)
        };
        let effects = effects::producers(code, q);
        if std::env::var_os("INVISISOLVER_TRACE").is_some() {
            for (effect, writers) in &effects {
                for (packed, guard) in writers {
                    eprintln!(
                        "queue scanner={scanner} packed={packed} guard={guard:?} effect={effect:?}"
                    );
                }
            }
        }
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
            unit,
        })
    }

    fn live<'a>(&self, mem: &'a [u8]) -> impl Iterator<Item = (u16, i16)> + 'a {
        let word = |slot| usize::from(goal::global(mem, slot) as u16);
        let base = word(self.base);

        let records = self
            .starts
            .iter()
            .filter_map(|start| start.active(mem))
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

    pub(crate) fn pending<'a>(
        &'a self,
        mem: &'a [u8],
        fact: &Leaf,
    ) -> impl Iterator<Item = Option<&'a Leaf>> + 'a {
        self.effects
            .get(fact)
            .into_iter()
            .flatten()
            .filter_map(move |(packed, guard)| {
                self.live(mem)
                    .any(|(callback, _)| callback == *packed)
                    .then_some(guard.as_ref())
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
    pub(in crate::plan) fn windows<'a>(
        &self,
        mem: &'a [u8],
    ) -> impl Iterator<Item = (u16, usize)> + 'a {
        let threshold = self.threshold;
        self.live(mem).filter_map(move |(callback, delay)| {
            let ticks = delay.saturating_sub(threshold).max(0) as usize;
            (callback != 0).then_some((callback, ticks))
        })
    }
}

pub(super) fn discover(code: &Code) -> Vec<Timer> {
    rows(&code.ir["effect_paths"]["queues"])
        .iter()
        .filter_map(|q| Timer::scan(code, q))
        .collect()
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
        ir["effect_paths"]["contexts"][0]["routine"] = json!(2 * u32::from(packed));
        ir["effect_paths"]["queues"][0]["registrations"][0]["packed"] = json!(packed);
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
        assert_eq!(timer.command.as_deref(), Some("rest"));
        let mut mem = memory();
        let active = |m: &[u8]| timer.pending(m, &Leaf::Flag(3, 4, true)).next().is_some();
        assert!(active(&mem));
        assert!(
            timer
                .pending(&mem, &Leaf::Flag(3, 4, false))
                .next()
                .is_none()
        );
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
    fn inventory_guard_survives_the_live_record_lookup() {
        let mut ir = fixture();
        let body = ir["routines"][3]["instructions"].as_array_mut().unwrap();
        body.insert(
            0,
            json!({"pc":598,"op":"je","operands":[{"variable":2},{"small":3}],
            "origins":[[{"result":594},{"result":596}],[{"constant":3}]]}),
        );
        body.insert(
            0,
            json!({"pc":596,"op":"get_sibling","origins":[[{"result":594},{"result":596}]]}),
        );
        body.insert(
            0,
            json!({"pc":594,"op":"get_child","operands":[{"small":9}]}),
        );
        ir["effect_paths"]["contexts"][0]["sites"][0]["guards"] = json!([{"pc":598,"when":true}]);
        let timer = scans(&ir).pop().unwrap();
        let mem = memory();
        let leaf = Leaf::Flag(3, 4, true);
        assert_eq!(
            timer.pending(&mem, &leaf).next(),
            Some(Some(&Leaf::Parent(3, 9)))
        );
    }

    #[test]
    fn scanner_checks_the_incremented_time_before_dispatch() {
        let body =
            json!([{"pc":10,"effects":[{"kind":"adjust","variable":{"small":22},"delta":1}]}]);
        let test =
            json!({"op":"jg","operands":[{"variable":22},{"small":7}],"origins":[[{"result":10}]]});
        let gate = Gate::parse(rows(&body), &test, false).unwrap();
        let mut mem = memory();
        mem[77] = 6;
        assert!(gate.holds(&mem));
        mem[77] = 7;
        assert!(!gate.holds(&mem));
    }

    #[test]
    fn scan_start_tracks_the_selected_path() {
        let mut ir = fixture();
        let body = &mut ir["routines"][0]["instructions"];
        body[0]["origin_paths"] = json!([
            {"guards":[{"pc":405,"when":true}],"origins":[{},{"constant":0}]},
            {"guards":[{"pc":405,"when":false}],"origins":[{},{"variable":20}]}
        ]);
        body.as_array_mut()
            .unwrap()
            .insert(0, json!({"pc":405,"op":"jz","operands":[{"variable":22}]}));
        let timer = scans(&ir).pop().unwrap();
        let mut mem = memory();
        mem[73] = 16;
        assert_eq!(timer.live(&mem).next(), Some((300, 7)));
        mem[77] = 1;
        assert_eq!(timer.live(&mem).next(), None);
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
    fn unit_clock_uses_original_delay_and_requires_queue_evidence() {
        let mut ir = fixture();
        let body = &mut ir["routines"][0]["instructions"];
        body[8]["operands"][1] = json!({"small":1});
        body[10]["origins"][0] = json!([{"result":427}]);
        assert!(scans(&ir)[0].command.is_none());
        ir["syntax"]["alternatives"][0]["aliases"] = json!([{"text":"wait"}]);
        ir["routines"][1]["instructions"][0]["call"] = json!({"targets":[400]});
        let timer = scans(&ir).pop().unwrap();
        assert_eq!(timer.command.as_deref(), Some("wait"));
        assert_eq!(timer.windows(&memory()).next(), Some((300, 7)));
        ir["effect_paths"]["queues"] = json!([]);
        assert!(scans(&ir).is_empty());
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
        assert_eq!(scans(&ir)[0].command.as_deref(), Some("pause"));
    }
}
