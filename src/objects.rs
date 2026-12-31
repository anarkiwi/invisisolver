//! Objects in the memory of a story of any version.
use crate::vm::Vm;
use anyhow::{Context, Result, ensure};

pub(crate) fn word(mem: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([mem[at], mem[at + 1]])
}

fn wide(mem: &[u8]) -> bool {
    mem[0] > 3
}

/// Bytes of attributes in an object entry.
fn flags(mem: &[u8]) -> usize {
    if wide(mem) { 6 } else { 4 }
}

fn entry(mem: &[u8], id: u16) -> usize {
    let (defaults, size) = if wide(mem) { (126, 14) } else { (62, 9) };
    usize::from(word(mem, 10)) + defaults + size * (usize::from(id) - 1)
}

fn table(mem: &[u8], id: u16) -> usize {
    let size = if wide(mem) { 12 } else { 7 };
    word(mem, entry(mem, id) + size).into()
}

/// Where the entries of all objects are.
pub(crate) fn entries(mem: &[u8]) -> std::ops::Range<usize> {
    entry(mem, 1)..entry(mem, count(mem) + 1)
}

/// The address of the first global.
pub(crate) fn globals(mem: &[u8]) -> usize {
    word(mem, 12).into()
}

/// The entries end where the first property table starts.
pub(crate) fn count(mem: &[u8]) -> u16 {
    let (mut id, mut end) = (0, usize::MAX);
    while entry(mem, id + 1) < end {
        id += 1;
        end = end.min(table(mem, id));
    }
    id
}

pub(crate) fn child_address(mem: &[u8], id: u16) -> usize {
    entry(mem, id) + if wide(mem) { 10 } else { 6 }
}

pub(crate) fn parent_address(mem: &[u8], id: u16) -> usize {
    entry(mem, id) + flags(mem)
}

pub(crate) fn parent(mem: &[u8], id: u16) -> u16 {
    if id == 0 {
        return 0;
    }
    let at = parent_address(mem, id);
    if wide(mem) {
        word(mem, at)
    } else {
        mem[at].into()
    }
}

pub(crate) fn flag_byte(mem: &[u8], id: u16, bit: u8) -> usize {
    entry(mem, id) + usize::from(bit / 8)
}

pub(crate) fn flag_object(mem: &[u8], byte: usize, bit: u8, count: u16) -> Option<u16> {
    if bit >= attributes(mem) {
        return None;
    }
    let offset = byte.checked_sub(flag_byte(mem, 1, bit))?;
    let size = entry(mem, 2) - entry(mem, 1);
    let id = u16::try_from(1 + offset / size).ok()?;
    (id <= count && offset.is_multiple_of(size)).then_some(id)
}

pub(crate) fn flag(mem: &[u8], id: u16, bit: u8) -> bool {
    mem[flag_byte(mem, id, bit)] & (128 >> (bit % 8)) != 0
}

/// Changes of attributes between two memories.
pub(crate) fn flipped<'a>(
    old: &'a [u8],
    new: &'a [u8],
    id: u16,
) -> impl Iterator<Item = (u8, bool)> + 'a {
    let at = entry(new, id);
    let same = old[at..at + flags(new)] == new[at..at + flags(new)];
    let bits = if same { 0 } else { attributes(new) };
    (0..bits)
        .map(move |bit| (bit, flag(new, id, bit)))
        .filter(move |&(bit, now)| flag(old, id, bit) != now)
}

/// The number of attributes an object has.
pub(crate) fn attributes(mem: &[u8]) -> u8 {
    8 * flags(mem) as u8
}

/// A property that is one or two bytes long, as a signed word.
pub(crate) fn property(mem: &[u8], id: u16, number: u8) -> Option<i16> {
    let at = table(mem, id);
    let mut data = &mem[at + 1 + 2 * usize::from(mem[at])..];
    loop {
        let (&header, mut rest) = data.split_first()?;
        if header == 0 {
            return None;
        }
        let (found, size) = if !wide(mem) {
            (header & 31, 1 + usize::from(header >> 5))
        } else if header & 128 == 0 {
            (header & 63, 1 + usize::from(header >> 6))
        } else {
            let (&length, after) = rest.split_first()?;
            rest = after;
            (header & 63, (usize::from(length & 63) + 63) % 64 + 1)
        };
        let (value, next) = rest.split_at_checked(size)?;
        if found == number {
            return match *value {
                [byte] => Some(byte.into()),
                [high, low] => Some(i16::from_be_bytes([high, low])),
                _ => None,
            };
        }
        data = next;
    }
}

/// The room an object is in, which is its outermost holder below the object that has all rooms.
pub(crate) fn room(mem: &[u8], id: u16) -> u16 {
    let mut chain = [0, 0, id];
    for _ in 0..count(mem) {
        let next = parent(mem, chain[2]);
        if next == 0 {
            break;
        }
        chain = [chain[1], chain[2], next];
    }
    chain[1]
}

/// Find the object with a name, or with the number after #.
pub(crate) fn resolve(name: &str, vm: &Vm) -> Result<u16> {
    let count = count(vm.memory());
    let name = name.trim();
    ensure!(!name.is_empty(), "missing object name");
    if let Some(id) = name.strip_prefix('#') {
        let id = id.parse().context("expected an object number")?;
        ensure!((1..=count).contains(&id), "unknown object {name}");
        return Ok(id);
    }
    let named = |same: &dyn Fn(&str) -> bool| -> Vec<u16> {
        let ids = (1..=count).filter(|&id| same(&vm.name(id)));
        ids.take(2).collect()
    };
    match named(&|n| n.eq_ignore_ascii_case(name))[..] {
        [id] => Ok(id),
        [] => anyhow::bail!("unknown object {name}"),
        _ => match named(&|n| n == name)[..] {
            [id] => Ok(id),
            _ => anyhow::bail!("ambiguous object {name}"),
        },
    }
}
