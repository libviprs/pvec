//! Issue #338 (E2.3): `tessellate` still gives, bit for bit, what it gave before the rewrite, with the same errors.
//! The table was taken from the old algorithm (main at 0ccc6a1, where `tessellate_into` does not exist), so a change
//! of any vertex or any error shows here. Set `PVEC_PRINT_GOLDEN` to print the table instead of checking it.

mod support;

use pvec::Tessellate;
use support::{contexts, curves, digest};

/// (curve, context, digest of the result)
const GOLDEN: &[(&str, usize, u64)] = &[
    ("trimmed line", 0, 0x71721d2fac05dcdf),
    ("trimmed line", 1, 0x71721d2fac05dcdf),
    ("trimmed line", 2, 0xb2abcf3538cec00f),
    ("trimmed line", 3, 0xc37cc4b0d588bfd5),
    ("trimmed line", 4, 0x71721d2fac05dcdf),
    ("trimmed line", 5, 0x71721d2fac05dcdf),
    ("trimmed line", 6, 0x06ab25691db0b481),
    ("trimmed line", 7, 0xcccc66cce10c076f),
    ("trimmed line", 8, 0xa56949737cda1186),
    ("polyline", 0, 0x9a44a60416498642),
    ("polyline", 1, 0x9a44a60416498642),
    ("polyline", 2, 0x9a44a60416498642),
    ("polyline", 3, 0x7a9a9f3295ffb2ef),
    ("polyline", 4, 0x9a44a60416498642),
    ("polyline", 5, 0xaf4cc36cb8bf524a),
    ("polyline", 6, 0x06ab25691db0b481),
    ("polyline", 7, 0xcccc66cce10c076f),
    ("polyline", 8, 0xa56949737cda1186),
    ("circle", 0, 0xf299d98f2216fb7d),
    ("circle", 1, 0x529e89b01a7cd9a5),
    ("circle", 2, 0x76810109377949ad),
    ("circle", 3, 0x16a6890507005b27),
    ("circle", 4, 0xeda0f6f8ce39fa9f),
    ("circle", 5, 0x5c3abb836db32d8f),
    ("circle", 6, 0x06ab25691db0b481),
    ("circle", 7, 0xcccc66cce10c076f),
    ("circle", 8, 0xa56949737cda1186),
    ("ellipse", 0, 0xacdcff3a24d8b681),
    ("ellipse", 1, 0xcbbc47d6e120da03),
    ("ellipse", 2, 0x2d4082449b2ecdf1),
    ("ellipse", 3, 0x70ece6fa381fbeac),
    ("ellipse", 4, 0xb6baf135babc4a84),
    ("ellipse", 5, 0xbf284ba1bf29256c),
    ("ellipse", 6, 0x06ab25691db0b481),
    ("ellipse", 7, 0xcccc66cce10c076f),
    ("ellipse", 8, 0xa56949737cda1186),
    ("trimmed conic", 0, 0x990f71f9dbfb6c16),
    ("trimmed conic", 1, 0xef7a88c6cad8a572),
    ("trimmed conic", 2, 0x4ac0432d4d550a46),
    ("trimmed conic", 3, 0x626cb78980dfae53),
    ("trimmed conic", 4, 0xedf68a07b28a9d20),
    ("trimmed conic", 5, 0x52d76551e3f5397d),
    ("trimmed conic", 6, 0x06ab25691db0b481),
    ("trimmed conic", 7, 0xcccc66cce10c076f),
    ("trimmed conic", 8, 0xa56949737cda1186),
    ("trimmed conic reversed", 0, 0x25a1278af37ca8a4),
    ("trimmed conic reversed", 1, 0xfc70bfe988c59447),
    ("trimmed conic reversed", 2, 0xea6841074637c8b4),
    ("trimmed conic reversed", 3, 0x6838cd4d4cd653eb),
    ("trimmed conic reversed", 4, 0x4243767fc12b44f3),
    ("trimmed conic reversed", 5, 0xc2ee7fcb5d1ff419),
    ("trimmed conic reversed", 6, 0x06ab25691db0b481),
    ("trimmed conic reversed", 7, 0xcccc66cce10c076f),
    ("trimmed conic reversed", 8, 0xa56949737cda1186),
    ("bezier", 0, 0xae3325efe3d74aaf),
    ("bezier", 1, 0x94dde3d01629135e),
    ("bezier", 2, 0x657c44dea86fab1f),
    ("bezier", 3, 0x4b20898d0f358bb2),
    ("bezier", 4, 0x50d26741943ce7af),
    ("bezier", 5, 0x35bb18ecf61125f9),
    ("bezier", 6, 0x06ab25691db0b481),
    ("bezier", 7, 0xcccc66cce10c076f),
    ("bezier", 8, 0xa56949737cda1186),
    ("bspline", 0, 0x6f980a6e426c626a),
    ("bspline", 1, 0xdc86d4220a0fba7d),
    ("bspline", 2, 0x4e85eaafbed0703a),
    ("bspline", 3, 0x221a65bd7adc88ac),
    ("bspline", 4, 0x4c80a95a1c3f08e6),
    ("bspline", 5, 0xba207d73ff3217d0),
    ("bspline", 6, 0x06ab25691db0b481),
    ("bspline", 7, 0xcccc66cce10c076f),
    ("bspline", 8, 0xa56949737cda1186),
    ("big bspline", 0, 0xb95561cc6321bf4e),
    ("big bspline", 1, 0x8ed8a4cca4ce5946),
    ("big bspline", 2, 0xcd2aa99d2eac951e),
    ("big bspline", 3, 0x4d3b9a402656934e),
    ("big bspline", 4, 0xa87eed315f9a7724),
    ("big bspline", 5, 0xa309ea5f27db4dd8),
    ("big bspline", 6, 0x06ab25691db0b481),
    ("big bspline", 7, 0xcccc66cce10c076f),
    ("big bspline", 8, 0xa56949737cda1186),
    ("rational quarter", 0, 0x7ce7211e7f7d5648),
    ("rational quarter", 1, 0x6277a713d67b0fec),
    ("rational quarter", 2, 0x51c8c22092e20cd8),
    ("rational quarter", 3, 0xd3aceb6bce69c924),
    ("rational quarter", 4, 0x8a7cd194cb778b65),
    ("rational quarter", 5, 0x782453b2d1066521),
    ("rational quarter", 6, 0x06ab25691db0b481),
    ("rational quarter", 7, 0xcccc66cce10c076f),
    ("rational quarter", 8, 0xa56949737cda1186),
    ("rational degree 7", 0, 0xd75341f12ec7d990),
    ("rational degree 7", 1, 0xf83d12dec8fd1578),
    ("rational degree 7", 2, 0x89c629e20c4da9e0),
    ("rational degree 7", 3, 0xec87dbda4c4ad800),
    ("rational degree 7", 4, 0x602a8c5266cec06d),
    ("rational degree 7", 5, 0xd3d33b0e51c68d3e),
    ("rational degree 7", 6, 0x06ab25691db0b481),
    ("rational degree 7", 7, 0xcccc66cce10c076f),
    ("rational degree 7", 8, 0xa56949737cda1186),
    ("composite", 0, 0x661405497ff1e2b1),
    ("composite", 1, 0xef6298209e5bc313),
    ("composite", 2, 0x0b3e7da7e19fa9a1),
    ("composite", 3, 0x0a471bb851f93d6c),
    ("composite", 4, 0x1542e26935672282),
    ("composite", 5, 0xd2e27852e17dae83),
    ("composite", 6, 0x06ab25691db0b481),
    ("composite", 7, 0xcccc66cce10c076f),
    ("composite", 8, 0xa56949737cda1186),
];

#[test]
fn issue_338_tessellate_gives_what_it_gave_before_the_rewrite() {
    let mut got = Vec::new();
    for (name, curve) in curves() {
        for (i, ctx) in contexts().iter().enumerate() {
            got.push((name, i, digest(&curve.tessellate(ctx))));
        }
    }
    if std::env::var_os("PVEC_PRINT_GOLDEN").is_some() {
        for (name, i, d) in &got {
            println!("    ({name:?}, {i}, {d:#018x}),");
        }
        return;
    }
    assert_eq!(got.len(), GOLDEN.len(), "the fixtures and the table disagree");
    for (g, w) in got.iter().zip(GOLDEN) {
        assert_eq!(g, w, "{} under context {}", w.0, w.1);
    }
}
