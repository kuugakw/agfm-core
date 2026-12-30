//! Fault-injection workload for forced process termination (SIGKILL / TerminateProcess).
//!
//! Usage: crash_writer WORKSPACE [BATCH_SIZE] [BATCH_COUNT] [PAYLOAD_BYTES]
//!
//! Prints `START n` immediately before `MemoryHub::write_batch` and `DONE n <microseconds>`
//! only after it returns. A supervisor may terminate this process between those messages
//! and then inspect/recover the same workspace from a fresh process.

use std::error::Error;
use std::io::{self, Write};
use std::time::Instant;

use agfm_core::{BatchWrite, MemoryHub, Provenance, RememberRequest};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let workspace = args.next().ok_or("missing WORKSPACE")?;
    let batch_size: usize = args.next().unwrap_or_else(|| "32".into()).parse()?;
    let batch_count: usize = args.next().unwrap_or_else(|| "100".into()).parse()?;
    let payload_bytes: usize = args.next().unwrap_or_else(|| "2048".into()).parse()?;
    if batch_size == 0 || batch_count == 0 || payload_bytes == 0 {
        return Err("BATCH_SIZE, BATCH_COUNT and PAYLOAD_BYTES must be positive".into());
    }

    let mut hub = MemoryHub::open(&workspace)?;
    println!("READY {}", std::process::id());
    io::stdout().flush()?;
    for batch in 0..batch_count {
        let mut writes = Vec::with_capacity(batch_size);
        for item in 0..batch_size {
            let mut text = format!("BATCH-{batch:04}-DOC-{item:03} | ");
            // The conflict gate may ask for confirmation when documents are near-duplicates.
            // Use deterministic non-repeating payloads and distinct categories so every item
            // in this fault-injection workload is expected to be newly created.
            let mut state = 0x9e37_79b9_7f4a_7c15_u64
                ^ (batch as u64).wrapping_mul(0x100_0000_01b3)
                ^ (item as u64).wrapping_mul(0x9e37_79b9);
            for _ in 0..payload_bytes {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                text.push(b"abcdefghijklmnopqrstuvwxyz0123456789"[(state % 36) as usize] as char);
            }
            let request =
                RememberRequest::new(text, format!("crash-workload-{batch:04}-{item:03}"))
                    .doc_id(format!("crash-{batch:04}-{item:03}"))
                    .verified(true)
                    .provenance(Provenance::User)
                    .source("crash-writer")
                    .confidence(0.9);
            writes.push(BatchWrite::Remember(request));
        }
        println!("START {batch}");
        io::stdout().flush()?;
        let started = Instant::now();
        let report = hub.write_batch(writes)?;
        if report.outcomes.len() != batch_size {
            return Err(format!(
                "batch {batch}: expected {batch_size} outcomes, got {}",
                report.outcomes.len()
            )
            .into());
        }
        let written = report
            .outcomes
            .iter()
            .filter(|outcome| {
                matches!(
                    outcome,
                    agfm_core::BatchOutcome::Remembered { result } if result.is_written()
                )
            })
            .count();
        if written != batch_size {
            return Err(format!(
                "batch {batch}: expected {batch_size} created documents, got {written}"
            )
            .into());
        }
        println!("DONE {batch} {}", started.elapsed().as_micros());
        io::stdout().flush()?;
    }
    Ok(())
}
