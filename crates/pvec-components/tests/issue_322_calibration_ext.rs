//! Issue #322: the calibration block carries the transform kind the user picked, typed control points with an
//! elevation, the plan level, the horizontal and vertical datum names, a provenance on each value and the revision it
//! was saved at, as an optional extension of the kind 11 block (version 2). A block without it stays version 1, a
//! version this reader does not know is read for the scale only and never rewritten (CAL-13).

use pvec_components::{
    CALIBRATION_ERRORS, Calibration, CalibrationError, CalibrationExt, CalibrationRead,
    MAX_CALIBRATION_BYTES, MAX_CALIBRATION_EXT_POINTS, MAX_CALIBRATION_POINTS, Sourced, TransformKind,
    TypedPoint, ValueSource, WorldFrame, decode_calibration, encode_calibration, read_calibration,
};
use pvec_components::{
    ControlPoint, CrsDefinition, CrsKind, DefinitionFormat, FitMethod, Georeference, Provenance, ScaleClaim,
};

fn utm_point(i: u32) -> TypedPoint {
    let f = f64::from(i);
    TypedPoint {
        source: [10.0 * f, 20.0 * f + 1.0],
        world: [500_000.0 + f, 5_000_000.0 + 2.0 * f],
        frame: WorldFrame::Utm { zone: 31, north: true },
        elevation: Some(12.5 + f),
        origin: ValueSource::User,
    }
}

fn ext() -> CalibrationExt {
    CalibrationExt {
        revision: 7,
        transform: Some(Sourced { value: TransformKind::Affine, source: ValueSource::User }),
        plan_level_metres: Some(Sourced { value: 3.25, source: ValueSource::Host }),
        horizontal_datum: Some(Sourced { value: "NAD83(CSRS)".to_string(), source: ValueSource::File }),
        vertical_datum: Some(Sourced { value: "CGVD2013".to_string(), source: ValueSource::User }),
        points: (0..3).map(utm_point).collect(),
    }
}

fn only_ext() -> Calibration {
    Calibration { scale: None, georeference: None, external_id: String::new(), ext: Some(ext()) }
}

fn with_scale() -> Calibration {
    Calibration {
        scale: Some(ScaleClaim {
            metres_per_source_unit: 0.002,
            provenance: Provenance::Manual,
            uncertainty: None,
            note: String::new(),
        }),
        georeference: None,
        external_id: "cal-322".to_string(),
        ext: Some(ext()),
    }
}

fn rule(c: &Calibration) -> &'static str {
    match encode_calibration(c) {
        Err(e) => e.rule(),
        Ok(b) => match decode_calibration(&b) {
            Err(e) => e.rule(),
            Ok(_) => "accepted",
        },
    }
}

fn mutate(f: impl FnOnce(&mut CalibrationExt)) -> Calibration {
    let mut c = only_ext();
    f(c.ext.as_mut().unwrap());
    c
}

#[test]
fn the_extension_round_trips_exactly_with_every_value_and_its_source() {
    for c in [only_ext(), with_scale()] {
        let b = encode_calibration(&c).unwrap();
        assert_eq!(decode_calibration(&b).unwrap(), c);
        assert_eq!(encode_calibration(&decode_calibration(&b).unwrap()).unwrap(), b);
    }
}

#[test]
fn the_extension_alone_is_a_calibration_and_sets_version_2_and_flag_bit_2() {
    let b = encode_calibration(&only_ext()).unwrap();
    assert_eq!(u16::from_le_bytes([b[4], b[5]]), 2, "version");
    assert_eq!(u16::from_le_bytes([b[6], b[7]]), 4, "flags: only the extension");
    assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize, b.len());
}

#[test]
fn a_block_without_the_extension_is_still_version_1() {
    let mut c = with_scale();
    c.ext = None;
    let b = encode_calibration(&c).unwrap();
    assert_eq!(u16::from_le_bytes([b[4], b[5]]), 1);
    assert_eq!(decode_calibration(&b).unwrap(), c);
}

