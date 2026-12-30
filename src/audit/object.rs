//! V3 object instructions on the shadow machine's memory.
use super::Memory;
use crate::objects;
use anyhow::{Context, Result, bail, ensure};

const PARENT: usize = 4;
const SIBLING: usize = 5;
const CHILD: usize = 6;

fn field(mem: &[u8], id: u16, offset: usize) -> usize {
    (usize::from(objects::word(mem, 10)) + 62 + 9 * (usize::from(id) - 1) + offset) & 0xffff
}

fn byte(mem: &[u8], at: usize) -> Result<u8> {
    ensure!(
        u16::try_from(at).is_ok(),
        "object byte outside address window"
    );
    mem.get(at).copied().context("object byte outside memory")
}

fn word(mem: &[u8], at: usize) -> Result<u16> {
    ensure!(
        at < usize::from(u16::MAX) && at + 1 < mem.len(),
        "object word outside memory"
    );
    Ok(objects::word(mem, at))
}

fn relative(mem: &[u8], id: u16, offset: usize) -> Result<u16> {
    if id == 0 {
        return Ok(0);
    }
    Ok(byte(mem, field(mem, id, offset))?.into())
}

fn remove(mem: &mut Memory, id: u16) -> Result<()> {
    let parent = relative(mem, id, PARENT)?;
    if parent == 0 {
        return Ok(());
    }
    let next = byte(mem, field(mem, id, SIBLING))?;
    let mut link = field(mem, parent, CHILD);
    for _ in 0..=u8::MAX {
        let child = u16::from(byte(mem, link)?);
        if child == id || child == 0 {
            if child == id {
                mem.byte(link, next)?;
            }
            mem.byte(field(mem, id, PARENT), 0)?;
            return mem.byte(field(mem, id, SIBLING), 0);
        }
        link = field(mem, child, SIBLING);
    }
    bail!("cyclic sibling list")
}

fn property(mem: &mut Memory, op: &str, id: u16, number: u16, value: u16) -> Result<u16> {
    let table = usize::from(word(mem, field(mem, id, 7))?);
    let mut at = table + 1 + 2 * usize::from(byte(mem, table)?);
    for _ in 0..=31 {
        let header = byte(mem, at)?;
        let found = u16::from(header & 31);
        if op == "get_next_prop" && number == 0 {
            return Ok(found);
        }
        let data = (at + 1) & 0xffff;
        let size = usize::from(header >> 5) + 1;
        at = data + size;
        if found > number {
            continue;
        }
        if found == 0 || found != number {
            return match op {
                "get_prop_addr" => Ok(0),
                "get_prop" => word(
                    mem,
                    (usize::from(objects::word(mem, 10)) + 2 * usize::from(number))
                        .checked_sub(2)
                        .context("invalid default property")?,
                ),
                _ => bail!("object {id} has no property {number}"),
            };
        }
        return match op {
            "get_next_prop" => Ok(u16::from(byte(mem, at)? & 31)),
            "get_prop_addr" => Ok(data as u16),
            "get_prop" if size == 1 => Ok(byte(mem, data)?.into()),
            "get_prop" => word(mem, data),
            "put_prop" => {
                if size == 1 {
                    mem.byte(data, value as u8)?;
                } else {
                    mem.word(data, value)?;
                }
                Ok(0)
            }
            _ => unreachable!(),
        };
    }
    bail!("invalid V3 property list")
}

