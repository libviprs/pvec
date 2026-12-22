#![allow(missing_docs)]

use pvec_capabilities::{Class, Reader, Registry, Requirement, Version, ids};
use pvec_components::*;
use pvec_entity::EntityId;

fn face(class: FontClass, bold: bool, italic: bool, narrow: bool, name: &str) -> FontFace {
    FontFace { class, bold, italic, narrow, weight: 0, width: 0, name: name.into() }
}

fn sheet_faces() -> Vec<FontFace> {
    vec![
        face(FontClass::Sans, false, false, true, "ArialNarrow"),
        face(FontClass::Sans, false, false, false, "ArialMT"),
        face(FontClass::Sans, false, true, false, "Arial-ItalicMT"),
        face(FontClass::Sans, true, false, true, "ArialNarrow-Bold"),
    ]
}

fn run(first: u32, count: u32, face: u32) -> FontRun {
    FontRun { first, count, face }
}

fn sheet() -> TextFontStream {
    TextFontStream {
        faces: sheet_faces(),
        runs: vec![run(0, 3, 0), run(3, 1, 1), run(5, 2, 2), run(7, 4, 3), run(11, 1, 0)],
    }
}

fn one(f: FontFace) -> TextFontStream {
    TextFontStream { faces: vec![f], runs: vec![run(0, 1, 0)] }
}

fn rule_of(s: TextFontStream) -> &'static str {
    s.encode().expect_err("refused").rule()
}

fn raw_face(class: u8, flags: u8, weight: u16, width: u16, name: &[u8]) -> Vec<u8> {
    let mut b = vec![class, flags];
    b.extend(weight.to_le_bytes());
    b.extend(width.to_le_bytes());
    b.extend((name.len() as u16).to_le_bytes());
    b.extend(name);
    b
}

fn raw(faces: &[Vec<u8>], runs: &[(u32, u32, u32)]) -> Vec<u8> {
    raw_counts(faces.len() as u32, runs.len() as u32, faces, runs)
}

fn raw_counts(nf: u32, nr: u32, faces: &[Vec<u8>], runs: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut b = nf.to_le_bytes().to_vec();
    b.extend(nr.to_le_bytes());
    for f in faces {
        b.extend(f);
    }
    for (first, count, face) in runs {
        b.extend(first.to_le_bytes());
        b.extend(count.to_le_bytes());
        b.extend(face.to_le_bytes());
    }
    b
}

fn decode_rule(b: &[u8]) -> &'static str {
    TextFontStream::decode(b).expect_err("refused").rule()
}

fn text_records(n: usize) -> TextStream {
    TextStream {
        records: (0..n)
            .map(|i| TextRecord {
                entity: EntityId::new(i as u32).unwrap(),
                x: 0.0,
                y: 0.0,
                height: 1.0,
                rotation: 0.0,
                text: "A".into(),
            })
            .collect(),
    }
}

#[test]
fn issue_551_registry_lists_32_text_font_as_an_optional_component_at_1_0_0() {
    let r = Registry::v1();
    let c = r.get(ids::TEXT_FONT).expect("32 is registered");
    assert_eq!((c.id.get(), c.name), (32, "text_font"));
    assert_eq!((c.class, c.requirement), (Class::Component, Requirement::Optional));
    assert_eq!((c.version, c.min_reader), (Version::new(1, 0, 0), Version::new(1, 0, 0)));
    assert_eq!(TextFontStream::CAPABILITY, ids::TEXT_FONT);
}

#[test]
fn issue_551_the_four_fonts_of_the_evidence_sheet_round_trip() {
    let s = sheet();
    let bytes = s.encode().unwrap();
    assert_eq!(TextFontStream::decode(&bytes).unwrap(), s);
    assert_eq!(bytes.len(), 8 + 80 + 12 * 5, "four faces are 80 bytes, a run 12");
}