#[test]
fn every_transform_kind_frame_and_source_survives() {
    let mut e = ext();
    e.points = vec![
        TypedPoint {
            source: [0.0, 0.0],
            world: [-73.5, 45.5],
            frame: WorldFrame::LonLat,
            elevation: None,
            origin: ValueSource::File,
        },
        TypedPoint {
            source: [1.0, 0.0],
            world: [300_000.0, 5_040_000.0],
            frame: WorldFrame::Mtm { zone: 8 },
            elevation: Some(-4.0),
            origin: ValueSource::Host,
        },
        TypedPoint {
            source: [0.0, 1.0],
            world: [400_000.0, 4_000_000.0],
            frame: WorldFrame::Utm { zone: 18, north: false },
            elevation: Some(0.0),
            origin: ValueSource::User,
        },
        utm_point(9),
    ];
    for kind in [TransformKind::Similarity, TransformKind::Affine, TransformKind::Projective] {
        for source in [ValueSource::User, ValueSource::Host, ValueSource::File] {
            e.transform = Some(Sourced { value: kind, source });
            let c = Calibration {
                scale: None,
                georeference: None,
                external_id: String::new(),
                ext: Some(e.clone()),
            };
            let b = encode_calibration(&c).unwrap();
            assert_eq!(decode_calibration(&b).unwrap(), c);
        }
    }
}

#[test]
fn an_extension_with_nothing_set_is_still_a_calibration_carrying_its_revision() {
    let e = CalibrationExt {
        revision: 41,
        transform: None,
        plan_level_metres: None,
        horizontal_datum: None,
        vertical_datum: None,
        points: vec![],
    };
    let c = Calibration { scale: None, georeference: None, external_id: String::new(), ext: Some(e) };
    assert_eq!(decode_calibration(&encode_calibration(&c).unwrap()).unwrap(), c);
}

#[test]
fn the_extension_sits_beside_the_scale_and_the_georeference() {
    let mut c = with_scale();
    c.georeference = Some(Georeference {
        source_to_crs: [1.0, 0.0, 0.0, 1.0, 500_000.0, 5_000_000.0],
        crs_kind: CrsKind::Projected,
        method: FitMethod::Manual,
        crs_id: "EPSG:32631".to_string(),
        definition: Some(CrsDefinition {
            format: DefinitionFormat::Wkt2,
            text: "PROJCRS[\"x\"]".to_string(),
        }),
        control_points: vec![ControlPoint { source: [0.0, 0.0], world: [500_000.0, 5_000_000.0] }],
        residual_max: 0.0,
    });
    assert_eq!(decode_calibration(&encode_calibration(&c).unwrap()).unwrap(), c);
}

#[test]
fn a_newer_version_is_read_for_the_scale_and_refused_for_everything_else() {
    let mut b = encode_calibration(&with_scale()).unwrap();
    b[4..6].copy_from_slice(&3u16.to_le_bytes());
    let e = decode_calibration(&b).unwrap_err();
    assert_eq!(e, CalibrationError::UnknownVersion { version: 3 });
    assert_eq!(e.rule(), "CAL-13");
    match read_calibration(&b).unwrap() {
        CalibrationRead::Newer { version, metres_per_source_unit } => {
            assert_eq!(version, 3);
            assert_eq!(metres_per_source_unit, Some(0.002));
        }
        CalibrationRead::Current(_) => panic!("version 3 is not current"),
    }
    let b = encode_calibration(&only_ext()).unwrap();
    assert!(matches!(read_calibration(&b).unwrap(), CalibrationRead::Current(c) if c == only_ext()));
}

#[test]
fn a_newer_block_with_no_scale_reads_without_one() {
    let mut b = encode_calibration(&only_ext()).unwrap();
    b[4..6].copy_from_slice(&9u16.to_le_bytes());
    assert!(matches!(
        read_calibration(&b).unwrap(),
        CalibrationRead::Newer { version: 9, metres_per_source_unit: None }
    ));
}

#[test]
fn version_0_and_a_wrong_magic_are_not_a_newer_version() {
    let mut b = encode_calibration(&only_ext()).unwrap();
    b[4..6].copy_from_slice(&0u16.to_le_bytes());
    assert_eq!(read_calibration(&b).unwrap_err().rule(), "CAL-01");
    let mut b = encode_calibration(&only_ext()).unwrap();
    b[4..6].copy_from_slice(&3u16.to_le_bytes());
    b[0] = b'X';
    assert_eq!(read_calibration(&b).unwrap_err().rule(), "CAL-01");
}

#[test]
fn the_version_and_flag_bit_2_must_agree() {
    let mut b = encode_calibration(&only_ext()).unwrap();
    b[4..6].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(decode_calibration(&b).unwrap_err().rule(), "CAL-01", "flag 2 under version 1");
    let mut c = with_scale();
    c.ext = None;
    let mut b = encode_calibration(&c).unwrap();
    b[4..6].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(decode_calibration(&b).unwrap_err().rule(), "CAL-01", "version 2 without the extension");
}

