
use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

fn main() {
    let path = std::env::args().nth(1).expect("usage: compat-old-reader <file.pvec>");
    let bytes = std::fs::read(&path).expect("the file reads");
    let reader = match ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()) {
        Ok(r) => r,
        Err(e) => {
            println!("refused {}", e.rule());
            std::process::exit(2);
        }
    };
    println!("open");
    for (i, e) in reader.entries().iter().enumerate() {
        match reader.read_block(BlockId(i as u32)) {
            Ok(b) => {
                let mut hex = String::new();
                for byte in Sha256::digest(b.as_bytes()) {
                    write!(hex, "{byte:02x}").unwrap();
                }
                println!("block {i} {} ok {hex}", e.kind);
            }
            Err(err) => println!("block {i} {} err {}", e.kind, err.rule()),
        }
    }
}
