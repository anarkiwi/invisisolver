//! Evaluate V3 instruction expressions against the pre-instruction state.
use dezorkify::Machine;

type Outcome = (Option<bool>, Option<u16>);

fn scalar(op: &str, args: &[u16]) -> Outcome {
    let Some(&x) = args.first() else {
        return (None, None);
    };
    let y = args.get(1).copied().unwrap_or_default();
    let (a, b) = (x as i16, y as i16);
    let test = |truth| (Some(truth), None);
    let value = |word| (None, Some(word));
    match op {
        "je" => test(args[1..].contains(&x)),
        "jz" => test(x == 0),
        "jl" => test(a < b),
        "jg" => test(a > b),
        "test" => test(x & y == y),
        "inc_chk" => (Some(a.wrapping_add(1) > b), Some(x.wrapping_add(1))),
        "dec_chk" => (Some(a.wrapping_sub(1) < b), Some(x.wrapping_sub(1))),
        "inc" => value(x.wrapping_add(1)),
        "dec" => value(x.wrapping_sub(1)),
        "load" => value(x),
        "store" => value(y),
        "add" => value(x.wrapping_add(y)),
        "sub" => value(x.wrapping_sub(y)),
        "mul" => value(x.wrapping_mul(y)),
        "div" if b != 0 => value(a.wrapping_div(b) as u16),
        "mod" if b != 0 => value(a.wrapping_rem(b) as u16),
        "and" => value(x & y),
        "or" => value(x | y),
        "not" => value(!x),
        _ => (None, None),
    }
}

pub(super) fn evaluate(op: &str, args: &[u16], m: &Machine) -> Outcome {
    let memory = m.memory();
    let word = |at: u16| {
        let start = usize::from(at);
        Some(u16::from_be_bytes(
            memory.get(start..start + 2)?.try_into().ok()?,
        ))
    };
    match (op, args) {
        ("loadb", &[base, i]) => (
            None,
            memory
                .get(usize::from(base.wrapping_add(i)))
                .copied()
                .map(u16::from),
        ),
        ("loadw", &[base, i]) => (None, word(base.wrapping_add(i.wrapping_mul(2)))),
        ("test_attr", &[id, attr]) => (Some(m.objects().attribute(id, attr)), None),
        ("jin", &[id, parent]) => (Some(m.objects().parent(id) == parent), None),
        ("get_parent", &[id]) => (None, Some(m.objects().parent(id))),
        ("get_child" | "get_sibling", &[id]) => {
            let next = if op == "get_child" {
                m.objects().child(id)
            } else {
                m.objects().sibling(id)
            };
            (Some(next != 0), Some(next))
        }
        ("get_prop", &[0, _]) => (None, Some(0)),
        ("get_prop", &[id, n @ 1..=31]) => {
            let result = match m.objects().property(id, n as u8) {
                Some(&[hi, lo, ..]) => Some(u16::from_be_bytes([hi, lo])),
                Some(&[v]) => Some(u16::from(v)),
                _ => word(10).and_then(|base| word(base.checked_add(2 * (n - 1))?)),
            };
            (None, result)
        }
        _ => scalar(op, args),
    }
}

#[cfg(test)]
mod tests {
    use super::{evaluate, scalar};
    use dezorkify::{Config, Machine, Program, Story};

    #[test]
    fn memory_links_and_default_properties() {
        let mut story = vec![0u8; 0x500];
        story[0] = 3;
        for (at, word) in [
            (4, 0x400u16),
            (6, 0x40),
            (8, 0x4f0),
            (10, 0x80),
            (12, 0x200),
            (14, 0x400),
            (0x80, 0x1234),
        ] {
            story[at..at + 2].copy_from_slice(&word.to_be_bytes());
        }
        story[0xbe..0xc7].copy_from_slice(&[0x80, 0, 0, 0, 0, 0, 2, 0, 0xd0]);
        story[0xc7..0xd0].copy_from_slice(&[0, 0, 0, 0, 1, 0, 0, 0, 0xd7]);
        story[0xd0..0xd7].copy_from_slice(&[0, 0x25, 3, 4, 2, 9, 0]);
        let m = Machine::new(Program::new(Story::new(story).unwrap()), Config::default());
        let eval = |op, args: &[u16]| evaluate(op, args, &m);
        assert_eq!(eval("test_attr", &[1, 0]).0, Some(true));
        assert_eq!(eval("get_child", &[1]), (Some(true), Some(2)));
        assert_eq!(eval("get_sibling", &[2]), (Some(false), Some(0)));
        assert_eq!(eval("jin", &[2, 1]).0, Some(true));
        assert_eq!(eval("get_parent", &[2]).1, Some(1));
        assert_eq!(eval("get_prop", &[1, 5]).1, Some(0x304));
        assert_eq!(eval("get_prop", &[1, 2]).1, Some(9));
        assert_eq!(eval("get_prop", &[1, 1]).1, Some(0x1234));
        assert_eq!(eval("loadw", &[0x7e, 1]).1, Some(0x1234));
        assert_eq!(eval("loadb", &[0x80, 1]).1, Some(0x34));
    }

    #[test]
    fn comparisons_use_signed_words_after_mutation() {
        assert_eq!(scalar("inc_chk", &[0x7fff, 0]), (Some(false), Some(0x8000)));
        assert_eq!(scalar("dec_chk", &[0, 0]), (Some(true), Some(0xffff)));
        assert_eq!(scalar("jl", &[0xffff, 0]).0, Some(true));
        assert_eq!(scalar("jg", &[0, 0xffff]).0, Some(true));
        assert_eq!(scalar("je", &[7, 1, 3, 7]).0, Some(true));
        assert_eq!(scalar("jz", &[1]).0, Some(false));
        assert_eq!(scalar("test", &[5, 3]).0, Some(false));
    }

    #[test]
    fn arithmetic_wraps_and_rejects_undefined_results() {
        for (op, expected) in [
            ("add", 1),
            ("sub", 65531),
            ("mul", 65530),
            ("div", 0),
            ("mod", 65534),
            ("and", 2),
            ("or", 65535),
            ("not", 1),
            ("load", 65534),
            ("store", 3),
            ("inc", 65535),
            ("dec", 65533),
        ] {
            assert_eq!(scalar(op, &[65534, 3]).1, Some(expected), "{op}");
        }
        assert_eq!(scalar("div", &[0x8000, 0xffff]).1, Some(0x8000));
        assert_eq!(scalar("div", &[1, 0]), (None, None));
        assert_eq!(scalar("random", &[3]), (None, None));
    }
}
