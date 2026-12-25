//! Intraprocedural memory SSA. Version zero is memory on entry.
use super::ssa::{Edge, Expr, Function, Op, Value as Atom, Value::Word};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Cell {
    Global(u8),
    /// Any global, reached through a computed variable number.
    Variables,
    Attribute(Atom, Atom),
    Property(Atom, Atom),
    PropertyLayout,
    Links,
    Table {
        base: Atom,
        index: Atom,
        width: u16,
    },
    All,
}

impl Cell {
    fn of(e: &Expr) -> Option<Self> {
        use Op::*;
        let a = &e.args;
        Some(match e.op {
            StoreGlobal(slot) => Self::Global(slot),
            Variable | StoreVariable => Self::Variables,
            Attribute | SetAttribute | ClearAttribute => Self::Attribute(a[0], a[1]),
            Property | StoreProperty => Self::Property(a[0], a[1]),
            PropertyLength | PropertyAddress | NextProperty => Self::PropertyLayout,
            Move | Remove | Parent | Child | Sibling | Inside => Self::Links,
            WordAt | ByteAt | StoreByte | StoreWord => Self::Table {
                base: a[0],
                index: a[1],
                width: if matches!(e.op, WordAt | StoreWord) {
                    2
                } else {
                    1
                },
            },
            // An active memory output stream can route printed bytes to RAM.
            Call | InputLine | Output | Opaque(_) => Self::All,
            _ => return None,
        })
    }

