//! Measure elapsed game time between prompts independently of input count.
use super::*;

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct Budget {
    global: u8,
    limit: u16,
}

impl Budget {
    pub(super) fn validate(self) -> Result<()> {
        ensure!(self.global < 240, "budget needs a global below 240");
        Ok(())
    }

    pub(super) fn start(self, view: &View) -> Clock {
        Clock {
            slot: self.global,
            last: crate::goal::global(view.vm.memory(), self.global) as u16,
            remaining: self.limit,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Clock {
    slot: u8,
    last: u16,
    pub(super) remaining: u16,
}

impl Clock {
    pub(super) fn advance(&mut self, view: &View) -> Option<Value> {
        let now = crate::goal::global(view.vm.memory(), self.slot) as u16;
        let elapsed = now.wrapping_sub(self.last);
        self.last = now;
        match self.remaining.checked_sub(elapsed) {
            Some(left) => {
                self.remaining = left;
                None
            }
            None => Some(
                json!({"reason":"budget","global":self.slot,"remaining":self.remaining,"elapsed":elapsed}),
            ),
        }
    }
}
