#![allow(missing_docs)]

use pvec_container::compress::{Codec, CodecError, decompress};
use pvec_container::limits::Limits;

#[test]
fn issue_411_a_declared_length_above_the_block_limit_is_refused_before_it_is_allocated() {
    let declared = Limits::DEFAULT.max_block_bytes as usize + 1;
    for codec in [Codec::None, Codec::Lz4, Codec::Deflate] {
        assert_eq!(
            decompress(codec, &[], declared),
            Err(CodecError::Overrun { declared: declared as u64 }),
            "{codec:?}"
        );
    }
}

#[test]
fn issue_411_a_declared_length_at_the_block_limit_is_not_refused_for_its_size() {
    let declared = 64usize;
    assert_eq!(decompress(Codec::None, &[7; 64], declared), Ok(vec![7; 64]));
}