pub(super) fn execute(mem: &mut Memory, op: &str, a: u16, b: u16, c: u16) -> Result<u16> {
    ensure!(mem.len() >= 12 && mem[0] == 3, "expected V3 object header");
    match op {
        "get_parent" => relative(mem, a, PARENT),
        "get_child" => relative(mem, a, CHILD),
        "get_sibling" => relative(mem, a, SIBLING),
        "jin" => Ok(u16::from(relative(mem, a, PARENT)? == b)),
        "get_prop_len" if a != 0 => Ok(u16::from(byte(mem, usize::from(a) - 1)? >> 5) + 1),
        _ if a == 0 => Ok(0),
        "test_attr" | "set_attr" | "clear_attr" => {
            if b >= u16::from(objects::attributes(mem)) {
                return Ok(0);
            }
            let at = field(mem, a, usize::from(b / 8));
            let bit = 0x80 >> (b % 8);
            let old = byte(mem, at)?;
            if op == "test_attr" {
                return Ok(u16::from(old & bit != 0));
            }
            mem.byte(
                at,
                if op == "set_attr" {
                    old | bit
                } else {
                    old & !bit
                },
            )?;
            Ok(0)
        }
        "remove_obj" | "insert_obj" => {
            if op == "remove_obj" {
                remove(mem, a)?;
            } else if b != 0 {
                remove(mem, a)?;
                let head = field(mem, b, CHILD);
                mem.byte(field(mem, a, SIBLING), byte(mem, head)?)?;
                mem.byte(field(mem, a, PARENT), b as u8)?;
                mem.byte(head, a as u8)?;
            }
            Ok(0)
        }
        "get_prop_addr" | "get_prop" | "get_next_prop" | "put_prop" => property(mem, op, a, b, c),
        _ => bail!("unsupported object operation {op}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Memory {
        let mut bytes = vec![0; 256];
        bytes[0] = 3;
        bytes[10..12].copy_from_slice(&64u16.to_be_bytes());
        bytes[14..16].copy_from_slice(&256u16.to_be_bytes());
        bytes[66..68].copy_from_slice(&0x1234u16.to_be_bytes());
        bytes[133..135].copy_from_slice(&180u16.to_be_bytes());
        bytes[180..190].copy_from_slice(&[1, 0, 0, 0x45, 1, 2, 3, 3, 7, 0]);
        Memory::new(bytes)
    }

    #[test]
    fn insertion_unlinks_a_non_head_child() -> Result<()> {
        let mut mem = fixture();
        for (id, parent) in [(2, 1), (3, 1), (4, 1), (3, 2)] {
            execute(&mut mem, "insert_obj", id, parent, 0)?;
        }
        assert_eq!(execute(&mut mem, "get_child", 1, 0, 0)?, 4);
        assert_eq!(execute(&mut mem, "get_sibling", 4, 0, 0)?, 2);
        assert_eq!(execute(&mut mem, "jin", 3, 2, 0)?, 1);
        execute(&mut mem, "remove_obj", 4, 0, 0)?;
        assert_eq!(execute(&mut mem, "get_child", 1, 0, 0)?, 2);
        assert_eq!(execute(&mut mem, "get_parent", 4, 0, 0)?, 0);
        assert_eq!(execute(&mut mem, "get_sibling", 4, 0, 0)?, 0);
        Ok(())
    }

    #[test]
    fn flags_and_null_objects() -> Result<()> {
        let mut mem = fixture();
        for bit in [0, 31, 32] {
            execute(&mut mem, "set_attr", 1, bit, 0)?;
        }
        assert_eq!(&mem[126..131], &[128, 0, 0, 1, 0]);
        assert_eq!(execute(&mut mem, "test_attr", 1, 31, 0)?, 1);
        execute(&mut mem, "clear_attr", 1, 31, 0)?;
        assert_eq!(mem[129], 0);
        assert_eq!(execute(&mut mem, "jin", 0, 0, 0)?, 1);
        assert_eq!(execute(&mut mem, "get_prop", 0, 2, 0)?, 0);
        assert_eq!(execute(&mut mem, "get_prop_len", 0, 0, 0)?, 0);
        assert!(execute(&mut mem, "get_child", 40, 0, 0).is_err());
        Ok(())
    }

    #[test]
    fn property_addresses_sizes_defaults_and_writes() -> Result<()> {
        let mut mem = fixture();
        for (number, next) in [(0, 5), (5, 3), (3, 0)] {
            assert_eq!(execute(&mut mem, "get_next_prop", 1, number, 0)?, next);
        }
        assert_eq!(execute(&mut mem, "get_prop_addr", 1, 5, 0)?, 184);
        assert_eq!(execute(&mut mem, "get_prop_len", 184, 0, 0)?, 3);
        assert_eq!(execute(&mut mem, "get_prop", 1, 5, 0)?, 0x0102);
        assert_eq!(execute(&mut mem, "get_prop", 1, 3, 0)?, 7);
        assert_eq!(execute(&mut mem, "get_prop", 1, 2, 0)?, 0x1234);
        assert_eq!(execute(&mut mem, "get_prop_addr", 1, 2, 0)?, 0);
        assert!(execute(&mut mem, "get_next_prop", 1, 2, 0).is_err());
        assert!(execute(&mut mem, "put_prop", 1, 2, 0).is_err());
        execute(&mut mem, "put_prop", 1, 5, 0xabcd)?;
        execute(&mut mem, "put_prop", 1, 3, 0x1234)?;
        assert_eq!(&mem[184..190], &[0xab, 0xcd, 3, 3, 0x34, 0]);
        Ok(())
    }
}
