//! V3 line and parse buffers (Z-machine standard sections 10 and 13).
use crate::objects::word;
use anyhow::{Context, Result, ensure};

fn key(token: &[u8]) -> [u8; 4] {
    let mut codes = [5; 9];
    let mut used = 0;
    for &c in token {
        if used >= 6 {
            break;
        }
        if c.is_ascii_lowercase() {
            codes[used] = c - b'a' + 6;
            used += 1;
        } else if let Some(i) = b"0123456789.,!?_#'\"/\\-:()".iter().position(|&b| b == c) {
            codes[used..used + 2].copy_from_slice(&[5, 8 + i as u8]);
            used += 2;
        } else {
            codes[used..used + 4].copy_from_slice(&[5, 6, c >> 5, c & 31]);
            used += 4;
        }
    }
    let pack = |at: usize| {
        codes[at..at + 3]
            .iter()
            .fold(0u16, |v, &c| (v << 5) | u16::from(c))
    };
    let [a, b] = pack(0).to_be_bytes();
    let [c, d] = (0x8000 | pack(3)).to_be_bytes();
    [a, b, c, d]
}

pub(super) fn line(mem: &mut [u8], text: u16, parse: u16, command: &str) -> Result<()> {
    ensure!(mem.len() >= 64 && mem[0] == 3, "expected a V3 header");
    ensure!(
        command.bytes().all(|c| (b' '..=b'~').contains(&c)),
        "unsupported sread input outside printable ASCII"
    );
    let (text, parse) = (usize::from(text), usize::from(parse));
    let limit = usize::from(word(mem, 14));
    let dictionary = usize::from(word(mem, 8));
    let line = command.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let end = text + 1 + bytes.len();
    ensure!(end < limit && end < mem.len(), "invalid text buffer");
    ensure!(
        bytes.len() < usize::from(mem[text]),
        "input exceeds text buffer"
    );
    mem[text + 1..end].copy_from_slice(bytes);
    mem[end] = 0;
    if parse == 0 {
        return Ok(());
    }
    ensure!(
        parse + 1 < limit && parse + 1 < mem.len(),
        "invalid parse buffer"
    );
    let max = usize::from(mem[parse]);
    let n = usize::from(*mem.get(dictionary).context("missing dictionary")?);
    let header = dictionary + 1 + n;
    let first = header + 3;
    ensure!(first <= mem.len(), "short dictionary header");
    let size = usize::from(mem[header]);
    let count = usize::from((word(mem, header + 1) as i16).unsigned_abs());
    let last = first + count * size;
    ensure!(
        (count == 0 || size >= 4) && last <= mem.len(),
        "invalid dictionary entries"
    );

    let mut used = 0;
    let mut at = 0;
    while at < bytes.len() && used < max {
        let start = at;
        at += 1;
        if bytes[start] == b' ' {
            continue;
        }
        let separators = &mem[dictionary + 1..header];
        if !separators.contains(&bytes[start]) {
            while at < bytes.len() && bytes[at] != b' ' && !separators.contains(&bytes[at]) {
                at += 1;
            }
        }
        let encoded = key(&bytes[start..at]);
        let address = mem[first..last]
            .chunks_exact(size.max(4))
            .position(|entry| entry[..4] == encoded)
            .map_or(0, |i| first + i * size);
        let [hi, lo] = u16::try_from(address)?.to_be_bytes();
        let entry = parse + 2 + used * 4;
        ensure!(
            entry + 4 <= limit && entry + 4 <= mem.len(),
            "short parse buffer"
        );
        mem[entry..entry + 4].copy_from_slice(&[hi, lo, (at - start) as u8, (start + 1) as u8]);
        used += 1;
    }
    mem[parse + 1] = used as u8;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_uses_word_limits_and_preserves_unused_bytes() -> Result<()> {
        let mut mem = [0; 160];
        mem[0] = 3;
        mem[9] = 128;
        mem[15] = 128;
        mem[64] = 20;
        mem[96..114].fill(255);
        mem[96] = 3;
        mem[128..141].copy_from_slice(&[1, b',', 4, 0, 2, 22, 101, 148, 165, 24, 232, 165, 75]);
        line(&mut mem, 64, 96, " ABCDEFG,? x")?;
        assert_eq!(&mem[65..78], b" abcdefg,? x\0");
        assert_eq!(
            &mem[97..111],
            &[3, 0, 137, 7, 2, 0, 133, 1, 9, 0, 0, 1, 10, 255]
        );
        line(&mut mem, 64, 0, "@")?;
        assert_eq!(&mem[65..68], b"@\0b");
        assert_eq!(key(b"@"), [20, 194, 128, 165]);
        assert!(line(&mut mem, 64, 96, "a\nb").is_err());
        assert!(line(&mut mem, 64, 127, "a").is_err());
        assert!(line(&mut mem, 64, 96, &"x".repeat(20)).is_err());
        Ok(())
    }
}
