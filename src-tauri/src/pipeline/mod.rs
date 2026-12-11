pub mod build;
pub mod naming;
pub mod publish;
pub mod runner;
pub mod validate;

use crate::models::BuildOutcome;
use runner::Cancellation;
use std::{
    fs::File,
    io::{Read, Write},
};

pub const EXTENSIONS: [&str; 3] = ["pak", "utoc", "ucas"];

// Check cancellation between blocks even when a single UCAS occupies several GB.
fn copy_stream(
    input: &mut File,
    output: &mut File,
    buffer: &mut [u8],
    cancel: &Cancellation,
    mut advanced: impl FnMut(u64),
) -> BuildOutcome<()> {
    loop {
        cancel.check()?;
        let count = input.read(buffer)?;
        if count == 0 {
            return Ok(());
        }
        output.write_all(&buffer[..count])?;
        advanced(count as u64);
    }
}
