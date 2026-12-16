//! Downloads one file with the app's own transport, resuming a partial file, and prints its
//! size and SHA-256. A manual check of the network code:
//!
//! ```text
//! cargo run -p needle-core --features net --example fetch -- <address> <file>
//! ```

use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};

use needle_core::packages::{HttpTransport, Piece, Transport};
use sha2::{Digest, Sha256};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [address, path] = arguments.as_slice() else {
        return Err("usage: fetch <address> <file>".into());
    };
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    let offset = file.seek(SeekFrom::End(0))?;
    let mut received: u64 = 0;
    let mut failure = None;
    let outcome = HttpTransport::new().get(address, offset, &mut |piece| {
        let step = match piece {
            Piece::Start { resumed: true } => {
                println!("the server answers from byte {offset}");
                Ok(())
            }
            Piece::Start { resumed: false } => {
                println!("the server sends the whole file");
                file.set_len(0).and_then(|()| file.rewind())
            }
            Piece::Data(bytes) => {
                received += bytes.len() as u64;
                file.write_all(bytes)
            }
        };
        failure = step.err();
        failure.is_none()
    });
    if let Some(failure) = failure {
        return Err(failure.into());
    }
    outcome.map_err(|error| format!("the transfer failed: {error:?}"))?;
    drop(file);

    let content = fs::read(path)?;
    let digest: String = Sha256::digest(&content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    println!(
        "{received} bytes received, {} bytes in the file",
        content.len()
    );
    println!("sha256 {digest}");
    Ok(())
}