#[test]
fn issue_551_the_layout_is_the_one_the_design_check_fixed() {
    let s = TextFontStream {
        faces: vec![FontFace {
            class: FontClass::Serif,
            bold: true,
            italic: true,
            narrow: true,
            weight: 700,
            width: 75,
            name: "Times".into(),
        }],
        runs: vec![run(2, 3, 0)],
    };
    assert_eq!(s.encode().unwrap(), raw(&[raw_face(2, 0b111, 700, 75, b"Times")], &[(2, 3, 0)]));
    for (class, tag) in [
        (FontClass::Unknown, 0u8),
        (FontClass::Sans, 1),
        (FontClass::Serif, 2),
        (FontClass::Monospace, 3),
        (FontClass::Script, 4),
        (FontClass::Symbol, 5),
        (FontClass::Stroke, 6),
    ] {
        let b = one(face(class, false, false, false, "")).encode().unwrap();
        assert_eq!(b, raw(&[raw_face(tag, 0, 0, 0, b"")], &[(0, 1, 0)]), "{class:?}");
        assert_eq!(TextFontStream::decode(&b).unwrap().faces[0].class, class);
    }
}

#[test]
fn issue_551_regular_is_flags_zero_and_each_flag_has_its_bit() {
    for (bold, italic, narrow, flags) in [
        (false, false, false, 0u8),
        (true, false, false, 1),
        (false, true, false, 2),
        (false, false, true, 4),
    ] {
        let b = one(face(FontClass::Sans, bold, italic, narrow, "x")).encode().unwrap();
        assert_eq!(b[9], flags);
    }
}

#[test]
fn issue_551_comp_11_an_undefined_family_class() {
    assert_eq!(decode_rule(&raw(&[raw_face(7, 0, 0, 0, b"")], &[(0, 1, 0)])), "COMP-11");
    assert_eq!(decode_rule(&raw(&[raw_face(255, 0, 0, 0, b"")], &[(0, 1, 0)])), "COMP-11");
}

#[test]
fn issue_551_comp_12_a_style_bit_above_bit_2() {
    for bit in 3..8 {
        assert_eq!(
            decode_rule(&raw(&[raw_face(1, 1 << bit, 0, 0, b"")], &[(0, 1, 0)])),
            "COMP-12",
            "bit {bit}"
        );
    }
}

#[test]
fn issue_551_comp_04_a_name_over_127_bytes() {
    let ok = "n".repeat(127);
    assert!(one(face(FontClass::Sans, false, false, false, &ok)).encode().is_ok());
    assert_eq!(rule_of(one(face(FontClass::Sans, false, false, false, &format!("{ok}n")))), "COMP-04");
    assert_eq!(
        decode_rule(&raw(&[raw_face(1, 0, 0, 0, "n".repeat(128).as_bytes())], &[(0, 1, 0)])),
        "COMP-04"
    );
    let mut b = raw(&[raw_face(1, 0, 0, 0, b"")], &[(0, 1, 0)]);
    b[14..16].copy_from_slice(&0xFFFFu16.to_le_bytes());
    assert_eq!(decode_rule(&b), "COMP-04");
}

#[test]
fn issue_551_comp_07_a_name_that_is_not_utf8() {
    assert_eq!(decode_rule(&raw(&[raw_face(1, 0, 0, 0, b"Arial\xff")], &[(0, 1, 0)])), "COMP-07");
}

#[test]
fn issue_551_comp_30_control_and_bidi_characters_in_a_name() {
    for bad in [
        "Arial\n",
        "Arial\u{0}",
        "Ari\tal",
        "Arial\u{7f}",
        "Arial\u{85}",
        "\u{202e}lairA",
        "Arial\u{202a}",
        "Arial\u{2066}",
        "Arial\u{2069}",
        "Arial\u{200f}",
        "Arial\u{61c}",
    ] {
        assert_eq!(rule_of(one(face(FontClass::Sans, false, false, false, bad))), "COMP-30", "{bad:?}");
        assert_eq!(
            decode_rule(&raw(&[raw_face(1, 0, 0, 0, bad.as_bytes())], &[(0, 1, 0)])),
            "COMP-30",
            "{bad:?}"
        );
    }
    for ok in ["ArialNarrow-Bold", "Arial,Bold", "MS Gothic", "\u{5b8b}\u{4f53}", ""] {
        assert!(one(face(FontClass::Sans, false, false, false, ok)).encode().is_ok(), "{ok:?}");
    }
}

