//! Issue #322: a calibration block of a version this build does not know (CAL-13) is never replaced by a rewrite,
//! since the new block would drop what the old one held. Removing it stays allowed: that is an explicit act, and
//! nothing of the old block is written back.

mod support;

use pvec_components::{Calibration, Provenance, ScaleClaim};
use pvec_container::integrity::Integrity;
use pvec_container::writer::recalibrate;
use support::art::{Art, rebuild};
use support::fixtures::mixed;

fn scale_only(metres: f64) -> Calibration {
    Calibration {
        scale: Some(ScaleClaim {
            metres_per_source_unit: metres,
            provenance: Provenance::Manual,
            uncertainty: None,
            note: String::new(),
        }),
        georeference: None,
        external_id: String::new(),
        ext: None,
    }
}

/// A file whose kind 11 block says version 3.
fn newer() -> Vec<u8> {
    let mut w = mixed().load(&[]).expect("the fixture loads");
    w.calibration(&scale_only(0.25)).expect("a valid calibration");
    let art = Art::new(w.finish().expect("the fixture writes"));
    rebuild(&art, Integrity::Full, |_, blocks| {
        let b = blocks.iter_mut().find(|b| b.kind == 11).expect("a calibration block");
        b.stored[4..6].copy_from_slice(&3u16.to_le_bytes());
    })
    .bytes
}

#[test]
fn replacing_a_block_of_an_unknown_version_is_refused_with_cal_13() {
    let bytes = newer();
    match recalibrate(&bytes, Some(&scale_only(0.5))) {
        Err(e) => assert_eq!(e.rule(), "CAL-13"),
        Ok(_) => panic!("a block of version 3 was replaced"),
    }
}

#[test]
fn removing_a_block_of_an_unknown_version_is_allowed() {
    let out = recalibrate(&newer(), None).expect("removal is an explicit act");
    assert!(Art::new(out).entries.iter().all(|e| e.kind != 11));
}

#[test]
fn replacing_a_known_version_still_works() {
    let mut w = mixed().load(&[]).unwrap();
    w.calibration(&scale_only(0.25)).unwrap();
    let bytes = w.finish().unwrap();
    assert!(recalibrate(&bytes, Some(&scale_only(0.5))).is_ok());
}