#[test]
fn numbers_are_held_to_cal_04() {
    assert_eq!(rule(&mutate(|e| e.plan_level_metres.as_mut().unwrap().value = f64::NAN)), "CAL-04");
    assert_eq!(rule(&mutate(|e| e.plan_level_metres.as_mut().unwrap().value = 2f64.powi(41))), "CAL-04");
    assert_eq!(rule(&mutate(|e| e.points[0].elevation = Some(f64::INFINITY))), "CAL-04");
    assert_eq!(rule(&mutate(|e| e.points[0].world[0] = f64::NAN)), "CAL-04");
    assert_eq!(rule(&mutate(|e| e.points[0].source[1] = f64::from_bits(1))), "CAL-04");
    assert_eq!(rule(&mutate(|e| e.points[0].frame = WorldFrame::LonLat)), "CAL-04", "easting as a longitude");
    let lat = |e: &mut CalibrationExt| {
        e.points[0].frame = WorldFrame::LonLat;
        e.points[0].world = [10.0, 91.0];
    };
    assert_eq!(rule(&mutate(lat)), "CAL-04", "latitude past 90");
}

#[test]
fn a_negative_zero_is_written_as_positive_zero() {
    let mut c = mutate(|e| e.points[0].elevation = Some(-0.0));
    let b = encode_calibration(&c).unwrap();
    c.ext.as_mut().unwrap().points[0].elevation = Some(0.0);
    assert_eq!(decode_calibration(&b).unwrap(), c);
}

#[test]
fn zones_and_tags_are_held_to_cal_08() {
    assert_eq!(rule(&mutate(|e| e.points[0].frame = WorldFrame::Utm { zone: 0, north: true })), "CAL-08");
    assert_eq!(rule(&mutate(|e| e.points[0].frame = WorldFrame::Utm { zone: 61, north: true })), "CAL-08");
    assert_eq!(rule(&mutate(|e| e.points[0].frame = WorldFrame::Mtm { zone: 0 })), "CAL-08");
    assert_eq!(rule(&mutate(|e| e.points[0].frame = WorldFrame::Mtm { zone: 33 })), "CAL-08");
    let mut b = encode_calibration(&only_ext()).unwrap();
    let at = 16 + 18; // the transform kind in the extension record
    for bad in [4u8, 255] {
        b[at] = bad;
        assert_eq!(decode_calibration(&b).unwrap_err().rule(), "CAL-08", "transform kind {bad}");
    }
    let mut b = encode_calibration(&only_ext()).unwrap();
    b[16 + 19] = 4;
    assert_eq!(decode_calibration(&b).unwrap_err().rule(), "CAL-08", "transform source");
}

#[test]
fn text_is_held_to_cal_07_and_cal_03() {
    assert_eq!(rule(&mutate(|e| e.horizontal_datum.as_mut().unwrap().value = "a\nb".to_string())), "CAL-07");
    assert_eq!(
        rule(&mutate(|e| e.vertical_datum.as_mut().unwrap().value = "\u{202E}x".to_string())),
        "CAL-07"
    );
    assert_eq!(
        rule(&mutate(|e| e.horizontal_datum.as_mut().unwrap().value = String::new())),
        "CAL-07",
        "empty name"
    );
    assert_eq!(rule(&mutate(|e| e.horizontal_datum.as_mut().unwrap().value = "d".repeat(65))), "CAL-03");
    assert_eq!(rule(&mutate(|e| e.horizontal_datum.as_mut().unwrap().value = "d".repeat(64))), "accepted");
}

#[test]
fn the_extension_point_count_is_capped() {
    assert_eq!(MAX_CALIBRATION_EXT_POINTS, 256);
    assert_eq!(rule(&mutate(|e| e.points = (0..257).map(utm_point).collect())), "CAL-03");
    assert_eq!(rule(&mutate(|e| e.points = (0..256).map(utm_point).collect())), "accepted");
}

#[test]
fn a_transform_needs_the_points_its_model_is_fitted_from() {
    let kinds = [(TransformKind::Similarity, 2), (TransformKind::Affine, 3), (TransformKind::Projective, 4)];
    for (kind, need) in kinds {
        let few = mutate(|e| {
            e.transform = Some(Sourced { value: kind, source: ValueSource::User });
            e.points = (0..need - 1).map(utm_point).collect();
        });
        assert_eq!(rule(&few), "CAL-10", "{kind:?} with {} points", need - 1);
        let enough = mutate(|e| {
            e.transform = Some(Sourced { value: kind, source: ValueSource::User });
            e.points = (0..need).map(utm_point).collect();
        });
        assert_eq!(rule(&enough), "accepted", "{kind:?} with {need} points");
    }
}