#[test]
fn issue_551_comp_31_a_weight_that_contradicts_bold_or_is_out_of_range() {
    let weighted =
        |bold: bool, weight: u16| FontFace { weight, ..face(FontClass::Sans, bold, false, false, "") };
    for (bold, weight) in
        [(true, 1u16), (true, 400), (true, 599), (false, 600), (false, 900), (true, 1001), (false, 1001)]
    {
        assert_eq!(rule_of(one(weighted(bold, weight))), "COMP-31", "bold {bold} weight {weight}");
        let flags = u8::from(bold);
        assert_eq!(decode_rule(&raw(&[raw_face(1, flags, weight, 0, b"")], &[(0, 1, 0)])), "COMP-31");
    }
    for (bold, weight) in [(false, 0u16), (true, 0), (false, 1), (false, 599), (true, 600), (true, 1000)] {
        assert!(one(weighted(bold, weight)).encode().is_ok(), "bold {bold} weight {weight}");
    }
}

#[test]
fn issue_551_comp_31_a_width_that_contradicts_narrow_or_is_out_of_range() {
    let wide =
        |narrow: bool, width: u16| FontFace { width, ..face(FontClass::Sans, false, false, narrow, "") };
    for (narrow, width) in
        [(true, 91u16), (true, 100), (false, 90), (false, 50), (true, 24), (false, 401), (true, 1)]
    {
        assert_eq!(rule_of(one(wide(narrow, width))), "COMP-31", "narrow {narrow} width {width}");
        let flags = if narrow { 4 } else { 0 };
        assert_eq!(decode_rule(&raw(&[raw_face(1, flags, 0, width, b"")], &[(0, 1, 0)])), "COMP-31");
    }
    for (narrow, width) in [(false, 0u16), (true, 0), (true, 25), (true, 90), (false, 91), (false, 400)] {
        assert!(one(wide(narrow, width)).encode().is_ok(), "narrow {narrow} width {width}");
    }
}

#[test]
fn issue_551_comp_05_no_faces_no_runs_or_an_empty_run() {
    assert_eq!(rule_of(TextFontStream { faces: vec![], runs: vec![run(0, 1, 0)] }), "COMP-05");
    assert_eq!(rule_of(TextFontStream { faces: sheet_faces(), runs: vec![] }), "COMP-05");
    assert_eq!(rule_of(TextFontStream { faces: sheet_faces(), runs: vec![run(0, 0, 0)] }), "COMP-05");
    assert_eq!(decode_rule(&raw(&[], &[(0, 1, 0)])), "COMP-05");
    assert_eq!(decode_rule(&raw(&[raw_face(1, 0, 0, 0, b"")], &[])), "COMP-05");
    assert_eq!(decode_rule(&raw(&[raw_face(1, 0, 0, 0, b"")], &[(0, 0, 0)])), "COMP-05");
    assert_eq!(rule_of(TextFontStream { faces: sheet_faces(), runs: vec![run(u32::MAX, 2, 0)] }), "COMP-05");
}

#[test]
fn issue_551_comp_09_a_run_that_names_a_face_the_table_does_not_have() {
    assert_eq!(rule_of(TextFontStream { faces: sheet_faces(), runs: vec![run(0, 1, 4)] }), "COMP-09");
    assert_eq!(decode_rule(&raw(&[raw_face(1, 0, 0, 0, b"")], &[(0, 1, 1)])), "COMP-09");
}

#[test]
fn issue_551_comp_28_runs_strictly_ascending_with_no_overlap() {
    for runs in
        [vec![run(3, 1, 0), run(0, 1, 1)], vec![run(0, 3, 0), run(2, 1, 1)], vec![run(4, 1, 0), run(4, 1, 1)]]
    {
        assert_eq!(
            rule_of(TextFontStream { faces: sheet_faces(), runs: runs.clone() }),
            "COMP-28",
            "{runs:?}"
        );
        let r: Vec<_> = runs.iter().map(|r| (r.first, r.count, r.face)).collect();
        assert_eq!(decode_rule(&raw(&[raw_face(1, 0, 0, 0, b""), raw_face(2, 0, 0, 0, b"")], &r)), "COMP-28");
    }
    let touching = TextFontStream { faces: sheet_faces(), runs: vec![run(0, 3, 0), run(3, 1, 1)] };
    assert!(touching.encode().is_ok());
}

