//! Address index for immutable V3 instructions without embedded strings.
use crate::instruction::Instruction;

#[derive(Default)]
pub(crate) struct Decoded {
    slots: Vec<u32>,
    instructions: Vec<Instruction>,
}

impl Decoded {
    pub(crate) fn get(&self, pc: usize) -> Option<&Instruction> {
        let slot = *self.slots.get(pc)?;
        (slot != 0).then(|| &self.instructions[slot as usize - 1])
    }

    pub(crate) fn insert(&mut self, instr: Instruction, size: usize) {
        if self.slots.is_empty() {
            self.slots.resize(size, 0);
        }
        self.slots[instr.addr] = self.instructions.len() as u32 + 1;
        self.instructions.push(instr);
    }
}
