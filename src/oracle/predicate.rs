//! Oracle observations at a command boundary.
use crate::{
    goal::{Compare, Expr, Test, View, global},
    objects,
    vm::Vm,
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Predicate {
    Goal(Test),
    Within(u16, u16),
    Contents(u16, Compare, i16),
    Status(String),
    Key,
    EqualGlobals(u8, u8),
    EqualProperties((u16, u8), (u16, u8)),
    Byte(usize, u8),
    Word(usize, u16),
    All(Vec<Self>),
    Any(Vec<Self>),
    Not(Box<Self>),
}

impl Predicate {
    pub(super) fn parse(expr: &Expr, story: &[u8], vm: &Vm) -> Result<Self> {
        let list = |items: &[Expr]| {
            ensure!(!items.is_empty(), "empty all or any");
            items
                .iter()
                .map(|item| Self::parse(item, story, vm))
                .collect()
        };
        let spec = match expr {
            Expr::All { all } => return Ok(Self::All(list(all)?)),
            Expr::Any { any } => return Ok(Self::Any(list(any)?)),
            Expr::Not { not } => return Ok(Self::Not(Box::new(Self::parse(not, story, vm)?))),
            Expr::Atom(spec) => spec,
        };
        if spec == "key" {
            return Ok(Self::Key);
        }
        if let Some(text) = spec.strip_prefix("status=") {
            ensure!(!text.is_empty(), "empty status predicate");
            return Ok(Self::Status(text.into()));
        }
        if let Some(field) = spec.strip_prefix("contents:") {
            let (name, rest) = field.split_at(
                field
                    .find(['=', '!', '<', '>'])
                    .context("expected contents:OBJECT=COUNT")?,
            );
            let (op, n) = Compare::parse(rest).context("invalid contents comparison")?;
            let n = n.trim().parse::<i16>()?;
            ensure!(n >= 0, "negative contents count");
            return Ok(Self::Contents(objects::resolve(name, vm)?, op, n));
        }
        if let Some(names) = spec.strip_prefix("within=") {
            let (object, holder) = names
                .split_once(':')
                .context("expected within=OBJECT:HOLDER")?;
            return Ok(Self::Within(
                objects::resolve(object, vm)?,
                objects::resolve(holder, vm)?,
            ));
        }
        if let Some((lhs, rhs)) = spec.split_once('=') {
            let pair = |prefix: &str| {
                lhs.trim()
                    .strip_prefix(prefix)
                    .zip(rhs.trim().strip_prefix(prefix))
            };
            if let Some((a, b)) = pair("global:") {
                let (a, b): (u8, u8) = (a.parse()?, b.parse()?);
                ensure!(a < 240 && b < 240, "expected globals below 240");
                return Ok(Self::EqualGlobals(a, b));
            }
            if let Some((a, b)) = pair("property:") {
                let property = |field: &str| -> Result<_> {
                    let (object, number) = field
                        .rsplit_once(':')
                        .context("expected property:OBJECT:NUMBER")?;
                    let id = objects::resolve(object, vm)?;
                    let number = number.parse()?;
                    ensure!(
                        objects::property(vm.memory(), id, number).is_some(),
                        "{object} has no numeric property {number}"
                    );
                    Ok((id, number))
                };
                return Ok(Self::EqualProperties(property(a)?, property(b)?));
            }
        }
        if let Some((kind @ ("byte" | "word"), field)) = spec.split_once(':') {
            let (at, value) = field.split_once('=').context("expected ADDRESS=VALUE")?;
            let at = usize::from(at.parse::<u16>().context("expected a decimal address")?);
            let width = if kind == "byte" { 1 } else { 2 };
            ensure!(at + width <= vm.memory().len(), "address outside the story");
            return Ok(if kind == "byte" {
                Self::Byte(at, value.parse().context("expected a decimal byte")?)
            } else {
                Self::Word(at, value.parse().context("expected a decimal word")?)
            });
        }
        Ok(Self::Goal(Test::atom(spec, story, vm)?))
    }

    pub(super) fn holds(&self, view: &View) -> bool {
        let mem = view.vm.memory();
        match self {
            Self::Goal(test) => test.holds(view),
            Self::Contents(holder, op, n) => {
                let count = (1..=view.vm.game.objects())
                    .filter(|&id| objects::parent(mem, id) == *holder)
                    .count();
                op.holds(count as i16, *n)
            }
            Self::Within(object, holder) => {
                let mut id = *object;
                let limit = view.vm.game.objects();
                for _ in 0..limit {
                    if id == 0 || id > limit {
                        return false;
                    }
                    id = objects::parent(mem, id);
                    if id == *holder {
                        return true;
                    }
                }
                false
            }
            Self::Status(text) => view.vm.status().contains(text),
            Self::Key => view.vm.asks_key(),
            Self::EqualGlobals(a, b) => global(mem, *a) == global(mem, *b),
            Self::EqualProperties((a, i), (b, j)) => objects::property(mem, *a, *i)
                .zip(objects::property(mem, *b, *j))
                .is_some_and(|(x, y)| x == y),
            Self::Byte(at, value) => mem.get(*at) == Some(value),
            Self::Word(at, value) => mem.get(*at..*at + 2) == Some(&value.to_be_bytes()[..]),
            Self::All(items) => items.iter().all(|item| item.holds(view)),
            Self::Any(items) => items.iter().any(|item| item.holds(view)),
            Self::Not(item) => !item.holds(view),
        }
    }

    pub(super) fn addresses(&self, watch: &mut BTreeSet<usize>) {
        match self {
            Self::Goal(test) => test.addresses(watch),
            Self::All(items) | Self::Any(items) => {
                items.iter().for_each(|item| item.addresses(watch))
            }
            Self::Not(item) => item.addresses(watch),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::boot;
    use std::fs;

    #[test]
    #[ignore = "requires fixtures"]
    fn mixed_predicates_observe_nested_objects_and_collect_all_pcs() -> Result<()> {
        let story = fs::read("target/world.z3")?;
        let vm = boot(&story, 1)?;
        let expr = serde_json::from_str(
            r#"{"all":["within=coin:Vault","within=coin:pouch",
            {"not":"in=coin:Vault"},{"not":"within=coin:coin"},"byte:0=3",
            {"any":["pc=1a","pc=2b"]},{"not":"pc=3c"}]}"#,
        )?;
        let pred = Predicate::parse(&expr, &story, &vm)?;
        let mut watch = BTreeSet::new();
        pred.addresses(&mut watch);
        assert_eq!(watch, BTreeSet::from([0x1a, 0x2b, 0x3c]));
        let holds = |visited: &BTreeSet<usize>| {
            pred.holds(&View {
                vm: &vm,
                visited,
                text: "",
                ended: false,
            })
        };
        assert!(holds(&BTreeSet::from([0x2b])));
        assert!(!holds(&watch));
        for atom in [
            "status=",
            "byte:0=256",
            "word:65535=0",
            "word:0=65536",
            "byte:0x10=0",
            "within=coin:",
            "global:0=global:240",
            "property:coin:3=property:pouch:4",
        ] {
            assert!(Predicate::parse(&Expr::Atom(atom.into()), &story, &vm).is_err());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn numeric_fields_are_compared_at_the_current_step() -> Result<()> {
        let story = fs::read("target/zork1.z3")?;
        let vm = boot(&story, 1)?;
        let expr = serde_json::from_str(
            r##"{"all":["property:sword:15=property:#79:10",{"not":"property:#227:15=property:#227:12"}]}"##,
        )?;
        assert!(Predicate::parse(&expr, &story, &vm)?.holds(&View {
            vm: &vm,
            visited: &BTreeSet::new(),
            text: "",
            ended: false
        }));
        Ok(())
    }

    #[test]
    #[ignore = "requires fixtures"]
    fn upper_window_and_key_prompt() -> Result<()> {
        let story = fs::read("target/windows.z5")?;
        let mut vm = boot(&story, 1)?;
        let expr = serde_json::from_str(
            r#"{"all":["word:2=1","status=Ticks 0",{"not":"global:0=global:1"},"key"]}"#,
        )?;
        let pred = Predicate::parse(&expr, &story, &vm)?;
        let visited = BTreeSet::new();
        let holds = |vm: &Vm| {
            pred.holds(&View {
                vm,
                visited: &visited,
                text: "",
                ended: false,
            })
        };
        vm.run(&visited)?;
        assert!(!holds(&vm));
        vm.line("key")?;
        vm.run(&visited)?;
        assert!(holds(&vm));
        Ok(())
    }
}
