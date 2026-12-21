use std::collections::BTreeSet;

const IGNORED: usize = usize::MAX;

#[derive(Default)]
pub struct Dependencies {
    turn: usize,
    writer: Vec<usize>,
    previous: Vec<u8>,
}

impl Dependencies {
    pub fn new(memory: &[u8]) -> Self {
        let mut deps = Self::default();
        deps.init(memory);
        deps.previous.extend_from_slice(memory);
        deps
    }

    fn init(&mut self, memory: &[u8]) {
        let word = |i| u16::from_be_bytes([memory[i], memory[i + 1]]) as usize;
        self.writer.resize(memory.len(), IGNORED);
        let globals = word(12);
        self.writer[globals..globals + 240 * 2].fill(0);
        // Global 2 is the move count or minute field in the V3 status line.
        self.writer[globals + 4..globals + 6].fill(IGNORED);

        let mut object = word(10) + 31 * 2;
        let mut end = memory.len();
        while object + 9 <= end {
            self.writer[object..object + 7].fill(0);
            let table = word(object + 7);
            end = end.min(table);
            let mut prop = table + 1 + 2 * memory[table] as usize;
            while memory[prop] != 0 {
                let next = prop + 2 + (memory[prop] >> 5) as usize;
                self.writer[prop + 1..next].fill(0);
                prop = next;
            }
            object += 9;
        }
    }

    /// One-based turns supplying bytes read before the current turn overwrote them.
    pub fn observe(&mut self, memory: &[u8], events: &[(bool, usize, usize)]) -> Vec<usize> {
        if self.writer.is_empty() {
            self.init(memory);
        }
        self.turn += 1;
        let mut sources = BTreeSet::new();
        let mut touched = Vec::new();
        for &(write, start, len) in events {
            let end = (start + len).min(self.writer.len());
            for addr in start..end {
                let source = &mut self.writer[addr];
                if *source == IGNORED || *source == self.turn {
                    continue;
                }
                if write {
                    touched.push((addr, *source));
                    *source = self.turn;
                } else if *source != 0 {
                    sources.insert(*source);
                }
            }
        }
        for (addr, old) in touched {
            if self.previous.get(addr) == Some(&memory[addr]) {
                self.writer[addr] = old;
            }
        }
        self.previous.clear();
        self.previous.extend_from_slice(memory);
        sources.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Vec<u8> {
        let mut mem = vec![0; 768];
        mem[11] = 64;
        mem[13] = 160;
        mem[134] = 135;
        mem[135] = 1;
        mem[138] = 0x21;
        mem
    }

    #[test]
    fn tracks_last_change_and_ordered_reads() {
        let mut mem = memory();
        let mut deps = Dependencies::new(&mem);
        mem[126] = 1;
        mem[130] = 5;
        mem[139] = 2;
        deps.observe(&mem, &[(true, 126, 1), (true, 130, 1), (true, 139, 2)]);
        mem[160] = 4;
        deps.observe(&mem, &[(true, 126, 1), (true, 160, 2)]);
        mem[130] = 7;
        assert!(
            deps.observe(&mem, &[(true, 130, 1), (false, 130, 1)])
                .is_empty()
        );
        assert_eq!(
            deps.observe(&mem, &[(false, 160, 2), (false, 126, 1), (false, 130, 1)]),
            [1, 2, 3]
        );
        assert_eq!(deps.observe(&mem, &[(false, 139, 2)]), [1]);
    }

    #[test]
    fn ignores_clock_input_text_and_static_data() {
        let mem = memory();
        let mut deps = Dependencies::default();
        deps.observe(&mem, &[(true, 164, 2), (true, 700, 64), (true, 136, 2)]);
        assert!(deps.observe(&mem, &[(false, 0, 2048)]).is_empty());
    }
}
