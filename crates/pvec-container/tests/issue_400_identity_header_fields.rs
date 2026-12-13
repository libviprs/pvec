//! Issue #400: the page encoding and flags fields of the identity header.

use pvec_container::identity::{IdentityHeader, Keyed, Previous, carry, decode_header, encode_header};

fn second_header() -> IdentityHeader {
    let keys: Vec<Vec<u8>> = (0..10u32).map(|i| format!("h{i}").into_bytes()).collect();
    let e: Vec<Keyed<'_>> = keys.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let first = carry(5, b"plan", None, &e).unwrap();
    carry(5, b"", Some(Previous { header: &first.0.header, artifact_digest: [9; 32], map: &first.1 }), &e)
        .unwrap()
        .0
        .header
}

#[test]
fn issue_400_the_header_fields_are_read_back() {
    let mut b = encode_header(&second_header());
    b[96] = 1;
    b[100] = 0b101;
    let h = decode_header(&b).unwrap();
    assert_eq!((h.page_encoding, h.flags), (1, 0b101));
    assert_eq!(encode_header(&h), b);
}

#[test]
fn issue_400_a_new_header_names_rows_and_no_flags() {
    let h = second_header();
    assert_eq!((h.page_encoding, h.flags), (0, 0));
}
