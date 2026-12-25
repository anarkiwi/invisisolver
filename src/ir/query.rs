//! Queries shared by the planner and compatibility reports.
use super::*;
use crate::relations::Attribute;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Global(u8),
    Object(u8),
}

pub(crate) struct Analysis {
    functions: Program,
    summaries: BTreeMap<usize, Summary>,
    actor_moves: BTreeMap<usize, (u8, u8)>,
    inserts: BTreeMap<usize, (u8, Destination)>,
    opaque: BTreeMap<usize, String>,
}

impl Analysis {
    pub fn new(vm: &Vm, story: &[u8], handlers: &[usize]) -> Result<Self> {
        let (functions, opaque) = program(vm, story, handlers, &Targets::default(), false)?;
        let summaries = summarize(&functions, &opaque, &Targets::default());
        let inserts = functions
            .values()
            .flat_map(|f| &f.effects)
            .filter_map(|e| {
                let (Op::Move, [Atom::Global { slot, .. }, to]) = (&e.op, e.args.as_slice()) else {
                    return None;
                };
                let dest = match *to {
                    Atom::Global { slot, .. } => Destination::Global(slot),
                    Atom::Word(n) => Destination::Object(n.try_into().ok()?),
                    _ => return None,
                };
                Some((e.pc, (*slot, dest)))
            })
            .collect();
        let actor_moves = functions
            .values()
            .flat_map(|f| &f.effects)
            .filter_map(|e| {
                let (Op::Move, [Atom::Word(id), Atom::Global { slot, .. }]) =
                    (&e.op, e.args.as_slice())
                else {
                    return None;
                };
                Some((e.pc, (u8::try_from(*id).ok()?, *slot)))
            })
            .collect();
        Ok(Self {
            actor_moves,
            functions,
            summaries,
            inserts,
            opaque,
        })
    }

    pub fn insertions(&self, base: usize) -> impl Iterator<Item = (u8, Destination)> + '_ {
        self.summaries
            .get(&base)
            .into_iter()
            .flat_map(|s| &s.moves)
            .filter_map(|pc| self.inserts.get(pc).copied())
    }

    pub fn writers(&self, base: usize, transitive: bool) -> BTreeSet<Writer> {
        writers(&self.functions, base, transitive)
    }

    pub fn actor_moves(&self, base: usize, actor: u8) -> impl Iterator<Item = u8> + '_ {
        self.summaries
            .get(&base)
            .into_iter()
            .flat_map(|s| &s.moves)
            .filter_map(move |pc| {
                self.actor_moves
                    .get(pc)
                    .and_then(|&(id, slot)| (id == actor).then_some(slot))
            })
    }

    pub fn routines(&self) -> impl Iterator<Item = usize> + '_ {
        self.functions.keys().chain(self.opaque.keys()).copied()
    }

    pub fn report(&self) -> Value {
        let mut rows = BTreeMap::new();
        for (&base, s) in &self.summaries {
            let callees = s.calls.values().flatten().collect::<BTreeSet<_>>();
            rows.insert(
                base,
                json!({"callees":callees,"globals":s.globals,"moves":s.moves,"unknown":s.unknown}),
            );
        }
        for (&base, reason) in &self.opaque {
            rows.insert(
                base,
                json!({"callees":[],"globals":[],"moves":[],"unknown":[base],"opaque":reason}),
            );
        }
        json!(rows)
    }
}

pub(crate) fn destinations(
    story: &[u8],
    vm: &Vm,
    base: usize,
    count: usize,
) -> Vec<(u8, Vec<Attribute>)> {
    if base < usize::from(u16::from_be_bytes([story[4], story[5]])) {
        return Vec::new();
    }
    let Ok((functions, _)) = program(vm, story, &[base], &Targets::default(), false) else {
        return Vec::new();
    };
    let Some(f) = functions.get(&base) else {
        return Vec::new();
    };
    f.exits
        .iter()
        .filter_map(|(block, edge)| {
            let Edge::Return(Atom::Word(to @ 2..)) = edge else {
                return None;
            };
            let pc = *f.blocks[block].last()?;
            let guards = attributes(f, pc)
                .filter_map(|(object, attr, set)| {
                    let Atom::Word(n) = object else { return None };
                    let id = u8::try_from(n).ok()?;
                    if id == 0 || usize::from(id) >= count {
                        return None;
                    }
                    Some(Attribute {
                        id,
                        mask: bit(attr)?,
                        set,
                    })
                })
                .collect();
            Some((u8::try_from(*to).ok()?, guards))
        })
        .collect()
}
