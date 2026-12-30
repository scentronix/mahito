//! The sizes of threads, worked out from the standards: ISO 261, 724 and 965-1 for metric ones, and
//! ASME B1.1 for inch ones.
//!
//! A thread that is not modelled is a smooth cylinder, as wide as the thread is where it is widest on a
//! shaft, or narrowest in a hole: halfway between the limits of its class, as Fusion has it.

use crate::ModelError;

/// What Fusion calls the two standards.
pub const METRIC: &str = "ISO Metric profile";
pub const INCH: &str = "ANSI Unified Screw Threads";
pub const TYPES: [&str; 2] = [METRIC, INCH];

/// What a thread measures, in centimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Measures {
    /// The size as it is listed: `10.0`, `0.19(#10)`.
    pub size: String,
    pub pitch: f64,
    pub major: f64,
    pub minor: f64,
    pub pitch_diameter: f64,
}

/// One thread of a standard: a diameter with a pitch.
#[derive(Clone, Debug)]
struct Entry {
    size: String,
    designation: String,
    /// In millimetres, or inches.
    d: f64,
    p: f64,
    series: Series,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Series {
    Metric,
    /// UNC and UNF, for which the length of engagement is the diameter.
    Coarse,
    /// UNEF, for which it is nine pitches.
    ExtraFine,
}

// --- metric ------------------------------------------------------------------------------------

/// The diameters of ISO 261 with their pitches, the coarse one first where there is one. Those up to
/// M2.2 have only that: ISO 965-1 has no tolerances for class 6H of the finer ones. M230x8, M270x8 and
/// M290x8, which the standard has, are left out because Fusion has none.
const ISO_261: &[(&[f64], &[f64])] = &[
    (&[1.0, 1.1, 1.2], &[0.25]),
    (&[1.4], &[0.3]),
    (&[1.6, 1.8], &[0.35]),
    (&[2.0], &[0.4]),
    (&[2.2], &[0.45]),
    (&[2.5], &[0.45, 0.35]),
    (&[3.0], &[0.5, 0.35]),
    (&[3.5], &[0.6, 0.35]),
    (&[4.0], &[0.7, 0.5]),
    (&[4.5], &[0.75, 0.5]),
    (&[5.0], &[0.8, 0.5]),
    (&[5.5], &[0.5]),
    (&[6.0, 7.0], &[1.0, 0.75]),
    (&[8.0, 9.0], &[1.25, 1.0, 0.75]),
    (&[10.0], &[1.5, 1.25, 1.0, 0.75]),
    (&[11.0], &[1.5, 1.0, 0.75]),
    (&[12.0], &[1.75, 1.5, 1.25, 1.0]),
    (&[14.0], &[2.0, 1.5, 1.25, 1.0]),
    (&[15.0, 17.0], &[1.5, 1.0]),
    (&[16.0], &[2.0, 1.5, 1.0]),
    (&[18.0, 20.0, 22.0], &[2.5, 2.0, 1.5, 1.0]),
    (&[24.0, 27.0], &[3.0, 2.0, 1.5, 1.0]),
    (&[25.0, 28.0], &[2.0, 1.5, 1.0]),
    (&[26.0, 35.0, 38.0], &[1.5]),
    (&[30.0], &[3.5, 3.0, 2.0, 1.5, 1.0]),
    (&[32.0], &[2.0, 1.5]),
    (&[33.0], &[3.5, 3.0, 2.0, 1.5]),
    (&[36.0, 39.0], &[4.0, 3.0, 2.0, 1.5]),
    (&[40.0, 50.0], &[3.0, 2.0, 1.5]),
    (&[42.0, 45.0], &[4.5, 4.0, 3.0, 2.0, 1.5]),
    (&[48.0, 52.0], &[5.0, 4.0, 3.0, 2.0, 1.5]),
    (&[55.0, 58.0, 62.0, 65.0, 75.0], &[4.0, 3.0, 2.0, 1.5]),
    (&[56.0, 60.0], &[5.5, 4.0, 3.0, 2.0, 1.5]),
    (&[64.0, 68.0], &[6.0, 4.0, 3.0, 2.0, 1.5]),
    (&[70.0, 72.0, 76.0, 80.0], &[6.0, 4.0, 3.0, 2.0, 1.5]),
    (&[78.0, 82.0], &[2.0]),
    (&[85.0, 90.0, 95.0, 100.0, 105.0, 110.0, 115.0, 120.0, 135.0, 145.0], &[6.0, 4.0, 3.0, 2.0]),
    (&[125.0, 130.0, 140.0, 150.0], &[8.0, 6.0, 4.0, 3.0, 2.0]),
    (&[155.0, 165.0, 175.0, 185.0, 195.0, 205.0, 215.0, 225.0, 235.0, 245.0], &[6.0, 4.0, 3.0]),
    (&[160.0, 170.0, 180.0, 190.0, 200.0, 210.0, 220.0, 240.0, 250.0], &[8.0, 6.0, 4.0, 3.0]),
    (&[230.0], &[6.0, 4.0, 3.0]),
    (&[255.0, 265.0, 270.0, 275.0, 285.0, 290.0, 295.0], &[6.0, 4.0]),
    (&[260.0, 280.0, 300.0], &[8.0, 6.0, 4.0]),
];

/// The threads that ASME B1.13M has limits of, by their pitch.
const B1_13M: &[(f64, &[f64])] = &[
    (0.35, &[1.6]),
    (0.4, &[2.0]),
    (0.45, &[2.5]),
    (0.5, &[3.0]),
    (0.6, &[3.5]),
    (0.7, &[4.0]),
    (0.75, &[10.0]),
    (0.8, &[5.0]),
    (1.0, &[6.0, 8.0, 12.0, 15.0, 17.0, 20.0]),
    (1.25, &[8.0, 10.0, 12.0]),
    (
        1.5,
        &[
            10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0,
            80.0,
        ],
    ),
    (1.75, &[12.0]),
    (
        2.0,
        &[
            14.0, 16.0, 24.0, 27.0, 30.0, 33.0, 36.0, 39.0, 42.0, 48.0, 56.0, 64.0, 72.0, 80.0, 85.0, 90.0, 95.0,
            100.0, 105.0, 110.0, 120.0, 130.0, 140.0, 150.0,
        ],
    ),
    (2.5, &[20.0, 22.0]),
    (3.0, &[24.0, 27.0, 160.0, 170.0, 180.0, 190.0, 200.0]),
    (3.5, &[30.0]),
    (4.0, &[36.0]),
    (4.5, &[42.0]),
    (5.0, &[48.0]),
    (5.5, &[56.0]),
    (6.0, &[64.0, 72.0, 80.0, 90.0, 100.0]),
];

/// ISO 965-1, in micrometres: for each pitch the gap that `g` leaves, and the tolerances of grade 6 for
/// the major diameter of a shaft and the minor diameter of a hole. They follow from the pitch:
/// `15 + 11 P`, `180 P^(2/3) - 3.15 / √P`, and `433 P - 190 P^1.22` below 1 mm or `230 P^0.7` from there
/// on, rounded to a preferred number. The standard moved some to the next one, so they are listed.
/// It has no grade 6 in a hole for 0.25 mm: that one is the formula's.
const CRESTS: &[(f64, i64, i64, i64)] = &[
    (0.25, 18, 67, 71),
    (0.3, 18, 75, 85),
    (0.35, 19, 85, 100),
    (0.4, 19, 95, 112),
    (0.45, 20, 100, 125),
    (0.5, 20, 106, 140),
    (0.6, 21, 125, 160),
    (0.7, 22, 140, 180),
    (0.75, 22, 140, 190),
    (0.8, 24, 150, 200),
    (1.0, 26, 180, 236),
    (1.25, 28, 212, 265),
    (1.5, 32, 236, 300),
    (1.75, 34, 265, 335),
    (2.0, 38, 280, 375),
    (2.5, 42, 335, 450),
    (3.0, 48, 375, 500),
    (3.5, 53, 425, 560),
    (4.0, 60, 475, 600),
    (4.5, 63, 500, 670),
    (5.0, 71, 530, 710),
    (5.5, 75, 560, 750),
    (6.0, 80, 600, 800),
    (8.0, 100, 710, 1000),
];

/// The same for the pitch diameter of a shaft, up to each diameter: `90 P^0.4 d^0.1`, with the middle
/// of the range for `d`. That of a hole is five preferred numbers higher.
const FLANKS: &[(f64, &[(f64, i64)])] = &[
    (1.4, &[(0.25, 53), (0.3, 56)]),
    (2.8, &[(0.35, 63), (0.4, 67), (0.45, 71)]),
    (5.6, &[(0.35, 67), (0.5, 75), (0.6, 85), (0.7, 90), (0.75, 90), (0.8, 95)]),
    (11.2, &[(0.75, 100), (1.0, 112), (1.25, 118), (1.5, 132)]),
    (22.4, &[(1.0, 118), (1.25, 132), (1.5, 140), (1.75, 150), (2.0, 160), (2.5, 170)]),
    (45.0, &[(1.0, 125), (1.5, 150), (2.0, 170), (3.0, 200), (3.5, 212), (4.0, 224), (4.5, 236)]),
    (90.0, &[(1.5, 160), (2.0, 180), (3.0, 212), (4.0, 236), (5.0, 250), (5.5, 265), (6.0, 280)]),
    (180.0, &[(2.0, 190), (3.0, 224), (4.0, 250), (6.0, 300), (8.0, 335)]),
    (355.0, &[(3.0, 250), (4.0, 280), (6.0, 315), (8.0, 355)]),
];

/// The preferred numbers of the series R40 from 100 to 950.
const R40: [i64; 40] = [
    100, 106, 112, 118, 125, 132, 140, 150, 160, 170, 180, 190, 200, 212, 224, 236, 250, 265, 280, 300, 315, 335, 355,
    375, 400, 425, 450, 475, 500, 530, 560, 600, 630, 670, 710, 750, 800, 850, 900, 950,
];

/// A tolerance so many preferred numbers higher. Two digits are rounded, a half to the even one.
fn stepped(tolerance: i64, steps: i64) -> i64 {
    let in_hundreds = |i: i64| (R40[i.rem_euclid(40) as usize], i.div_euclid(40));
    let value = |i: i64| match in_hundreds(i) {
        (n, 0) => n,
        (n, up) if up > 0 => n * 10_i64.pow(up as u32),
        (n, down) => (n as f64 / 10_f64.powi(-down as i32)).round_ties_even() as i64,
    };
    let from = (-80..80).find(|i| value(*i) == tolerance).unwrap_or(0);
    value(from + steps)
}

/// A tolerance of grade 6 for another grade: each is four preferred numbers.
fn graded(tolerance: i64, grade: i64) -> i64 {
    stepped(tolerance, 4 * (grade - 6))
}

fn metric(entry: &Entry, class: &str, inside: bool) -> Option<[f64; 3]> {
    let (d, p) = (entry.d, entry.p);
    let &(_, gap, shaft, hole) = CRESTS.iter().find(|row| row.0 == p)?;
    let flank = FLANKS.iter().find(|(up_to, _)| d <= *up_to)?.1.iter().find(|row| row.0 == p)?.1;
    // `4g6g`: the grade and place of the pitch diameter, then those of the crest. `6H` is both.
    let digits = |text: &str| text.chars().next().and_then(|c| c.to_digit(10)).map(i64::from);
    let (flanks, crests) = (digits(class)?, digits(&class[class.len() - 2..])?);
    // Four that Fusion has otherwise than the standard, which makes them what is right here.
    let gap = if (d, p) == (33.0, 3.5) { 32.0 } else { gap as f64 };
    let amiss = match (d, p, class) {
        (24.0, 3.0, "4g6g") => 10.0,
        (80.0, 4.0, _) => 62.5,
        (225.0, 6.0, _) => -112.5,
        _ => 0.0,
    };
    // All in micrometres. Fusion takes the basic sizes in whole ones where the American standard has the
    // thread, and what is halfway to a tenth.
    let listed = B1_13M.iter().any(|(pitch, sizes)| *pitch == p && sizes.contains(&d));
    let tenth = |um: f64| (um * 10.0 + 1e-6).round() / 10.0;
    let basic = |mm: f64| if listed { (mm * 1e3).round() } else { mm * 1e3 };
    let (major, pitch, minor) = (d * 1e3, basic(d - 0.649_519_053 * p), basic(d - 1.082_531_755 * p));
    let halves = if inside {
        let wide = graded(stepped(flank, 5), flanks) as f64;
        // The flanks go on to an eighth of a pitch, 1/24 of the triangle's height, beyond the basic size.
        let most = major + wide + tenth(144.337_567 * p);
        let most = if listed { most.round_ties_even() } else { most };
        [major + most, 2.0 * minor + graded(hole, crests) as f64, 2.0 * pitch + wide]
    } else {
        let narrow = graded(flank, flanks) as f64;
        let least = pitch - gap - narrow;
        [
            2.0 * (major - gap - amiss) - graded(shaft, crests) as f64,
            minor - gap + least - basic(0.616_025_404 * p),
            pitch - gap + least,
        ]
    };
    Some(halves.map(|both| tenth(both / 2.0) * 1e-4))
}

// --- inch --------------------------------------------------------------------------------------

/// The diameters below a quarter inch, by number: 0.06 and 0.013 for each.
fn numbered(n: u32) -> f64 {
    f64::from(60 + 13 * n) / 1000.0
}

/// The sizes of ASME B1.1 with their threads per inch: UNC, UNF and UNEF. A size below a quarter inch is
/// a number, the others are sixteenths.
const NUMBERS: &[(u32, [f64; 3])] = &[
    (0, [0.0, 80.0, 0.0]),
    (1, [64.0, 72.0, 0.0]),
    (2, [56.0, 64.0, 0.0]),
    (3, [48.0, 56.0, 0.0]),
    (4, [40.0, 48.0, 0.0]),
    (5, [40.0, 44.0, 0.0]),
    (6, [32.0, 40.0, 0.0]),
    (8, [32.0, 36.0, 0.0]),
    (10, [24.0, 32.0, 0.0]),
    (12, [24.0, 28.0, 32.0]),
];
const SIXTEENTHS: &[(u32, [f64; 3])] = &[
    (4, [20.0, 28.0, 32.0]),
    (5, [18.0, 24.0, 32.0]),
    (6, [16.0, 24.0, 32.0]),
    (7, [14.0, 20.0, 28.0]),
    (8, [13.0, 20.0, 28.0]),
    (9, [12.0, 18.0, 24.0]),
    (10, [11.0, 18.0, 24.0]),
    (11, [0.0, 0.0, 24.0]),
    (12, [10.0, 16.0, 20.0]),
    (13, [0.0, 0.0, 20.0]),
    (14, [9.0, 14.0, 20.0]),
    (15, [0.0, 0.0, 20.0]),
    (16, [8.0, 12.0, 20.0]),
    (17, [0.0, 0.0, 18.0]),
    (18, [7.0, 12.0, 18.0]),
    (19, [0.0, 0.0, 18.0]),
    (20, [7.0, 12.0, 18.0]),
    (21, [0.0, 0.0, 18.0]),
    (22, [6.0, 12.0, 18.0]),
    (23, [0.0, 0.0, 18.0]),
    (24, [6.0, 12.0, 18.0]),
    (25, [0.0, 0.0, 18.0]),
    (26, [0.0, 0.0, 18.0]),
    (27, [0.0, 0.0, 18.0]),
    (28, [5.0, 0.0, 0.0]),
    (32, [4.5, 0.0, 0.0]),
    (36, [4.5, 0.0, 0.0]),
    (40, [4.0, 0.0, 0.0]),
    (44, [4.0, 0.0, 0.0]),
    (48, [4.0, 0.0, 0.0]),
    (52, [4.0, 0.0, 0.0]),
    (56, [4.0, 0.0, 0.0]),
    (60, [4.0, 0.0, 0.0]),
    (64, [4.0, 0.0, 0.0]),
];

/// A number of sixteenths as it is said: `1/4`, `1 1/8`, `2`.
fn fraction(sixteenths: u32) -> String {
    let (whole, mut top, mut below) = (sixteenths / 16, sixteenths % 16, 16);
    while top > 0 && top % 2 == 0 {
        (top, below) = (top / 2, below / 2);
    }
    match (whole, top) {
        (_, 0) => whole.to_string(),
        (0, _) => format!("{top}/{below}"),
        _ => format!("{whole} {top}/{below}"),
    }
}

fn inch(entry: &Entry, class: &str, inside: bool) -> Option<[f64; 3]> {
    let (d, p) = (entry.d, entry.p);
    // Counted in ten-thousandths of an inch, to which the standard rounds.
    let round = |inches: f64| (inches * 1e4).round() as i64;
    let root = (p * p).cbrt();
    let engaged = if entry.series == Series::ExtraFine { 9.0 * p } else { d };
    let flank = 0.0015 * d.cbrt() + 0.0015 * engaged.sqrt() + 0.015 * root;
    let (basic, basic_pitch, basic_minor) = (round(d), round(d - 0.649_519_053 * p), round(d - 1.082_531_755 * p));
    // Halfway, to a ten-thousandth as well: a half goes up.
    let middle = |a: i64, b: i64| (a + b + 1).div_euclid(2) as f64 * 1e-4 * 2.54;
    let of_class = |one, two, three| match class.as_bytes().first() {
        Some(b'1') => one,
        Some(b'2') => two,
        _ => three,
    };
    Some(if inside {
        let pitch = round(flank * of_class(1.95, 1.3, 0.975));
        let fine = 0.05 * root + 0.03 * p / d - 0.002;
        let coarse = 0.25 * p - 0.4 * p * p;
        let crest = if class == "3B" {
            fine.max(if p > 1.0 / 12.5 { 0.12 * p } else { 0.23 * p - 1.5 * p * p })
        } else if d < 0.25 {
            fine.max(coarse)
        } else {
            coarse
        };
        let most = basic_minor + round(crest.min(0.394 * p));
        // From number 6 on the limits have three digits, but for the upper one of class 3B.
        let three = |n: i64| if d < 0.138 { n } else { (n as f64 / 10.0).round() as i64 * 10 };
        [
            middle(basic, basic), // it has no upper limit
            middle(three(basic_minor), if class == "3B" { most } else { three(most) }),
            middle(basic_pitch, basic_pitch + pitch),
        ]
    } else {
        let gap = if class == "3A" { 0 } else { round(0.3 * flank) };
        let (major, pitch) = (basic - gap, basic_pitch - gap);
        let least = pitch - round(flank * of_class(1.5, 1.0, 0.75));
        let minor = major - round(1.190_784_93 * p); // of a rounded root
        [middle(major, major - round(root * of_class(0.09, 0.06, 0.06))), middle(minor, minor), middle(pitch, least)]
    })
}

// --- looking them up ---------------------------------------------------------------------------

/// A size as it is listed, with a digit behind the point at least.
fn listed(d: f64) -> String {
    format!("{d:?}")
}

fn entries(kind: &str) -> Vec<Entry> {
    if kind == METRIC {
        let all = ISO_261.iter().flat_map(|(sizes, pitches)| sizes.iter().map(move |d| (*d, *pitches)));
        let one = |(d, p): (f64, f64)| Entry {
            size: listed(d),
            designation: format!("M{d}x{p}"),
            d,
            p,
            series: Series::Metric,
        };
        let mut out: Vec<Entry> = all.flat_map(|(d, pitches)| pitches.iter().map(move |p| one((d, *p)))).collect();
        out.sort_by(|a, b| a.d.total_cmp(&b.d)); // each size keeps its pitches in order
        return out;
    }
    if kind != INCH {
        return Vec::new();
    }
    let numbers = NUMBERS.iter().map(|(n, threads)| {
        let d = numbered(*n);
        (d, format!("{}(#{n})", listed(d)), n.to_string(), threads)
    });
    let sixteenths = SIXTEENTHS.iter().map(|(n, threads)| {
        let d = f64::from(*n) / 16.0;
        (d, listed(d), fraction(*n), threads)
    });
    let series = [("UNC", Series::Coarse), ("UNF", Series::Coarse), ("UNEF", Series::ExtraFine)];
    numbers
        .chain(sixteenths)
        .flat_map(|(d, size, said, threads)| {
            let there = threads.iter().zip(series).filter(|(n, _)| **n > 0.0);
            let one = move |(n, (name, series)): (&f64, (&str, Series))| Entry {
                size: size.clone(),
                designation: format!("{said}-{n} {name}"),
                d,
                p: 1.0 / n,
                series,
            };
            there.map(one).collect::<Vec<_>>()
        })
        .collect()
}

fn classes_of(entry: &Entry, inside: bool) -> &'static [&'static str] {
    match (entry.series, inside) {
        (Series::Metric, true) => &["6H"],
        (Series::Metric, false) => &["4g6g", "6g"],
        (Series::Coarse, true) if entry.d >= 0.25 => &["1B", "2B", "3B"],
        (Series::Coarse, false) if entry.d >= 0.25 => &["1A", "2A", "3A"],
        (_, true) => &["2B", "3B"],
        (_, false) => &["2A", "3A"],
    }
}