#[test]
fn a_plan_level_with_a_source_zero_and_unused_fields_clear_are_cal_10() {
    let mut b = encode_calibration(&mutate(|e| e.plan_level_metres = None)).unwrap();
    b[16..24].copy_from_slice(&1.5f64.to_le_bytes());
    assert_eq!(decode_calibration(&b).unwrap_err().rule(), "CAL-10", "a level with no source");
    let mut b = encode_calibration(&mutate(|e| e.points[0].elevation = None)).unwrap();
    let first_point = 16 + 32;
    b[first_point + 32..first_point + 40].copy_from_slice(&2.0f64.to_le_bytes());
    assert_eq!(decode_calibration(&b).unwrap_err().rule(), "CAL-10", "an elevation with has_elevation 0");
}

#[test]
fn two_world_points_for_one_source_point_are_cal_06() {
    let clash = mutate(|e| {
        let mut p = utm_point(0);
        p.world[0] += 1.0;
        e.points.push(p);
    });
    assert_eq!(rule(&clash), "CAL-06");
    let dup = mutate(|e| e.points.push(utm_point(0)));
    assert_eq!(rule(&dup), "accepted", "an exact duplicate is allowed, as in the georeference");
}

#[test]
fn reserved_bytes_and_a_wrong_length_are_refused() {
    let b = encode_calibration(&only_ext()).unwrap();
    for at in [16 + 25, 16 + 31, 16 + 32 + 45, 16 + 32 + 47] {
        let mut m = b.clone();
        m[at] = 1;
        assert_eq!(decode_calibration(&m).unwrap_err().rule(), "CAL-01", "reserved byte {at}");
    }
    assert_eq!(decode_calibration(&b[..b.len() - 1]).unwrap_err().rule(), "CAL-02");
    let mut m = b.clone();
    m.push(0);
    assert_eq!(decode_calibration(&m).unwrap_err().rule(), "CAL-02");
}

#[test]
fn the_largest_block_the_rules_allow_is_under_limit_17() {
    let geo = Georeference {
        source_to_crs: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        crs_kind: CrsKind::Projected,
        method: FitMethod::Manual,
        crs_id: "E".repeat(64),
        definition: Some(CrsDefinition { format: DefinitionFormat::Wkt2, text: "d".repeat(16_384) }),
        control_points: (0..MAX_CALIBRATION_POINTS)
            .map(|i| ControlPoint { source: [i as f64, 0.0], world: [i as f64, 1.0] })
            .collect(),
        residual_max: 0.0,
    };
    let mut e = ext();
    e.points = (0..MAX_CALIBRATION_EXT_POINTS as u32).map(utm_point).collect();
    e.horizontal_datum.as_mut().unwrap().value = "h".repeat(64);
    e.vertical_datum.as_mut().unwrap().value = "v".repeat(64);
    let c = Calibration {
        scale: Some(ScaleClaim {
            metres_per_source_unit: 1.0,
            provenance: Provenance::Manual,
            uncertainty: None,
            note: "n".repeat(255),
        }),
        georeference: Some(geo),
        external_id: "x".repeat(255),
        ext: Some(e),
    };
    let b = encode_calibration(&c).unwrap();
    assert_eq!(b.len(), 62_342);
    assert!(b.len() <= MAX_CALIBRATION_BYTES as usize);
    assert_eq!(decode_calibration(&b).unwrap(), c);
}

#[test]
fn a_block_that_parses_is_the_block_that_encodes_under_every_single_byte_change() {
    let b = encode_calibration(&with_scale()).unwrap();
    for at in 0..b.len() {
        for flip in [0x01u8, 0x80, 0xFF] {
            let mut m = b.clone();
            m[at] ^= flip;
            if let Ok(c) = decode_calibration(&m) {
                assert_eq!(encode_calibration(&c).unwrap(), m, "byte {at} ^ {flip:#x}");
            }
        }
    }
}

#[test]
fn the_error_table_names_cal_13_and_still_counts_in_order() {
    let rules: Vec<&str> = CALIBRATION_ERRORS.iter().map(|(r, _, _)| *r).collect();
    assert_eq!(rules.last(), Some(&"CAL-13"));
    assert_eq!(rules.len(), 14);
    assert_eq!(CALIBRATION_ERRORS.last().unwrap().1, "UnknownVersion");
}

#[test]
fn a_newer_block_shorter_than_its_scale_record_reads_without_panicking() {
    for len in 16..(16 + 80) {
        let mut b = vec![0u8; len];
        b[..4].copy_from_slice(b"PVCL");
        b[4..6].copy_from_slice(&3u16.to_le_bytes());
        b[6] = 1;
        b[8..12].copy_from_slice(&(len as u32).to_le_bytes());
        assert!(
            matches!(
                read_calibration(&b),
                Ok(CalibrationRead::Newer { version: 3, metres_per_source_unit: None })
            ),
            "{len} bytes"
        );
    }
}
