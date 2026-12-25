use crate::{
    Vm,
    dis::{self, Routine},
};
use anyhow::{Context, Result, bail, ensure};
use encrusted_heart::instruction::{Instruction, Opcode::*, Operand};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Value {
    Word(u16),
    Input(u8),
    Global { slot: u8, at: usize },
    Ref(usize),
    Result(usize),
}
use Value::*;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Op {
    Phi(Vec<usize>),
    EqAny,
    SignedLt,
    SignedGt,
    Inside,
    HasBits,
    Or,
    And,
    Attribute,
    WordAt,
    ByteAt,
    Property,
    PropertyAddress,
    NextProperty,
    Add,
    Sub,
    Mul,
    SignedDiv,
    SignedMod,
    Zero,
    Sibling,
    Child,
    Parent,
    PropertyLength,
    Not,
    SetAttribute,
    ClearAttribute,
    Move,
    Remove,
    /// A variable number followed by the current locals.
    Variable,
    /// A variable number, a local's number, the stored value and the old value.
    Choose,
    StoreGlobal(u8),
    StoreVariable,
    StoreWord,
    StoreByte,
    StoreProperty,
    Call,
    Random,
    Output,
    InputLine,
    Opaque(&'static str),
}
use Op::*;

impl Op {
    /// Results are limited to zero and one.
    pub(super) fn is_predicate(&self) -> bool {
        matches!(
            self,
            Zero | EqAny | SignedLt | SignedGt | Inside | HasBits | Attribute
        )
    }
    fn fold(&self, args: &[Value]) -> Option<Value> {
        let [Word(a), tail @ ..] = args else {
            return None;
        };
        let number = usize::from(*a as u8);
        match (self, tail) {
            (Variable, locals) if number > 0 => return locals.get(number - 1).copied(),
            (Choose, &[Word(local), value, old]) => {
                return Some(if number == usize::from(local) {
                    value
                } else {
                    old
                });
            }
            _ => {}
        }
        if *self == Not {
            return Some(Word(!a));
        }
        if *self == Zero {
            return Some(Word(u16::from(*a == 0)));
        }
        if *self == EqAny && tail.iter().all(|v| matches!(v, Word(_))) {
            return Some(Word(u16::from(tail.contains(&Word(*a)))));
        }
        let &[Word(b)] = tail else { return None };
        let a = *a;
        Some(Word(match self {
            Add => a.wrapping_add(b),
            Sub => a.wrapping_sub(b),
            Mul => a.wrapping_mul(b),
            SignedDiv if b != 0 => (a as i16).wrapping_div(b as i16) as u16,
            SignedMod if b != 0 => (a as i16).wrapping_rem(b as i16) as u16,
            And => a & b,
            Or => a | b,
            HasBits => u16::from(a & b == b),
            SignedLt => u16::from((a as i16) < (b as i16)),
            SignedGt => u16::from((a as i16) > (b as i16)),
            _ => return None,
        }))
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Expr {
    pub pc: usize,
    pub op: Op,
    pub args: Vec<Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Edge {
    Pc(usize),
    Return(Value),
    Stop,
}

#[derive(Debug, Serialize)]
pub(super) struct Test {
    pub value: Value,
    pub nonzero: bool,
    pub taken: Edge,
}

#[derive(Default, Debug, Serialize)]
pub(super) struct Function {
    pub entry: usize,
    pub defaults: Vec<u16>,
    pub defs: BTreeMap<usize, Expr>,
    pub effects: Vec<Expr>,
    pub tests: BTreeMap<usize, Test>,
    pub exits: BTreeMap<usize, Edge>,
    pub guards: BTreeMap<usize, Vec<(usize, bool)>>,
    pub blocks: BTreeMap<usize, Vec<usize>>,
    pub control: super::control::Control,
    pub retreats: BTreeSet<(usize, usize)>,
}

#[derive(Clone)]
pub(super) struct Frame {
    pub locals: usize,
    pub values: Vec<Value>,
}

impl Frame {
    fn pop(&mut self) -> Result<Value> {
        ensure!(self.values.len() > self.locals, "stack underflow");
        Ok(self.values.pop().unwrap())
    }
    fn slot(&self, v: u8) -> Result<usize> {
        match v {
            0 if self.values.len() > self.locals => Ok(self.values.len() - 1),
            1..=15 if usize::from(v) <= self.locals => Ok(usize::from(v) - 1),
            _ => bail!("invalid frame slot {v}"),
        }
    }
    fn read(&self, v: u8, pc: usize) -> Result<Value> {
        if v >= 16 {
            Ok(Global {
                slot: v - 16,
                at: pc,
            })
        } else {
            Ok(self.values[self.slot(v)?])
        }
    }
    fn write(&mut self, v: u8, value: Value, pc: usize, ir: &mut Function) -> Result<()> {
        if v >= 16 {
            ir.emit(pc, StoreGlobal(v - 16), vec![value]);
        } else {
            let index = self.slot(v)?;
            self.values[index] = value;
        }
        Ok(())
    }
    // A computed number addresses a local or a global. Replay counts any that name the stack.
    fn load(&self, number: Value, pc: usize, ir: &mut Function) -> Result<Value> {
        if let Word(v) = number {
            return self.read(v as u8, pc);
        }
        let mut args = vec![number];
        args.extend(&self.values[..self.locals]);
        Ok(ir.def(pc, Variable, args))
    }
    fn store(&mut self, number: Value, value: Value, pc: usize, ir: &mut Function) -> Result<()> {
        if let Word(v) = number {
            return self.write(v as u8, value, pc, ir);
        }
        for (local, old) in (1..).zip(&mut self.values[..self.locals]) {
            *old = ir.def(pc, Choose, vec![number, Word(local), value, *old]);
        }
        ir.emit(pc, StoreVariable, vec![number, value]);
        Ok(())
    }
}

impl Function {
    /// The surviving block holding an instruction.
    pub(super) fn block(&self, pc: usize) -> usize {
        let (&block, pcs) = self.blocks.range(..=pc).next_back().unwrap();
        if pcs.contains(&pc) {
            return block;
        }
        *self
            .blocks
            .iter()
            .find(|(_, pcs)| pcs.contains(&pc))
            .unwrap()
            .0
    }
    fn def(&mut self, pc: usize, op: Op, args: Vec<Value>) -> Value {
        if let Some(v) = op.fold(&args) {
            return v;
        }
        let id = self.defs.len();
        self.defs.insert(id, Expr { pc, op, args });
        Ref(id)
    }
    fn emit(&mut self, pc: usize, op: Op, args: Vec<Value>) -> Value {
        self.effects.push(Expr { pc, op, args });
        Result(pc)
    }
    pub(super) fn lower(&mut self, i: &Instruction, f: &mut Frame) -> Result<Edge> {
        let pc = i.addr;
        let mut args = i
            .operands
            .iter()
            .map(|o| match *o {
                Operand::Variable(0) => f.pop(),
                Operand::Variable(v) => f.read(v, pc),
                _ => Ok(Word(dis::literal(o).unwrap())),
            })
            .collect::<Result<Vec<_>>>()?;
        let value = match i.opcode {
            OP0_176 | OP0_177 => return Ok(Edge::Return(Word(u16::from(i.opcode == OP0_176)))),
            OP0_179 => {
                self.emit(pc, Output, args);
                return Ok(Edge::Return(Word(1)));
            }
            OP0_184 => return Ok(Edge::Return(f.pop()?)),
            OP1_139 => return Ok(Edge::Return(args[0])),
            OP1_140 => {
                return Ok(if let Some(dest) = dis::edges(i).next() {
                    Edge::Pc(dest)
                } else {
                    self.emit(pc, Opaque("computed_jump"), args);
                    Edge::Stop
                });
            }
            OP0_180 => return Ok(Edge::Pc(i.next)),
            OP0_185 => {
                f.pop()?;
                return Ok(Edge::Pc(i.next));
            }
            VAR_232 => {
                f.values.push(args[0]);
                return Ok(Edge::Pc(i.next));
            }
            OP2_4 | OP2_5 | OP1_133 | OP1_134 | OP2_13 | OP1_142 | VAR_233 => {
                let var = args[0];
                let updated = match i.opcode {
                    OP2_13 => args[1],
                    VAR_233 => f.pop()?,
                    OP1_142 => f.load(var, pc, self)?,
                    _ => {
                        let before = f.load(var, pc, self)?;
                        self.def(
                            pc,
                            if matches!(i.opcode, OP2_4 | OP1_134) {
                                Sub
                            } else {
                                Add
                            },
                            vec![before, Word(1)],
                        )
                    }
                };
                if i.opcode != OP1_142 {
                    f.store(var, updated, pc, self)?;
                }
                if matches!(i.opcode, OP2_4 | OP2_5) {
                    self.def(
                        pc,
                        if i.opcode == OP2_4 {
                            SignedLt
                        } else {
                            SignedGt
                        },
                        vec![updated, args[1]],
                    )
                } else {
                    updated
                }
            }
            VAR_224 if args[0] == Word(0) => Word(0),
            VAR_224 => self.emit(pc, Call, args),
            VAR_231 => self.emit(pc, Random, args),
            VAR_228 => self.emit(pc, InputLine, args),
            OP0_178 | OP0_187 | OP0_188 | OP1_135 | OP1_138 | OP1_141 | VAR_229 | VAR_230 => {
                self.emit(pc, Output, args)
            }
            OP2_11 => self.emit(pc, SetAttribute, args),
            OP2_12 => self.emit(pc, ClearAttribute, args),
            OP2_14 => self.emit(pc, Move, args),
            OP1_137 => self.emit(pc, Remove, args),
            VAR_225 => self.emit(pc, StoreWord, args),
            VAR_226 => self.emit(pc, StoreByte, args),
            VAR_227 => self.emit(pc, StoreProperty, args),
            opcode => {
                let op = match opcode {
                    OP2_1 => EqAny,
                    OP2_2 => SignedLt,
                    OP2_3 => SignedGt,
                    OP2_6 => Inside,
                    OP2_7 => HasBits,
                    OP2_8 => Or,
                    OP2_9 => And,
                    OP2_10 => Attribute,
                    OP2_15 => WordAt,
                    OP2_16 => ByteAt,
                    OP2_17 => Property,
                    OP2_18 => PropertyAddress,
                    OP2_19 => NextProperty,
                    OP2_20 => Add,
                    OP2_21 => Sub,
                    OP2_22 => Mul,
                    OP2_23 => SignedDiv,
                    OP2_24 => SignedMod,
                    OP1_128 => Zero,
                    OP1_129 => Sibling,
                    OP1_130 => Child,
                    OP1_131 => Parent,
                    OP1_132 => PropertyLength,
                    OP1_143 => Not,
                    _ => {
                        let result = self.emit(
                            pc,
                            Opaque(Instruction::name(opcode, 3)),
                            std::mem::take(&mut args),
                        );
                        if matches!(opcode, OP0_183 | OP0_186) {
                            return Ok(Edge::Stop);
                        }
                        return self.finish(i, f, result);
                    }
                };
                self.def(pc, op, args)
            }
        };
        self.finish(i, f, value)
    }
    fn finish(&mut self, i: &Instruction, f: &mut Frame, value: Value) -> Result<Edge> {
        match i.store {
            Some(0) => f.values.push(value),
            Some(v) => f.write(v, value, i.addr, self)?,
            None => {}
        }
        if let Some(b) = &i.branch {
            let taken = match b.address {
                Some(pc) => Edge::Pc(pc),
                None => Edge::Return(Word(b.returns.context("missing branch target")?)),
            };
            self.tests.insert(
                i.addr,
                Test {
                    value,
                    nonzero: b.condition == 1,
                    taken,
                },
            );
        }
        Ok(Edge::Pc(i.next))
    }
}

/// Stack words popped, and whether one more is addressed in place.
fn consumption(i: &Instruction) -> (usize, bool) {
    let pops = i
        .operands
        .iter()
        .filter(|arg| matches!(arg, Operand::Variable(0)))
        .count()
        + usize::from(matches!(i.opcode, OP0_184 | OP0_185 | VAR_233));
    let peek = matches!(
        i.opcode,
        OP2_4 | OP2_5 | OP1_133 | OP1_134 | OP2_13 | OP1_142 | VAR_233
    ) && dis::literal(&i.operands[0]).is_some_and(|v| v as u8 == 0);
    (pops, peek)
}

// Live stack slots form a suffix. Dead words below it can differ at joins.
fn required_stack(code: &BTreeMap<usize, Instruction>) -> Result<BTreeMap<usize, usize>> {
    let mut pred = BTreeMap::<usize, Vec<usize>>::new();
    let mut need = BTreeMap::new();
    let mut work = VecDeque::new();
    for (&pc, i) in code {
        for to in dis::edges(i) {
            pred.entry(to).or_default().push(pc);
        }
        need.insert(pc, 0usize);
        work.push_front(pc);
    }
    while let Some(pc) = work.pop_front() {
        let i = &code[&pc];
        let (pops, peek) = consumption(i);
        let pushes = usize::from(i.store == Some(0) || i.opcode == VAR_232);
        let live = dis::edges(i).map(|to| need[&to]).max().unwrap_or(0);
        let required = pops + live.saturating_sub(pushes).max(usize::from(peek));
        if required > need[&pc] {
            ensure!(
                required <= code.len(),
                "unbounded stack consumption at {pc}"
            );
            need.insert(pc, required);
            if let Some(previous) = pred.get(&pc) {
                work.extend(previous);
            }
        }
    }
    Ok(need)
}

impl Function {
    pub fn lift(vm: &Vm, story: &[u8], base: usize) -> Result<Self> {
        let routine = Routine::decode(vm, story, base, &mut Vec::new());
        let entry = dis::entry_pc(story, base);
        let defaults = story[base + 1..entry]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| u16::from_be_bytes(b))
            .collect();
        let mut ir = Self {
            entry,
            defaults,
            ..Default::default()
        };
        let live = required_stack(&routine.code)?;
        let mut inputs = BTreeMap::<usize, usize>::from([(entry, 1)]);
        for i in routine.code.values() {
            for to in dis::edges(i) {
                *inputs.entry(to).or_default() += 1;
            }
        }
        let f = Frame {
            locals: story[base] as usize,
            values: (0..story[base]).map(Input).collect(),
        };
        let mut queue = VecDeque::from([(base, entry, f)]);
        let mut joins = BTreeMap::<usize, Frame>::new();
        while let Some((from, mut pc, mut frame)) = queue.pop_front() {
            if inputs[&pc] > 1 {
                let keep = live[&pc].min(frame.values.len() - frame.locals);
                frame.values.drain(frame.locals..frame.values.len() - keep);
                let fresh = !joins.contains_key(&pc);
                let join = joins.entry(pc).or_insert_with(|| Frame {
                    locals: frame.locals,
                    values: frame
                        .values
                        .iter()
                        .map(|_| ir.def(pc, Phi(Vec::new()), vec![]))
                        .collect(),
                });
                ensure!(
                    frame.values.len() == join.values.len(),
                    "inconsistent stack height at {pc}"
                );
                for (&v, arg) in join.values.iter().zip(frame.values) {
                    let Ref(id) = v else { unreachable!() };
                    let expr = ir.defs.get_mut(&id).unwrap();
                    let Phi(edges) = &mut expr.op else {
                        unreachable!()
                    };
                    edges.push(from);
                    expr.args.push(arg);
                }
                if !fresh {
                    continue;
                }
                frame = join.clone();
            }
            let first = pc;
            loop {
                ir.blocks.entry(first).or_default().push(pc);
                let i = &routine.code[&pc];
                let (pops, peek) = consumption(i);
                if frame.values.len() - frame.locals < pops + usize::from(peek) {
                    ir.emit(pc, Opaque("stack_underflow"), vec![]);
                    ir.exits.insert(first, Edge::Stop);
                    break;
                }
                let exit = ir
                    .lower(i, &mut frame)
                    .with_context(|| format!("instruction {pc}"))?;
                if let Edge::Pc(dest) = exit
                    && i.branch.is_none()
                    && inputs[&dest] == 1
                {
                    pc = dest;
                    continue;
                }
                for dest in dis::edges(i) {
                    queue.push_back((pc, dest, frame.clone()));
                }
                ir.exits.insert(first, exit);
                break;
            }
        }
        let idoms = dis::dominators(&routine.code, entry);
        for &pc in ir
            .effects
            .iter()
            .map(|e| &e.pc)
            .chain(ir.blocks.values().filter_map(|b| b.last()))
        {
            let mut at = pc;
            let mut conditions = Vec::new();
            while let Some(&(parent, edge)) = idoms.get(&at) {
                if let Some(nonzero) = edge {
                    conditions.push((parent, nonzero));
                }
                at = parent;
            }
            conditions.reverse();
            if !conditions.is_empty() {
                ir.guards.insert(pc, conditions);
            }
        }
        ir.simplify(BTreeMap::new());
        Ok(ir)
    }

    pub(super) fn simplify(&mut self, mut aliases: BTreeMap<Value, Value>) {
        loop {
            self.substitute(aliases);
            let pruned = self.prune();
            aliases = super::memory::constants(self);
            if !pruned && aliases.is_empty() {
                break;
            }
        }
        (self.control, self.retreats) = super::control::analyze(self);
    }

    fn substitute(&mut self, mut aliases: BTreeMap<Value, Value>) {
        loop {
            let before = aliases.len();
            for (&id, expr) in &mut self.defs {
                if aliases.contains_key(&Ref(id)) {
                    continue;
                }
                for v in &mut expr.args {
                    *v = resolve(*v, &aliases);
                }
                let replaced = if matches!(expr.op, Phi(_)) {
                    let mut others = expr.args.iter().copied().filter(|&v| v != Ref(id));
                    others.next().filter(|&v| others.all(|x| x == v))
                } else {
                    match (&expr.op, expr.args.first()) {
                        (Variable, Some(&Word(v))) if v as u8 >= 16 => Some(Global {
                            slot: v as u8 - 16,
                            at: expr.pc,
                        }),
                        _ => expr.op.fold(&expr.args),
                    }
                };
                if let Some(value) = replaced {
                    aliases.insert(Ref(id), value);
                }
            }
            if before == aliases.len() {
                break;
            }
        }
        let mut pending = Vec::new();
        let mut root = |v: &mut Value| {
            *v = resolve(*v, &aliases);
            pending.push(*v);
        };
        for expr in &mut self.effects {
            expr.args.iter_mut().for_each(&mut root);
            if let (StoreVariable, &[Word(v), value]) = (&expr.op, expr.args.as_slice())
                && v as u8 >= 16
            {
                expr.op = StoreGlobal(v as u8 - 16);
                expr.args = vec![value];
            }
        }
        self.effects
            .retain(|e| !(e.op == StoreVariable && matches!(e.args[0], Word(_))));
        for test in self.tests.values_mut() {
            root(&mut test.value);
        }
        for edge in self.exits.values_mut() {
            if let Edge::Return(v) = edge {
                root(v);
            }
        }
        let mut live = BTreeSet::new();
        while let Some(v) = pending.pop() {
            if let Ref(id) = v
                && live.insert(id)
            {
                pending.extend(&self.defs[&id].args);
            }
        }
        self.defs.retain(|id, _| live.contains(id));
    }

    fn prune(&mut self) -> bool {
        if !self.tests.values().any(|t| matches!(t.value, Word(_))) {
            return false;
        }
        let mut pending = vec![self.entry];
        let mut reachable = BTreeSet::new();
        let mut edges = BTreeSet::new();
        while let Some(block) = pending.pop() {
            if !reachable.insert(block) {
                continue;
            }
            let pc = *self.blocks[&block].last().unwrap();
            if let Some(Test {
                value: Word(value),
                nonzero,
                ..
            }) = self.tests.get(&pc)
                && (*value != 0) == *nonzero
            {
                let taken = self.tests.remove(&pc).unwrap().taken;
                self.exits.insert(block, taken);
            } else if self
                .tests
                .get(&pc)
                .is_some_and(|t| matches!(t.value, Word(_)))
            {
                self.tests.remove(&pc);
            }
            for edge in
                std::iter::once(&self.exits[&block]).chain(self.tests.get(&pc).map(|t| &t.taken))
            {
                if let Edge::Pc(to) = edge {
                    pending.push(*to);
                    edges.insert((pc, *to));
                }
            }
        }
        self.blocks.retain(|b, _| reachable.contains(b));
        self.exits.retain(|b, _| reachable.contains(b));
        let pcs: BTreeSet<_> = self.blocks.values().flatten().copied().collect();
        self.tests.retain(|pc, _| pcs.contains(pc));
        self.effects.retain(|e| pcs.contains(&e.pc));
        self.guards.retain(|pc, guards| {
            guards.retain(|(test, _)| self.tests.contains_key(test));
            pcs.contains(pc) && !guards.is_empty()
        });
        for expr in self.defs.values_mut() {
            if let Phi(pred) = &mut expr.op {
                let mut args = std::mem::take(&mut expr.args).into_iter();
                pred.retain(|&from| {
                    let value = args.next().unwrap();
                    let keep = from < self.entry || edges.contains(&(from, expr.pc));
                    if keep {
                        expr.args.push(value)
                    }
                    keep
                });
            }
        }
        true
    }
}

fn resolve(mut value: Value, aliases: &BTreeMap<Value, Value>) -> Value {
    while let Some(&next) = aliases.get(&value) {
        value = next
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_semantics() {
        for (op, a, b, want) in [
            (Add, 65535, 1, 0),
            (Sub, 0, 2, 65534),
            (Mul, 32769, 2, 2),
            (SignedDiv, 65529, 3, 65534),
            (SignedMod, 65529, 3, 65535),
            (SignedDiv, 32768, 65535, 32768),
            (SignedGt, 0, 65535, 1),
            (SignedLt, 32768, 0, 1),
            (HasBits, 5, 3, 0),
            (And, 5, 3, 1),
            (Or, 5, 3, 7),
        ] {
            assert_eq!(op.fold(&[Word(a), Word(b)]), Some(Word(want)), "{op:?}");
        }
        assert_eq!(SignedDiv.fold(&[Word(1), Word(0)]), None);
        assert_eq!(EqAny.fold(&[Word(3), Word(2), Word(3)]), Some(Word(1)));
        assert_eq!(Not.fold(&[Word(1)]), Some(Word(65534)));
        assert_eq!(Zero.fold(&[Word(0)]), Some(Word(1)));
    }
}
