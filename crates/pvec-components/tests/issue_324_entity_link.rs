//! Capability 28, `entity_link` (issue 324): a URI and a description on an entity. Written before the codec, so
//! every test starts red.
#![allow(missing_docs)]

use pvec_capabilities::{Class, Reader, Registry, Requirement, Version, ids};
use pvec_components::*;
use pvec_entity::EntityId;

fn id(n: u32) -> EntityId {
    EntityId::new(n).unwrap()
}

fn link(e: u32, uri: &str, d: &str) -> EntityLink {
    EntityLink { entity: id(e), uri: uri.into(), description: d.into() }
}

fn fixture() -> EntityLinkStream {
    EntityLinkStream {
        links: vec![
            link(2, "http://www.example.com/a?b=c#d", "the site"),
            link(5, "HTTPS://example.org", ""),
            link(9, "mailto:someone@example.com", "mail é"),
        ],
    }
}

fn rule_of(s: EntityLinkStream) -> &'static str {
    s.encode().expect_err("refused").rule()
}

/// One record by hand: entity, URI length (u16), URI, description length (u16), description.
type Rec<'a> = (u32, u16, &'a [u8], u16, &'a [u8]);

fn raw(count: u32, recs: &[Rec]) -> Vec<u8> {
    let mut b = count.to_le_bytes().to_vec();
    for (e, ul, u, dl, d) in recs {
        b.extend(e.to_le_bytes());
        b.extend(ul.to_le_bytes());
        b.extend(*u);
        b.extend(dl.to_le_bytes());
        b.extend(*d);
    }
    b
}

#[test]
fn registry_lists_28_as_an_optional_component_at_1_0_0() {
    let r = Registry::v1();
    let c = r.get(ids::ENTITY_LINK).expect("28 is registered");
    assert_eq!((c.id.get(), c.name), (28, "entity_link"));
    assert_eq!((c.class, c.requirement), (Class::Component, Requirement::Optional));
    assert_eq!((c.version, c.min_reader), (Version::new(1, 0, 0), Version::new(1, 0, 0)));
}

#[test]
fn it_round_trips_and_finds_a_link_by_entity() {
    let s = fixture();
    assert_eq!(EntityLinkStream::decode(&s.encode().unwrap()).unwrap(), s);
    assert_eq!(s.link_of(id(5)).unwrap().uri, "HTTPS://example.org");
    assert!(s.link_of(id(3)).is_none());
}

#[test]
fn the_layout_uses_u16_lengths() {
    let s = EntityLinkStream { links: vec![link(7, "http://a", "xy")] };
    assert_eq!(s.encode().unwrap(), raw(1, &[(7, 8, b"http://a", 2, b"xy")]));
    assert_eq!(EntityLinkStream { links: vec![] }.encode().unwrap(), vec![0; 4]);
}

#[test]
fn comp_28_one_link_an_entity_in_ascending_order() {
    assert_eq!(
        rule_of(EntityLinkStream { links: vec![link(4, "http://a", ""), link(4, "http://b", "")] }),
        "COMP-28"
    );
    assert_eq!(
        rule_of(EntityLinkStream { links: vec![link(5, "http://a", ""), link(4, "http://b", "")] }),
        "COMP-28"
    );
    let b = raw(2, &[(5, 8, b"http://a", 0, b""), (3, 8, b"http://b", 0, b"")]);
    assert_eq!(EntityLinkStream::decode(&b).unwrap_err().rule(), "COMP-28");
}

#[test]
fn uri_scheme_outside_allow_list_refused() {
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,x",
        "ftp://h/f",
        "//host/x",
        "relative/path",
        "httpx://h",
        "http",
        "ht tp://h",
        ":x",
    ] {
        assert_eq!(rule_of(EntityLinkStream { links: vec![link(1, bad, "")] }), "COMP-29", "{bad}");
        let b = raw(1, &[(1, bad.len() as u16, bad.as_bytes(), 0, b"")]);
        assert_eq!(EntityLinkStream::decode(&b).unwrap_err().rule(), "COMP-29", "{bad}");
    }
    for ok in ["http://h", "https://h", "mailto:a@b", "HtTp://h", "MAILTO:a@b"] {
        assert!(EntityLinkStream { links: vec![link(1, ok, "")] }.encode().is_ok(), "{ok}");
    }
}

#[test]
fn a_control_character_in_the_uri_is_refused() {
    for bad in ["http://h/\n", "http://h/\u{0}", "http://h/\u{7f}", "http://h/ x"] {
        assert_eq!(rule_of(EntityLinkStream { links: vec![link(1, bad, "")] }), "COMP-29", "{bad:?}");
    }
}

