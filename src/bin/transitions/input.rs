//! Model the two V3 buffers filled while resuming a line input.
use super::{
    Result,
    audit::{Bytes, put},
};
use dezorkify::Story;
use std::collections::BTreeMap;

pub(super) struct Dictionary {
    separators: Vec<u8>,
    words: BTreeMap<String, u16>,
}

impl Dictionary {
    pub(super) fn new(story: &Story) -> Result<Self> {
        let start = story.layout().dictionary as usize;
        let words = story
            .dictionary()?
            .into_iter()
            .map(|w| (w.text, w.address as u16))
            .collect();
        let bytes = story.bytes();
        Ok(Self {
            words,
            separators: bytes[start + 1..start + 1 + usize::from(bytes[start])].to_vec(),
        })
    }

    pub(super) fn predict(&self, cmd: &str, text: u32, parse: u32, limit: u8, out: &mut Bytes) {
        if !cmd.is_ascii() {
            return;
        }
        let line = cmd.to_ascii_lowercase();
        for (i, c) in line.bytes().chain([0]).enumerate() {
            out.insert(text + 1 + i as u32, c);
        }
        if parse == 0 {
            return;
        }
        let mut count = 0;
        let mut chars = line.bytes().enumerate().peekable();
        while count < limit {
            let Some((start, first)) = chars.next() else {
                break;
            };
            if first == b' ' {
                continue;
            }
            if !self.separators.contains(&first) {
                while chars
                    .next_if(|(_, c)| *c != b' ' && !self.separators.contains(c))
                    .is_some()
                {}
            }
            let end = chars.peek().map_or(line.len(), |x| x.0);
            let address = self
                .words
                .get(&line[start..end.min(start + 6)])
                .copied()
                .unwrap_or(0);
            let at = parse + 2 + 4 * u32::from(count);
            put(out, at, 2, address);
            out.insert(at + 2, (end - start) as u8);
            out.insert(at + 3, (start + 1) as u8);
            count += 1;
        }
        out.insert(parse + 1, count);
    }
}
