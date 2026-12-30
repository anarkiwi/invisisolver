//! Emit the solver sidecar with the same dezorkify library as the VM.
use anyhow::{Context, Result};
use std::{
    env, fs,
    io::{self, BufWriter, Write},
};

fn main() -> Result<()> {
    let path = env::args_os().nth(1).context("usage: recover STORY")?;
    let story = dezorkify::Story::new(fs::read(path)?)?;
    let recovery =
        dezorkify::recover_zil(&story, Default::default()).map_err(anyhow::Error::msg)?;
    let mut out = BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut out, &recovery.ir)?;
    out.flush()?;
    Ok(())
}