#[test]
fn an_empty_uri_is_comp_05() {
    assert_eq!(rule_of(EntityLinkStream { links: vec![link(1, "", "")] }), "COMP-05");
    assert_eq!(EntityLinkStream::decode(&raw(1, &[(1, 0, b"", 0, b"")])).unwrap_err().rule(), "COMP-05");
}

#[test]
fn comp_04_uri_over_2048_and_description_over_1024() {
    let ok = format!("http://{}", "a".repeat(2048 - 7));
    assert_eq!(ok.len(), 2048);
    assert!(EntityLinkStream { links: vec![link(1, &ok, "")] }.encode().is_ok());
    assert_eq!(rule_of(EntityLinkStream { links: vec![link(1, &format!("{ok}a"), "")] }), "COMP-04");
    assert!(EntityLinkStream { links: vec![link(1, "http://h", &"d".repeat(1024))] }.encode().is_ok());
    assert_eq!(rule_of(EntityLinkStream { links: vec![link(1, "http://h", &"d".repeat(1025))] }), "COMP-04");
    // the length field alone is enough to refuse, whatever follows
    let b = raw(1, &[(1, 0xFFFF, b"http://h", 0, b"")]);
    assert_eq!(EntityLinkStream::decode(&b).unwrap_err().rule(), "COMP-04");
    let b = raw(1, &[(1, 8, b"http://h", 1025, b"")]);
    assert_eq!(EntityLinkStream::decode(&b).unwrap_err().rule(), "COMP-04");
}

#[test]
fn comp_01_02_03_07_08_on_hostile_bytes() {
    assert_eq!(EntityLinkStream::decode(&[1, 0]).unwrap_err().rule(), "COMP-01");
    // a count that claims more records than the bytes hold, up to the 2^20 ceiling
    assert_eq!(EntityLinkStream::decode(&raw(1 << 20, &[])).unwrap_err().rule(), "COMP-01");
    assert_eq!(EntityLinkStream::decode(&raw((1 << 20) + 1, &[])).unwrap_err().rule(), "COMP-03");
    assert_eq!(EntityLinkStream::decode(&raw(u32::MAX, &[])).unwrap_err().rule(), "COMP-03");
    // a URI cut short by the end of the payload
    let mut b = raw(1, &[(1, 8, b"http://h", 0, b"")]);
    b.truncate(b.len() - 4);
    assert_eq!(EntityLinkStream::decode(&b).unwrap_err().rule(), "COMP-01");
    let mut b = fixture().encode().unwrap();
    b.push(0);
    assert_eq!(EntityLinkStream::decode(&b).unwrap_err().rule(), "COMP-02");
    // invalid UTF-8 in the URI and in the description
    assert_eq!(
        EntityLinkStream::decode(&raw(1, &[(1, 8, b"http://\xff", 0, b"")])).unwrap_err().rule(),
        "COMP-07"
    );
    assert_eq!(
        EntityLinkStream::decode(&raw(1, &[(1, 8, b"http://h", 1, b"\xff")])).unwrap_err().rule(),
        "COMP-07"
    );
    // an entity id at or above the limit
    let b = raw(1, &[(u32::MAX, 8, b"http://h", 0, b"")]);
    assert_eq!(EntityLinkStream::decode(&b).unwrap_err().rule(), "COMP-08");
}

#[test]
fn comp_03_more_than_2_pow_20_links_on_the_way_out() {
    let links = (0..=(1u32 << 20)).map(|i| link(i, "http://h", "")).collect();
    assert_eq!(rule_of(EntityLinkStream { links }), "COMP-03");
}

#[test]
fn comp_22_every_entity_exists() {
    let s = fixture();
    assert_eq!(s.validate(|_| true), Ok(()));
    assert_eq!(s.validate(|e| e.index() != 5).unwrap_err().rule(), "COMP-22");
}

#[test]
fn it_is_framed_and_an_older_reader_skips_it_by_length_and_shows_no_links() {
    let r = Registry::v1();
    let framed = fixture().into_stream(&r).unwrap();
    assert_eq!((framed.capability, framed.version), (ids::ENTITY_LINK, Version::new(1, 0, 0)));
    let set = encode_streams(&[framed]).unwrap();
    let knows = Reader { version: Version::new(1, 4, 0), implemented: vec![ids::ENTITY_LINK] };
    let opened = read_streams(&set, &r, &knows).unwrap();
    assert_eq!(EntityLinkStream::decode(&opened.streams[0].payload).unwrap(), fixture());
    // old_reader_skips_28
    let old = Reader { version: Version::new(1, 3, 0), implemented: vec![ids::HATCH] };
    let opened = read_streams(&set, &r, &old).unwrap();
    assert!(opened.streams.is_empty());
    assert_eq!(opened.skipped[0].reason, SkipReason::NotImplemented);
}