    fn aliases(self, other: Self) -> bool {
        use Cell::*;
        let compatible = |x, y| !matches!((x,y),(Word(a),Word(b)) if a!=b);
        match (self, other) {
            (
                Table {
                    base: Word(a),
                    index: Word(i),
                    width: m,
                },
                Table {
                    base: Word(b),
                    index: Word(j),
                    width: n,
                },
            ) => {
                let x = a.wrapping_add(i.wrapping_mul(m));
                let y = b.wrapping_add(j.wrapping_mul(n));
                x.wrapping_sub(y) < n || y.wrapping_sub(x) < m
            }
            (All | Table { .. }, _) | (_, All | Table { .. }) => true,
            (Global(x), Global(y)) => x == y,
            (Global(_), Variables) | (Variables, Global(_)) => true,
            (Attribute(a, i), Attribute(b, j)) => compatible(a, b) && compatible(i, j),
            // Objects can share a property table.
            (Property(_, i), Property(_, j)) => compatible(i, j),
            (PropertyLayout, Property(..)) | (Property(..), PropertyLayout) => true,
            _ => self == other,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Version {
    Entry,
    Phi {
        block: usize,
        inputs: Vec<(Option<usize>, usize)>,
    },
    Write {
        pc: usize,
        effect: usize,
        cell: Cell,
        input: usize,
    },
}

fn clobbers(versions: &[Version], version: usize, cell: Cell) -> BTreeSet<usize> {
    let mut pending = vec![version];
    let mut seen = BTreeSet::new();
    let mut result = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        match &versions[id] {
            Version::Phi { inputs, .. } => pending.extend(inputs.iter().map(|p| p.1)),
            Version::Write {
                cell: dst, input, ..
            } if !cell.aliases(*dst) => pending.push(*input),
            _ => {
                result.insert(id);
            }
        }
    }
    result
}

fn loads(f: &Function) -> BTreeMap<usize, BTreeSet<Cell>> {
    let mut reads = BTreeMap::<usize, BTreeSet<Cell>>::new();
    for e in f.defs.values() {
        if let Some(cell) = Cell::of(e) {
            reads.entry(e.pc).or_default().insert(cell);
        }
    }
    let mut capture = |arg: &Atom| {
        if let Atom::Global { slot, at } = *arg {
            reads.entry(at).or_default().insert(Cell::Global(slot));
        }
    };
    for e in f.defs.values().chain(&f.effects) {
        e.args.iter().for_each(&mut capture);
    }
    for test in f.tests.values() {
        capture(&test.value)
    }
    for edge in f.exits.values().chain(f.tests.values().map(|t| &t.taken)) {
        if let Edge::Return(v) = edge {
            capture(v)
        }
    }
    reads
}

type Reads = Vec<(usize, Cell, usize)>;

fn versions(f: &Function) -> (Vec<Version>, Reads) {
    let mut incoming = BTreeMap::from([(f.entry, 1usize)]);
    for edge in f.exits.values().chain(f.tests.values().map(|t| &t.taken)) {
        if let Edge::Pc(to) = edge {
            *incoming.entry(*to).or_default() += 1;
        }
    }
    let mut writes = BTreeMap::<usize, Vec<_>>::new();
    for (id, e) in f.effects.iter().enumerate() {
        if let Some(cell) = Cell::of(e) {
            writes.entry(e.pc).or_default().push((id, cell));
        }
    }
    let mut reads = loads(f);
    let mut uses = Vec::new();
    let mut versions = vec![Version::Entry];
    let mut joins = BTreeMap::new();
    let mut work = VecDeque::from([(f.entry, None, 0)]);
    while let Some((block, from, mut version)) = work.pop_front() {
        if incoming[&block] > 1 {
            let id = *joins.entry(block).or_insert_with(|| {
                versions.push(Version::Phi {
                    block,
                    inputs: Vec::new(),
                });
                versions.len() - 1
            });
            let Version::Phi { inputs, .. } = &mut versions[id] else {
                unreachable!()
            };
            inputs.push((from, version));
            if inputs.len() > 1 {
                continue;
            }
            version = id;
        }
        let pcs = &f.blocks[&block];
        for &pc in pcs {
            if let Some(cells) = reads.remove(&pc) {
                uses.extend(cells.into_iter().map(|cell| (pc, cell, version)));
            }
            if let Some(effects) = writes.get(&pc) {
                for &(effect, cell) in effects {
                    versions.push(Version::Write {
                        pc,
                        effect,
                        cell,
                        input: version,
                    });
                    version = versions.len() - 1;
                }
            }
        }
        let last = pcs.last().unwrap();
        let taken = f.tests.get(last).map(|t| &t.taken);
        for edge in [Some(&f.exits[&block]), taken].into_iter().flatten() {
            if let Edge::Pc(to) = edge {
                work.push_back((*to, Some(*last), version));
            }
        }
    }
    (versions, uses)
}

pub(super) fn reaching_globals(f: &Function) -> BTreeMap<(usize, u8), &Expr> {
    let (versions, uses) = versions(f);
    uses.into_iter()
        .filter_map(|(at, cell, version)| {
            let Cell::Global(slot) = cell else {
                return None;
            };
            let mut reaching = clobbers(&versions, version, cell).into_iter();
            let Version::Write {
                effect, cell: dst, ..
            } = versions[reaching.next()?]
            else {
                return None;
            };
            (reaching.next().is_none() && dst == cell).then_some(((at, slot), &f.effects[effect]))
        })
        .collect()
}

pub(super) fn constants(f: &Function) -> BTreeMap<Atom, Atom> {
    if !f
        .effects
        .iter()
        .any(|e| matches!(e.op, Op::StoreGlobal(_)) && matches!(e.args[0], Word(_)))
    {
        return BTreeMap::new();
    }
    let (versions, uses) = versions(f);
    uses.into_iter()
        .filter_map(|(at, cell, version)| {
            let Cell::Global(slot) = cell else {
                return None;
            };
            let mut values = clobbers(&versions, version, cell).into_iter().map(|id| {
                let Version::Write {
                    effect, cell: dst, ..
                } = versions[id]
                else {
                    return None;
                };
                let Word(value) = f.effects[effect].args.first().copied()? else {
                    return None;
                };
                (dst == cell).then_some(value)
            });
            let value = values.next()??;
            values
                .all(|v| v == Some(value))
                .then_some((Atom::Global { slot, at }, Word(value)))
        })
        .collect()
}

pub(super) fn analyze(f: &Function) -> Value {
    let (versions, uses) = versions(f);
    let reads = uses
        .into_iter()
        .map(|(pc, cell, version)| {
            json!({
                "pc":pc,"cell":cell,"version":version,"clobbers":clobbers(&versions,version,cell)
            })
        })
        .collect::<Vec<_>>();
    json!({"versions":versions,"reads":reads})
}

#[cfg(test)]
mod tests {
    use super::super::ssa::Test;
    use super::*;

    fn expr(pc: usize, op: Op, args: &[Atom]) -> Expr {
        Expr {
            pc,
            op,
            args: args.to_vec(),
        }
    }

    fn branch(pc: usize) -> Test {
        Test {
            value: Atom::Input(0),
            nonzero: true,
            taken: Edge::Pc(pc),
        }
    }

    #[test]
    fn conditional_global_overwrite() {
        let f = Function {
            entry: 10,
            blocks: BTreeMap::from([
                (10, vec![10]),
                (11, vec![11]),
                (12, vec![12]),
                (13, vec![13, 14]),
            ]),
            tests: BTreeMap::from([(10, branch(12))]),
            exits: BTreeMap::from([
                (10, Edge::Pc(11)),
                (11, Edge::Pc(13)),
                (12, Edge::Pc(13)),
                (13, Edge::Return(Atom::Global { slot: 3, at: 13 })),
            ]),
            effects: vec![
                expr(11, Op::StoreGlobal(3), &[Word(1)]),
                expr(12, Op::StoreGlobal(4), &[Word(2)]),
                expr(14, Op::StoreGlobal(3), &[Word(3)]),
            ],
            ..Function::default()
        };
        let report = analyze(&f);
        let read = &report["reads"][0];
        assert_eq!(read["pc"], 13);
        assert_eq!(read["clobbers"], json!([0, 1]));
        assert_eq!(
            report["versions"][3]["phi"]["inputs"],
            json!([[11, 1], [12, 2]])
        );
        assert_eq!(report["versions"][4]["write"]["input"], read["version"]);
    }

    #[test]
    fn loop_and_call_barrier() {
        let f = Function {
            entry: 10,
            blocks: BTreeMap::from([(10, vec![10, 11, 12, 13, 14, 15])]),
            exits: BTreeMap::from([(10, Edge::Return(Atom::Ref(0)))]),
            tests: BTreeMap::from([(15, branch(10))]),
            effects: vec![
                expr(11, Op::Call, &[Atom::Input(0)]),
                expr(13, Op::SetAttribute, &[Atom::Input(1), Word(2)]),
                expr(14, Op::ClearAttribute, &[Word(7), Word(1)]),
            ],
            defs: BTreeMap::from([
                (0, expr(10, Op::Attribute, &[Word(7), Word(2)])),
                (1, expr(12, Op::Property, &[Word(7), Word(2)])),
            ]),
            ..Function::default()
        };
        let report = analyze(&f);
        assert_eq!(
            report["versions"][1]["phi"]["inputs"],
            json!([[null, 0], [15, 4]])
        );
        assert_eq!(report["reads"][0]["clobbers"], json!([0, 3]));
        assert_eq!(report["reads"][1]["clobbers"], json!([2]));
        assert_eq!(report["versions"][2]["write"]["cell"], "all");
    }

    #[test]
    fn byte_overlap_and_unknown_layout() {
        let table = |base, index, width| Cell::Table {
            base: Word(base),
            index,
            width,
        };
        let word = table(104, Word(u16::MAX), 2);
        assert!(word.aliases(table(100, Word(3), 1)));
        assert!(!word.aliases(table(100, Word(4), 1)));
        assert!(word.aliases(table(104, Atom::Input(0), 1)));
        assert!(word.aliases(Cell::Global(0)));
        assert!(Cell::Global(3).aliases(Cell::Variables));
        assert!(!Cell::Links.aliases(Cell::Variables));
        assert!(Cell::Property(Word(1), Word(2)).aliases(Cell::Property(Word(3), Word(2))));
    }
}