#[test]
fn issue_551_comp_01_02_03_on_hostile_bytes() {
    assert_eq!(decode_rule(&[]), "COMP-01");
    assert_eq!(decode_rule(&[1, 0, 0, 0]), "COMP-01");
    assert_eq!(decode_rule(&raw_counts(4_096, 1, &[], &[])), "COMP-01");
    assert_eq!(decode_rule(&raw_counts(1, 1 << 20, &[raw_face(1, 0, 0, 0, b"")], &[])), "COMP-01");
    assert_eq!(decode_rule(&raw_counts(4_097, 1, &[], &[])), "COMP-03");
    assert_eq!(decode_rule(&raw_counts(1, (1 << 20) + 1, &[], &[])), "COMP-03");
    assert_eq!(decode_rule(&raw_counts(u32::MAX, u32::MAX, &[], &[])), "COMP-03");
    let mut b = raw(&[raw_face(1, 0, 0, 0, b"Arial")], &[(0, 1, 0)]);
    b.truncate(b.len() - 1);
    assert_eq!(decode_rule(&b), "COMP-01");
    let mut b = raw(&[raw_face(1, 0, 0, 0, b"Arial")], &[]);
    b[4..8].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(decode_rule(&b), "COMP-01");
    let mut b = sheet().encode().unwrap();
    b.push(0);
    assert_eq!(decode_rule(&b), "COMP-02");
}

#[test]
fn issue_551_comp_03_too_many_faces_or_runs_on_the_way_out() {
    let faces: Vec<_> = (0..=4_096).map(|_| face(FontClass::Sans, false, false, false, "")).collect();
    assert_eq!(rule_of(TextFontStream { faces, runs: vec![run(0, 1, 0)] }), "COMP-03");
    let runs: Vec<_> = (0..=(1u32 << 20)).map(|i| run(i, 1, 0)).collect();
    assert_eq!(rule_of(TextFontStream { faces: sheet_faces(), runs }), "COMP-03");
    let faces: Vec<_> = (0..4_096).map(|_| face(FontClass::Sans, false, false, false, "")).collect();
    assert!(TextFontStream { faces, runs: vec![run(0, 1, 4_095)] }.encode().is_ok());
}

#[test]
fn issue_551_comp_22_a_run_past_the_last_text_record() {
    let s = sheet();
    assert_eq!(s.validate(&text_records(12)), Ok(()));
    assert_eq!(s.validate(&text_records(20)), Ok(()));
    assert_eq!(s.validate(&text_records(11)).unwrap_err().rule(), "COMP-22");
    assert_eq!(s.validate(&text_records(0)).unwrap_err().rule(), "COMP-22");
}

#[test]
fn issue_551_the_two_new_rules_have_their_ids() {
    assert_eq!(ComponentError::BadFontName.rule(), "COMP-30");
    assert_eq!(ComponentError::ContradictoryFace.rule(), "COMP-31");
}

#[test]
fn issue_551_the_limits_are_the_design_numbers() {
    assert_eq!((MAX_FONT_FACES, MAX_FONT_RUNS, MAX_FONT_NAME), (4_096, 1 << 20, 127));
}

#[test]
fn issue_551_it_is_framed_beside_the_text_stream_and_an_older_reader_skips_it_by_length() {
    let r = Registry::v1();
    let text = text_records(12);
    let framed = sheet().into_stream(&r).unwrap();
    assert_eq!((framed.capability, framed.version), (ids::TEXT_FONT, Version::new(1, 0, 0)));
    let text_frame = text.into_stream(&r).unwrap();
    let set = encode_streams(&[text_frame.clone(), framed]).unwrap();
    let knows = Reader { version: Version::new(1, 7, 0), implemented: vec![ids::TEXT, ids::TEXT_FONT] };
    let opened = read_streams(&set, &r, &knows).unwrap();
    assert_eq!(TextFontStream::decode(&opened.streams[1].payload).unwrap(), sheet());
    let old = Reader { version: Version::new(1, 6, 0), implemented: vec![ids::TEXT] };
    let opened = read_streams(&set, &r, &old).unwrap();
    assert_eq!(opened.streams.len(), 1);
    assert_eq!(opened.streams[0].payload, text_frame.payload, "the text stream keeps every byte");
    assert_eq!(opened.skipped.len(), 1);
    assert_eq!(opened.skipped[0].reason, SkipReason::NotImplemented);
}