/// The sizes there are of a type of thread.
pub fn sizes(kind: &str) -> Vec<String> {
    let mut out: Vec<String> = entries(kind).into_iter().map(|e| e.size).collect();
    out.dedup();
    out
}

/// The threads there are of a size.
pub fn designations(kind: &str, size: &str) -> Vec<String> {
    entries(kind).into_iter().filter(|e| e.size == size).map(|e| e.designation).collect()
}

/// The classes there are of a thread, in a hole or on a shaft.
pub fn classes(kind: &str, designation: &str, inside: bool) -> &'static [&'static str] {
    entries(kind).iter().find(|e| e.designation == designation).map_or(&[], |e| classes_of(e, inside))
}

/// Whether it is written as threads are, so that Fusion may know it: `M10x1.12`, `1/4-24 UNS`.
fn well_formed(kind: &str, designation: &str) -> bool {
    let number = |text: &str| text.parse::<f64>().is_ok();
    if kind == METRIC {
        return designation
            .strip_prefix('M')
            .and_then(|d| d.split_once('x'))
            .is_some_and(|(d, p)| number(d) && number(p));
    }
    let threads = designation.rsplit_once(" UN").and_then(|(size, _)| size.rsplit_once('-'));
    threads.is_some_and(|(_, n)| number(n))
}

