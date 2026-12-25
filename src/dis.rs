//! Recursive descent over trusted V3 code.
use crate::{Vm, machine, syntax};
use anyhow::{Result, bail, ensure};
use encrusted_heart::instruction::{
    Instruction,
    Opcode::*,
    Operand::{self, *},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

pub(crate) fn entry_pc(story: &[u8], base: usize) -> usize {
    base + 1 + 2 * usize::from(story[base])
}

fn callee(i: &Instruction) -> Option<usize> {
    if i.opcode != VAR_224 {
        return None;
    }
    literal(&i.operands[0])
        .filter(|&a| a != 0)
        .map(|a| 2 * usize::from(a))
}

pub(crate) fn walk(vm: &Vm, start: usize, mut visit: impl FnMut(Instruction) -> bool) {
    let mut queue = vec![start];
    let mut seen = BTreeSet::new();
    while let Some(pc) = queue.pop() {
        if seen.insert(pc) {
            let i = vm.decode_instruction(pc);
            let mark = queue.len();
            queue.extend(edges(&i));
            if !visit(i) {
                queue.truncate(mark);
            }
        }
    }
}

pub(crate) fn literal(o: &Operand) -> Option<u16> {
    match o {
        Small(x) => Some((*x).into()),
        Large(x) => Some(*x),
        Variable(_) => None,
    }
}

pub(crate) fn edges(i: &Instruction) -> impl Iterator<Item = usize> {
    match i.opcode {
        OP0_176 | OP0_177 | OP0_179 | OP0_183 | OP0_184 | OP0_186 | OP1_139 => [None, None],
        OP1_140 => [
            literal(&i.operands[0]).map(|v| i.next.wrapping_add_signed(v as i16 as isize - 2)),
            None,
        ],
        _ => [Some(i.next), i.branch.as_ref().and_then(|b| b.address)],
    }
    .into_iter()
    .flatten()
}

pub(crate) struct Routine {
    start: usize,
    pub(crate) code: BTreeMap<usize, Instruction>,
}
impl Routine {
    pub(crate) fn decode(vm: &Vm, story: &[u8], base: usize, pending: &mut Vec<usize>) -> Self {
        let start = entry_pc(story, base);
        let mut code = BTreeMap::new();
        walk(vm, start, |i| {
            if let Some(addr) = callee(&i) {
                pending.push(addr);
            }
            code.insert(i.addr, i);
            true
        });
        Self { start, code }
    }
    pub(crate) fn ancestors(
        &self,
        mut target: usize,
    ) -> impl Iterator<Item = (&Instruction, Option<bool>)> {
        let idoms = dominators(&self.code, self.start);
        std::iter::from_fn(move || {
            let &(pc, condition) = idoms.get(&target)?;
            target = pc;
            Some((&self.code[&pc], condition))
        })
    }
    pub(crate) fn guards(&self, target: usize) -> Vec<(&Instruction, bool)> {
        let mut tests = self
            .ancestors(target)
            .filter_map(|(i, b)| Some((i, b?)))
            .collect::<Vec<_>>();
        tests.sort_unstable_by_key(|(i, _)| i.addr);
        tests
    }
}

fn hex(s: &str) -> Result<usize> {
    Ok(usize::from_str_radix(s.trim_start_matches("0x"), 16)?)
}

pub(crate) fn listing(i: &Instruction) -> String {
    let text = i.to_string();
    text.replacen(
        Instruction::name(i.opcode, 5),
        Instruction::name(i.opcode, 3),
        1,
    )
}

pub fn report(story: &[u8], args: &[String]) -> Result<(String, Value)> {
    ensure!(story.len() >= 64 && story[0] == 3, "expected a V3 story");
    let vm = machine(story, 1);
    let mut roots = Vec::new();
    let mut observed = BTreeMap::<usize, BTreeMap<usize, usize>>::new();
    let mut covered = BTreeSet::<usize>::new();
    let mut labels = BTreeMap::new();
    let mut mode = String::new();
    let mut dispatch = false;
    for arg in args {
        if let Some(pc) = arg.strip_prefix("--pc=") {
            roots.push((hex(pc)?, None));
        } else if let Some(base) = arg.strip_prefix("--routine=") {
            let base = hex(base)?;
            ensure!(
                story.get(base).is_some_and(|&n| n <= 15),
                "invalid routine header"
            );
            roots.push((entry_pc(story, base), Some(base)));
        } else if arg == "--dispatch" {
            dispatch = true;
        } else if arg == "--handlers" {
            let t = syntax::parse(story, vm.entries())?;
            roots.extend(
                t.actions
                    .into_iter()
                    .chain(t.before)
                    .filter(|&r| r != 0)
                    .map(|r| (entry_pc(story, r), Some(r))),
            );
        } else if let Some(path) = arg.strip_prefix("--coverage=") {
            let v: Value = serde_json::from_slice(&fs::read(path)?)?;
            if let Some(hash) = v.get("story_sha256") {
                use sha2::{Digest, Sha256};
                ensure!(
                    *hash == crate::hex(Sha256::digest(story)),
                    "coverage story mismatch"
                );
            }
            if let Some(calls) = v.get("calls") {
                for (pc, r) in serde_json::from_value::<Vec<(usize, usize)>>(calls.clone())? {
                    ensure!(
                        pc < story.len() && r >= 64 && story.get(r).is_some_and(|&n| n <= 15),
                        "invalid observed call"
                    );
                    observed
                        .entry(pc)
                        .or_default()
                        .insert(r, entry_pc(story, r));
                }
            }
            covered.extend(serde_json::from_value::<Vec<usize>>(
                v.get("coverage").unwrap_or(&v).clone(),
            )?);
        } else if let Some(path) = arg.strip_prefix("--labels=") {
            for (pc, label) in serde_json::from_slice::<BTreeMap<String, String>>(&fs::read(path)?)?
            {
                labels.insert(hex(&pc)?, label);
            }
        } else if matches!(arg.as_str(), "--json" | "--dot" | "--html") && mode.is_empty() {
            mode = arg.clone();
        } else {
            bail!("unexpected disassembler option {arg}")
        }
    }
    if roots.is_empty() || (!covered.is_empty() && args.iter().any(|a| a == "--handlers")) {
        roots.push((usize::from(u16::from_be_bytes([story[6], story[7]])), None));
    }
    let mut targets = BTreeMap::new();
    if dispatch {
        let bases = roots.iter().filter_map(|&(_, base)| base).collect();
        targets = crate::ir::call_targets(&vm, story, bases)?;
        let found = targets.values().flatten().filter(|&&base| base != 0);
        roots.extend(found.map(|&base| (entry_pc(story, base), Some(base))));
    }
    for calls in observed.values() {
        roots.extend(calls.iter().map(|(&base, &start)| (start, Some(base))));
    }
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    let mut xrefs = BTreeMap::<String, BTreeSet<usize>>::new();
    while let Some((start, base)) = roots.pop() {
        ensure!(
            (64..story.len()).contains(&start),
            "invalid entry PC {start:x}"
        );
        if !seen.insert(start) {
            continue;
        }
        let mut code = BTreeMap::new();
        walk(&vm, start, |i| {
            if let Some(addr) = callee(&i) {
                roots.push((entry_pc(story, addr), Some(addr)));
            }
            code.insert(i.addr, i);
            true
        });
        let idoms = dominators(&code, start);
        let joins = postdominators(&code);
        let mut leaders = BTreeSet::from([start]);
        for i in code.values() {
            if i.branch.is_some() || matches!(i.opcode, OP1_140 | VAR_224) {
                leaders.extend(edges(i));
            }
        }
        let mut block = start;
        for (&pc, i) in &code {
            if leaders.contains(&pc) {
                block = pc;
            }
            let mut record = |key: String| {
                xrefs.entry(key).or_default().insert(pc);
            };
            for op in &i.operands {
                if let Variable(g @ 16..) = *op {
                    record(format!("global:{}", g - 16));
                }
            }
            if let Some(g @ 16..) = i.store {
                record(format!("store:{}", g - 16));
            }
            if matches!(
                i.opcode,
                OP2_4 | OP2_5 | OP1_133 | OP1_134 | OP2_13 | OP1_142 | VAR_233
            ) && let Some(g @ 16..=255) = literal(&i.operands[0])
            {
                record(format!("global:{}", g - 16));
            }
            if matches!(
                i.opcode,
                OP2_6
                    | OP2_10
                    | OP2_11
                    | OP2_12
                    | OP2_14
                    | OP2_17
                    | OP2_18
                    | OP2_19
                    | OP1_129
                    | OP1_130
                    | OP1_131
                    | OP1_137
                    | OP1_138
                    | VAR_227
            ) {
                if let Some(id) = literal(&i.operands[0]) {
                    record(format!("object:{id}"));
                }
                if matches!(i.opcode, OP2_6 | OP2_14)
                    && let Some(id) = literal(&i.operands[1])
                {
                    record(format!("object:{id}"));
                }
                if matches!(i.opcode, OP2_17 | OP2_18 | OP2_19 | VAR_227)
                    && let Some(id) = literal(&i.operands[1])
                {
                    record(format!("property:{id}"));
                }
                if matches!(i.opcode, OP2_10 | OP2_11 | OP2_12)
                    && let Some(bit) = literal(&i.operands[1])
                {
                    record(format!("attribute:{bit}"));
                    if let Some(id) = literal(&i.operands[0]) {
                        record(format!("attribute:{id}:{bit}"));
                    }
                }
            }
            let successors = edges(i).collect::<Vec<_>>();
            for dest in &successors {
                record(format!("pc:{dest:x}"));
            }
            let call = callee(i);
            if let Some(addr) = call {
                record(format!("routine:{addr:x}"));
            }
            let calls = observed.get(&pc).cloned().unwrap_or_default();
            for addr in calls.keys() {
                record(format!("routine:{addr:x}"));
            }
            let predicted = targets.get(&pc).filter(|_| call.is_none());
            for addr in predicted.into_iter().flatten() {
                record(format!("routine:{addr:x}"));
            }
            let indirect =
                matches!(i.opcode, VAR_224 | OP1_140) && matches!(i.operands[0], Variable(_));
            let string = match i.opcode {
                OP1_135 | OP1_141 => literal(&i.operands[0]).map(|addr| {
                    let at = usize::from(addr) * if i.opcode == OP1_141 { 2 } else { 1 };
                    record(format!("string:{at:x}"));
                    vm.read_zstring(at)
                }),
                _ => i.text.clone(),
            };
            rows.push(json!({"pc":pc,"block":block,"postdom":joins[&pc],"string":string,"routine":base,"entry":start,"instruction":listing(i),
                "successors":successors,"call":call,"call_entry":call.map(|a|entry_pc(story,a)),
                "indirect":indirect,"targets":predicted,"observed_calls":calls,"idom":idoms.get(&pc).map(|x|x.0),"required":idoms.get(&pc).and_then(|x|x.1),"covered":covered.contains(&pc),"label":labels.get(&pc)}));
        }
    }
    eprintln!(
        "decoded {} entries, {} instructions",
        seen.len(),
        rows.len()
    );
    let mut result = json!({"xrefs":xrefs});
    result["instructions"] = Value::Array(rows);
    Ok((mode, result))
}

fn browser(report: &Value) -> String {
    use std::fmt::Write;
    let mut out = String::from(include_str!("listing.html"));
    let mut entry = None;
    for row in report["instructions"].as_array().unwrap() {
        let pc = row["pc"].as_u64().unwrap();
        if row["entry"].as_u64() != entry {
            if entry.is_some() {
                out.push_str("</section>");
            }
            entry = row["entry"].as_u64();
            write!(out, "<section><h2>Entry {:x}</h2>", entry.unwrap()).unwrap();
        }
        let class = if row["covered"] == true { "hit" } else { "" };
        let block = if row["block"] == pc { "block" } else { "" };
        let escape = |v: &Value| {
            v.as_str()
                .unwrap_or("")
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        write!(
            out,
            r#"<article id="p{pc}" class="{class} {block}"><code>{} <small>{}</small></code>"#,
            escape(&row["instruction"]),
            escape(&row["label"])
        )
        .unwrap();
        let mut links = |label: &str, targets: Vec<u64>| {
            out.push_str("<span>");
            for to in targets {
                write!(out, "<a href='#p{to}'>{label} {to:x}</a> ").unwrap();
            }
            out.push_str("</span>");
        };
        let numbers = |v: &Value| {
            v.as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .collect::<Vec<_>>()
        };
        links("→", numbers(&row["successors"]));
        let mut calls = row["observed_calls"]
            .as_object()
            .unwrap()
            .values()
            .filter_map(Value::as_u64)
            .collect::<Vec<_>>();
        if let Some(to) = row["call_entry"].as_u64() {
            calls.push(to);
            calls.sort_unstable();
            calls.dedup();
        }
        if calls.is_empty() {
            links("from", numbers(&report["xrefs"][format!("pc:{pc:x}")]));
        } else {
            links("call", calls);
        }
        out.push_str("</article>\n");
    }
    out.push_str("</section></html>");
    out
}

fn render(mode: &str, report: &Value) -> String {
    use std::fmt::Write;
    if mode == "--json" {
        return report.to_string();
    }
    if mode == "--html" {
        return browser(report);
    }
    let dot = mode == "--dot";
    let mut out = String::new();
    if dot {
        out.push_str("digraph story {\n");
    }
    for i in report["instructions"].as_array().unwrap() {
        let pc = &i["pc"];
        let mark = if i["covered"] == true { "*" } else { " " };
        let mut text = format!(
            "{mark}{} {}",
            i["instruction"].as_str().unwrap(),
            i["label"].as_str().unwrap_or("")
        );
        if let Some(s) = i["string"].as_str()
            && !text.contains(s)
        {
            write!(text, " {s:?}").unwrap();
        }
        let calls = i["observed_calls"].as_object().unwrap();
        if dot {
            for dest in calls.values() {
                if i["call_entry"] != *dest {
                    writeln!(out, "n{pc} -> n{dest} [style=dotted];").unwrap();
                }
            }
            writeln!(out, "n{pc} [label={}];", json!(text)).unwrap();
            for dest in i["successors"].as_array().unwrap() {
                writeln!(out, "n{pc} -> n{dest};").unwrap();
            }
            if let Some(dest) = i["call_entry"].as_u64() {
                writeln!(out, "n{pc} -> n{dest} [style=dashed];").unwrap();
            }
        } else {
            out.push_str(&text);
            if let Some(addr) = i["call"].as_u64() {
                write!(out, " ; routine {addr:x}").unwrap();
            }
            if i["indirect"] == true {
                out.push_str(" ; indirect");
            }
            for addr in calls.keys() {
                write!(out, " ; observed {:x}", addr.parse::<usize>().unwrap()).unwrap();
            }
            out.push('\n');
        }
    }
    if dot {
        out.push_str("}\n");
    }
    out
}

pub fn run(story: &[u8], args: &[String]) -> Result<()> {
    let (mode, data) = report(story, args)?;
    println!("{}", render(&mode, &data));
    Ok(())
}

fn postdominators(code: &BTreeMap<usize, Instruction>) -> BTreeMap<usize, Option<usize>> {
    use petgraph::{algo::dominators::simple_fast, graph::DiGraph};
    let mut reverse = DiGraph::new();
    let exit = reverse.add_node(None);
    let index = code
        .keys()
        .map(|&pc| (pc, reverse.add_node(Some(pc))))
        .collect::<BTreeMap<_, _>>();
    for (&pc, i) in code {
        if edges(i).next().is_none() || i.branch.as_ref().is_some_and(|b| b.returns.is_some()) {
            reverse.add_edge(exit, index[&pc], ());
        }
        for dest in edges(i) {
            reverse.add_edge(index[&dest], index[&pc], ());
        }
    }
    let tree = simple_fast(&reverse, exit);
    index
        .into_iter()
        .map(|(pc, node)| (pc, tree.immediate_dominator(node).and_then(|n| reverse[n])))
        .collect()
}

pub(crate) fn branch_joins(vm: &Vm, start: usize) -> BTreeMap<usize, Option<usize>> {
    let mut code = BTreeMap::new();
    walk(vm, start, |i| {
        code.insert(i.addr, i);
        true
    });
    let mut joins = postdominators(&code);
    joins.retain(|pc, _| code[pc].branch.is_some());
    joins
}

pub(crate) fn dominators(
    code: &BTreeMap<usize, Instruction>,
    start: usize,
) -> BTreeMap<usize, (usize, Option<bool>)> {
    use petgraph::{algo::dominators::simple_fast, graph::DiGraph};
    let mut g = DiGraph::new();
    let index = code
        .keys()
        .map(|&pc| (pc, g.add_node((pc, None))))
        .collect::<BTreeMap<_, _>>();
    for (&pc, i) in code {
        for (n, dest) in edges(i).enumerate() {
            // A synthetic node on each branch edge makes edge dominance a node query.
            let mut origin = index[&pc];
            if let Some(b) = &i.branch {
                let fork = g.add_node((pc, Some((n == 1) == (b.condition == 1))));
                g.add_edge(origin, fork, ());
                origin = fork;
            }
            g.add_edge(origin, index[&dest], ());
        }
    }
    let tree = simple_fast(&g, index[&start]);
    index
        .into_iter()
        .filter_map(|(pc, node)| Some((pc, g[tree.immediate_dominator(node)?])))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recursive_listing() -> Result<()> {
        let mut s = fs::read("target/timed.z3")?;
        let base = s.len();
        let [hi, lo] = ((base / 2) as u16).to_be_bytes();
        s.extend([0, 0xe0, 0x3f, hi, lo, 17, 0x90, 0, 0xc3, 0xb0, 0xb1]);
        let dir = tempfile::tempdir()?;
        let labels = dir.path().join("labels");
        let coverage = dir.path().join("coverage");
        fs::write(
            &labels,
            json!({format!("{:x}",base+1):"recursive"}).to_string(),
        )?;
        fs::write(
            &coverage,
            json!({"coverage":[base+1],"calls":[[base+1,base]]}).to_string(),
        )?;
        let (mode, data) = report(
            &s,
            &[
                format!("--routine={base:x}"),
                format!("--labels={}", labels.display()),
                format!("--coverage={}", coverage.display()),
                "--json".into(),
            ],
        )?;
        let rows = &data["instructions"];
        assert_eq!(rows.as_array().unwrap().len(), 4);
        assert_eq!(rows[0]["call"], base);
        assert_eq!(rows[0]["covered"], true);
        assert_eq!(rows[0]["observed_calls"][base.to_string()], base + 1);
        assert_eq!(rows[2]["idom"], base + 6);
        assert_eq!(rows[3]["idom"], base + 6);
        assert_eq!(rows[2]["required"], false);
        assert_eq!(rows[3]["required"], true);
        let r = Routine::decode(&machine(&s, 1), &s, base, &mut vec![]);
        assert!(r.guards(base + 10)[0].1);
        assert_eq!(data["xrefs"]["store:1"], json!([base + 1]));
        let html = render("--html", &data);
        assert!(html.contains(&format!("href='#p{}'", base + 1)));
        assert!(html.contains("hit block"));
        assert!(render("", &data).contains("recursive"));
        assert!(render("--dot", &data).contains("style=dashed"));
        assert_eq!(serde_json::from_str::<Value>(&render(&mode, &data))?, data);
        assert!(report(&s, &["--pc=0".into()]).is_err());
        assert!(report(&s, &["--invalid".into()]).is_err());
        Ok(())
    }
    #[test]
    fn indirect_coverage() -> Result<()> {
        use sha2::{Digest, Sha256};
        let mut s = fs::read("target/timed.z3")?;
        let pc = s.len();
        s.extend([0xe0, 0xbf, 16, 17, 0xb0, 0, 0, 0xb1]);
        let path = tempfile::NamedTempFile::new()?;
        let args = [
            format!("--pc={pc:x}"),
            format!("--coverage={}", path.path().display()),
        ];
        let (_, plain) = report(&s, &args[..1])?;
        assert_eq!(plain["instructions"].as_array().unwrap().len(), 2);
        fs::write(path.path(),json!({"story_sha256":crate::hex(Sha256::digest(&s)),"calls":[[pc,pc+6]],"coverage":[pc]}).to_string())?;
        let (_, observed) = report(&s, &args)?;
        assert_eq!(observed["instructions"].as_array().unwrap().len(), 3);
        assert!(render("--dot", &observed).contains("style=dotted"));
        assert!(render("", &observed).contains("indirect"));
        s.push(0);
        assert!(report(&s, &args).is_err());
        Ok(())
    }
    #[test]
    fn story_roots() -> Result<()> {
        let s = fs::read("target/zork1.z3")?;
        let (_, initial) = report(&s, &[])?;
        let pc = u16::from_be_bytes([s[6], s[7]]);
        assert_eq!(initial["instructions"][0]["entry"], pc);
        let (_, handlers) = report(&s, &["--handlers".into()])?;
        assert!(
            handlers["xrefs"]
                .as_object()
                .unwrap()
                .keys()
                .any(|k| k.starts_with("object:"))
        );
        let (_, closed) = report(&s, &["--handlers".into(), "--dispatch".into()])?;
        let rows = |v: &Value| v["instructions"].as_array().unwrap().len();
        assert!(rows(&closed) > rows(&handlers));
        let calls = closed["xrefs"][format!("routine:{:x}", 44546)].as_array();
        let site = &calls.unwrap()[0];
        let row = closed["instructions"].as_array().unwrap().iter();
        let row = row.clone().find(|i| i["pc"] == *site).unwrap();
        assert!(row["targets"].as_array().unwrap().contains(&json!(44546)));
        assert!(closed["xrefs"]["attribute:240:11"].is_array());
        Ok(())
    }
}