/// What a thread measures. If there is none like it, the error says what there is.
pub fn measures(kind: &str, designation: &str, class: &str, inside: bool) -> Result<Measures, ModelError> {
    let all = entries(kind);
    if all.is_empty() {
        let why = format!("Mahito has no threads of the type '{kind}'. It has {}.", TYPES.join(" and "));
        return Err(ModelError::new("NEEDS_FUSION", why));
    }
    let Some(entry) = all.iter().find(|e| e.designation == designation) else {
        // Those of the same size, if there are any.
        let start = |text: &str| text.split(['x', '-']).next().unwrap_or_default().to_owned();
        let near: Vec<&str> =
            all.iter().filter(|e| start(&e.designation) == start(designation)).map(|e| &*e.designation).collect();
        let has = if near.is_empty() {
            let (first, last) = (&all[0].designation, &all[all.len() - 1].designation);
            format!("They are written like {first}, and go up to {last}.")
        } else {
            format!("Of that size it has {}.", near.join(", "))
        };
        let code = if well_formed(kind, designation) { "NEEDS_FUSION" } else { "MODEL_ERROR" };
        return Err(ModelError::new(code, format!("Mahito has no thread '{designation}' of the type '{kind}'. {has}")));
    };
    let known = classes_of(entry, inside);
    if !known.contains(&class) {
        let place = if inside { "in a hole" } else { "on a shaft" };
        let why = format!("There is no class '{class}' for {designation} {place}, only {}.", known.join(", "));
        return Err(ModelError::new("MODEL_ERROR", why));
    }
    let is_metric = entry.series == Series::Metric;
    let found = if is_metric { metric(entry, class, inside) } else { inch(entry, class, inside) };
    let [major, minor, pitch_diameter] =
        found.ok_or_else(|| ModelError::new("NEEDS_FUSION", format!("{designation} is not in the tables.")))?;
    let pitch = entry.p * if is_metric { 0.1 } else { 2.54 };
    Ok(Measures { size: entry.size.clone(), pitch, major, minor, pitch_diameter })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(designation: &str, class: &str, inside: bool) -> Measures {
        let kind = if designation.starts_with('M') { METRIC } else { INCH };
        measures(kind, designation, class, inside).unwrap()
    }

    /// Limits in millimetres. M8x1 is as ASME B1.13M prints it, the others are worked out by hand: the basic
    /// size of ISO 724, less the gap that `g` leaves, and the tolerance of ISO 965-1.
    #[test]
    fn metric_threads_are_halfway_between_their_limits() {
        type Limits = Option<[f64; 2]>;
        let rows: &[(&str, &str, Limits, Limits, Limits)] = &[
            // the major, the minor and the pitch diameter
            ("M8x1", "6g", Some([7.794, 7.974]), Some([6.596, 6.891]), Some([7.212, 7.324])),
            ("M10x1.5", "6g", Some([9.732, 9.968]), Some([7.938, 8.344]), Some([8.862, 8.994])),
            ("M10x1.5", "6H", Some([10.0, 10.396]), Some([8.376, 8.676]), Some([9.026, 9.206])),
            ("M10x1.25", "6H", Some([10.0, 10.340]), Some([8.647, 8.912]), Some([9.188, 9.348])),
            ("M3x0.5", "6g", Some([2.874, 2.980]), None, Some([2.580, 2.655])),
            ("M3x0.5", "6H", None, Some([2.459, 2.599]), Some([2.675, 2.775])),
            ("M6x1", "6H", None, Some([4.917, 5.153]), Some([5.350, 5.500])),
            // Not in the American standard, so not from sizes in whole micrometres.
            ("M10x1", "6g", Some([9.794, 9.974]), None, Some([9.212_48, 9.324_48])),
            ("M10x1", "6H", None, Some([8.917_47, 9.153_47]), None),
            ("M9x1.25", "6H", None, Some([7.646_84, 7.911_84]), None),
            ("M18x2.5", "6H", None, Some([15.293_67, 15.743_67]), None),
        ];
        for &(designation, class, major, minor, pitch) in rows {
            let is = of(designation, class, class.ends_with('H'));
            for (is, limits) in [(is.major, major), (is.minor, minor), (is.pitch_diameter, pitch)] {
                let Some([low, high]) = limits else { continue };
                // To a tenth of a micrometre.
                assert!((is * 10.0 - (low + high) / 2.0).abs() < 5.1e-5, "{designation} {class}: {is}, not {limits:?}");
            }
        }
    }

    /// The four that Fusion 2707.1.38 has otherwise than the standard, measured there.
    #[test]
    fn four_threads_are_as_fusion_has_them() {
        for (designation, class, major) in
            [("M24x3", "4g6g", 2.37545), ("M33x3.5", "6g", 3.27555), ("M80x4", "6g", 7.964), ("M225x6", "6g", 22.47325)]
        {
            let is = of(designation, class, false).major;
            assert!((is - major).abs() < 1e-9, "{designation} {class}: {is}, not {major}");
        }
    }

    /// The limits that the standards print: the major diameter of a shaft, the minor one of a hole.
    #[test]
    fn threads_are_between_the_limits_of_the_standards() {
        for (designation, class, limits) in [
            // ISO 965-2, in millimetres
            ("M1.6x0.35", "6g", [1.581, 1.496]),
            ("M1.6x0.35", "6H", [1.221, 1.321]),
            ("M4x0.7", "6g", [3.978, 3.838]),
            ("M4x0.7", "6H", [3.242, 3.422]),
            ("M5x0.8", "6g", [4.976, 4.826]),
            ("M5x0.8", "6H", [4.134, 4.334]),
            ("M8x1.25", "6g", [7.972, 7.760]),
            ("M8x1.25", "6H", [6.647, 6.912]),
            ("M12x1.75", "6g", [11.966, 11.701]),
            ("M12x1.75", "6H", [10.106, 10.441]),
            ("M16x2", "6H", [13.835, 14.210]),
            ("M24x3", "6g", [23.952, 23.577]),
            ("M24x3", "6H", [20.752, 21.252]),
            ("M36x4", "6g", [35.940, 35.465]),
            ("M36x4", "6H", [31.670, 32.270]),
            ("M10x1.5", "4g6g", [9.968, 9.732]),
            // ASME B1.1, in inches
            ("0-80 UNF", "2B", [0.0465, 0.0514]),
            ("4-40 UNC", "2B", [0.0849, 0.0939]),
            ("5-40 UNC", "2B", [0.0979, 0.1062]),
            ("6-32 UNC", "2B", [0.104, 0.114]),
            ("8-32 UNC", "3B", [0.1300, 0.1389]),
            ("10-24 UNC", "2B", [0.145, 0.156]),
            ("10-32 UNF", "2A", [0.1891, 0.1831]),
            ("10-32 UNF", "2B", [0.156, 0.164]),
            ("10-32 UNF", "3B", [0.1560, 0.1641]),
            ("1/4-20 UNC", "1A", [0.2489, 0.2367]),
            ("1/4-20 UNC", "2A", [0.2489, 0.2408]),
            ("1/4-20 UNC", "3A", [0.2500, 0.2419]),
            ("1/4-20 UNC", "2B", [0.196, 0.207]),
            ("1/4-20 UNC", "3B", [0.1960, 0.2067]),
            ("1/4-28 UNF", "2B", [0.211, 0.220]),
            ("3/8-16 UNC", "2A", [0.3737, 0.3643]),
            ("3/8-16 UNC", "2B", [0.307, 0.321]),
            ("1/2-13 UNC", "2A", [0.4985, 0.4876]),
            ("1/2-13 UNC", "2B", [0.417, 0.434]),
            ("1/2-13 UNC", "3B", [0.4170, 0.4284]),
            ("3/4-10 UNC", "2B", [0.642, 0.663]),
            ("1-8 UNC", "2A", [0.9980, 0.9830]),
            ("1-8 UNC", "2B", [0.865, 0.890]),
            ("1-8 UNC", "3B", [0.8650, 0.8797]),
        ] {
            let inside = class.ends_with(['H', 'B']);
            let is = of(designation, class, inside);
            // Halfway, for an inch one to 0.0001, half going up.
            let middle = if designation.starts_with('M') {
                (limits[0] + limits[1]) * 0.05
            } else {
                f64::round((limits[0] + limits[1]) * 5e3 + 1e-6) * 2.54e-4
            };
            let is = if inside { is.minor } else { is.major };
            assert!((is - middle).abs() < 1e-9, "{designation} {class}: {is}, not {middle}");
        }
    }

    /// The numbers of ISO 965-1 are typed in, so a slip would go unseen. None is more than two preferred
    /// numbers from the formula it comes from.
    #[test]
    fn tolerances_follow_their_formulas() {
        let near = |what: &str, p: f64, listed: i64, formula: f64| {
            let steps = 40.0 * (listed as f64 / formula).log10();
            assert!(steps.abs() < 2.0, "{what} of {p}: {listed}, where the formula has {formula}");
        };
        for &(p, gap, shaft, hole) in CRESTS {
            near("the gap", p, gap, 15.0 + 11.0 * p);
            near("Td", p, shaft, 180.0 * p.powf(2.0 / 3.0) - 3.15 / p.sqrt());
            near("TD1", p, hole, if p < 1.0 { 433.0 * p - 190.0 * p.powf(1.22) } else { 230.0 * p.powf(0.7) });
        }
        let mut from: f64 = 0.99;
        for &(to, row) in FLANKS {
            for &(p, flank) in row {
                let formula = 90.0 * p.powf(0.4) * (from * to).sqrt().powf(0.1);
                near("Td2", p, flank, formula);
                near("TD2", p, stepped(flank, 5), 1.32 * formula);
            }
            from = to;
        }
    }

    #[test]
    fn every_thread_that_is_listed_has_measures() {
        let mut count = 0;
        for kind in TYPES {
            for designation in sizes(kind).iter().flat_map(|size| designations(kind, size)) {
                for inside in [true, false] {
                    for class in classes(kind, &designation, inside) {
                        let is = measures(kind, &designation, class, inside).unwrap();
                        assert!(is.minor < is.pitch_diameter && is.pitch_diameter < is.major, "{designation} {class}");
                        count += 1;
                    }
                }
            }
        }
        assert!(count > 1000, "{count}");
        assert_eq!(designations(METRIC, "10.0"), ["M10x1.5", "M10x1.25", "M10x1", "M10x0.75"]);
        assert_eq!(designations(INCH, "0.216(#12)"), ["12-24 UNC", "12-28 UNF", "12-32 UNEF"]);
        assert_eq!(designations(INCH, "1.125"), ["1 1/8-7 UNC", "1 1/8-12 UNF", "1 1/8-18 UNEF"]);
    }

    #[test]
    fn what_there_is_not_is_told_with_what_there_is() {
        let fails = |kind: &str, designation: &str, class: &str| {
            measures(kind, designation, class, true).unwrap_err().to_string()
        };
        assert!(
            fails("ISO Pipe Threads", "G1/4", "A")
                .ends_with("It has ISO Metric profile and ANSI Unified Screw Threads.")
        );
        assert!(fails(METRIC, "M10x1.12", "6H").ends_with("Of that size it has M10x1.5, M10x1.25, M10x1, M10x0.75."));
        assert!(fails(METRIC, "M13x2", "6H").ends_with("They are written like M1x0.25, and go up to M300x4."));
        assert!(fails(METRIC, "M10x1.5", "6g").ends_with("There is no class '6g' for M10x1.5 in a hole, only 6H."));
        // Fusion has more pitches, but nothing for what is misspelt.
        let code =
            |kind: &str, designation: &str, class: &str| measures(kind, designation, class, true).unwrap_err().code;
        for (kind, designation) in [(METRIC, "M10x1.12"), (INCH, "1/4-24 UNS"), ("ISO Pipe Threads", "G1/4")] {
            assert_eq!(code(kind, designation, "6H"), "NEEDS_FUSION", "{designation}");
        }
        for (kind, designation, class) in
            [(METRIC, "M10", "6H"), (METRIC, "10x1.5", "6H"), (INCH, "1/4-20", "2B"), (METRIC, "M10x1.5", "7H")]
        {
            assert_eq!(code(kind, designation, class), "MODEL_ERROR", "{designation} {class}");
        }
    }
}
