//! The arithmetic of magnifying the bar's icons: where they are in a picture of the bar, how
//! they swell and part around the pointer, and how to lift them off the bar.

use crate::matching::{Icon, Plane};
use crate::pixels::Pixels;
use crate::settings::Look;

/// Distance between neighbouring icons on Fenn's bar, and the extra a divider takes, in points.
pub const PITCH: f32 = 44.0;
pub const DIVIDER: f32 = 11.0;
/// The centre of the first icon of a row that begins at the bar's left end, in points.
const START: f32 = 27.0;
/// Size of an icon, in points.
pub const ICON: f32 = 22.0;
/// What is lifted off the bar with each icon, from its centre, in points: enough for a badge
/// on its corner, but not the mark of an open app below it.
const BESIDE: f32 = 17.0;
const ABOVE: f32 = 15.0;
const BELOW: f32 = 16.0;

/// How far a badge, or the highlight behind an icon, can pull its measured centre aside, in
/// points.
const ASIDE: f32 = 7.0;

/// A step in brightness between neighbouring pixels that is an edge, not the bar's grain.
const EDGE: f32 = 24.0;
/// How far a pixel's colour is from the bar's where it starts to belong to the icon, and
/// where it wholly does. The soft glow of Fenn's highlights stays below the first.
const FAINT: f32 = 18.0;
const CLEAR: f32 = 45.0;
/// How far a pixel is from the app's own icon to be something on top of it.
const OTHER: f32 = 60.0;
/// The sizes a badge can have, in points, and how much of its box it fills at least.
const BADGE: std::ops::RangeInclusive<f32> = 7.0..=26.0;
const FILLED: f32 = 0.65;

fn furthest(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max)
}

/// The centres of the app icons in a picture of the whole bar, left to right, after those of
/// Start and search. They are the longest run of icon-sized things an even distance apart; the
/// tray, clock and plugins are closer together or uneven.
///
/// Fenn has styles that put Start and search at the bar's left end, away from the apps. The
/// apps are in the middle then, which tells even one or two of them from the rest.
pub fn icons(bar: &Plane, scale: f32) -> Vec<f32> {
    let half = (13.0 * scale) as usize;
    let (from, to) = ((bar.h / 2).saturating_sub(half).max(1), (bar.h / 2 + half).min(bar.h));
    // Two edges in a column, or a single pixel of grain would count.
    let busy = |x: &usize| {
        let edges = |y: &usize| {
            let here = bar.at(*x, *y);
            furthest(here, bar.at(*x, y - 1)) > EDGE || furthest(here, bar.at(x - 1, *y)) > EDGE
        };
        (from..to).filter(edges).take(2).count() == 2
    };
    let mut things: Vec<(usize, usize)> = Vec::new();
    for x in (1..bar.w).filter(busy) {
        match things.last_mut() {
            Some((_, end)) if ((x - *end) as f32) < 4.0 * scale => *end = x,
            _ => things.push((x, x)),
        }
    }
    let centres: Vec<f32> = things
        .iter()
        .filter(|(a, b)| (10.0 * scale..34.0 * scale).contains(&((b - a) as f32)))
        .map(|(a, b)| (a + b) as f32 / 2.0)
        .collect();
    let runs = || (0..centres.len()).map(|i| run(&centres[i..], scale));
    let near = |x: f32, place: f32| (x - place).abs() < ASIDE * scale;
    let mut start = runs().next().filter(|r| near(r[0], START * scale)).unwrap_or_default();
    let in_middle = |r: &Vec<f32>| near((r[0] + r[r.len() - 1]) / 2.0, bar.w as f32 / 2.0);
    let apps = runs()
        .max_by_key(Vec::len)
        .filter(|r| r.len() >= 3)
        .or_else(|| runs().filter(in_middle).max_by_key(Vec::len).filter(|_| !start.is_empty()))
        .unwrap_or_default();
    if apps.is_empty() || start.last() >= apps.first() {
        // There are none, or all of it is one row.
        return straighten(&apps, scale);
    }
    start.truncate(2);
    start.extend(apps);
    straighten(&start, scale)
}

/// The run that starts at the first of `centres`, with icons too faint to be seen put in.
fn run(centres: &[f32], scale: f32) -> Vec<f32> {
    let mut out = vec![centres[0]];
    for &x in &centres[1..] {
        let last = out[out.len() - 1];
        let gap = (x - last) / scale;
        let steps = (1..=3).find(|&n| (gap - n as f32 * PITCH).abs() < ASIDE);
        let divided = (gap - PITCH - DIVIDER).abs() < ASIDE;
        match steps {
            // The nearer of the two where both would do.
            Some(1) if gap > PITCH + DIVIDER / 2.0 => out.push(x),
            Some(n) => out.extend((1..=n).map(|i| last + (x - last) * i as f32 / n as f32)),
            None if divided => out.push(x),
            None => break,
        }
    }
    out
}

/// Badges and odd shapes pull a measured centre aside; the even spacing between dividers
/// tells where it should be.
fn straighten(centres: &[f32], scale: f32) -> Vec<f32> {
    let pitch = PITCH * scale;
    centres
        .chunk_by(|a, b| b - a < (PITCH + DIVIDER / 2.0) * scale)
        .flat_map(|part| {
            let mut starts: Vec<f32> = part.iter().enumerate().map(|(i, x)| x - i as f32 * pitch).collect();
            starts.sort_by(f32::total_cmp);
            let start = starts[starts.len() / 2];
            (0..part.len()).map(move |i| start + i as f32 * pitch)
        })
        .collect()
}

/// Where the icon at `x` goes with the pointer at `pointer`, and how many times its size it
/// becomes. `amount` is how far the effect has faded in; the units of the rest are free.
pub fn place(x: f32, pointer: f32, pitch: f32, amount: f32, look: &Look) -> (f32, f32) {
    let away = (x - pointer) / pitch;
    let reach = look.reach + 0.5;
    if away.abs() >= reach {
        return (x, 1.0);
    }
    let swell = (away / reach * std::f32::consts::FRAC_PI_2).cos().powi(2);
    // Nothing moves right under the pointer, so a click lands on the icon it is on, nor at
    // the edge of the wave, so the bar need not grow. In between, neighbours make way.
    let part = (away / reach * std::f32::consts::PI).sin() * 0.25 * pitch;
    let extra = (look.size - 1.0) * amount;
    (x + look.spread * extra * part, 1.0 + extra * swell)
}

/// How many of the row's first icons may be Start and search rather than apps: those before
/// the divider.
pub fn leading(icons: &[f32], scale: f32) -> usize {
    let divider = icons.windows(2).position(|w| w[1] - w[0] > (PITCH + DIVIDER / 2.0) * scale);
    divider.map_or(0, |i| i + 1).min(2)
}

/// An app's own icon where it was recognised on the bar.
pub struct Face<'a> {
    pub icon: &'a Icon,
    /// Its left upper corner.
    pub x: usize,
    pub y: usize,
}

/// A piece of the bar, or of what is on it.
pub struct Piece {
    /// Left, top, right and bottom on the bar.
    pub at: [usize; 4],
    pub pixels: Pixels,
}

impl Piece {
    /// `pixel` gives the colour and share of each place on the bar.
    fn new(at: [usize; 4], pixel: impl Fn(usize, usize) -> ([f32; 3], f32)) -> Piece {
        let [left, top, right, bottom] = at;
        let mut bgra = Vec::with_capacity((right - left) * (bottom - top) * 4);
        for (y, x) in (top..bottom).flat_map(|y| (left..right).map(move |x| (y, x))) {
            let (colour, solid) = pixel(x, y);
            let [r, g, b] = colour.map(|c| c.clamp(0.0, solid * 255.0).round() as u8);
            bgra.extend([b, g, r, (solid * 255.0).round() as u8]);
        }
        Piece { at, pixels: Pixels { bgra, width: (right - left) as u32, height: (bottom - top) as u32 } }
    }
}

/// The box around the icon at `x` that is taken off the bar with it.
pub fn surroundings(x: f32, width: usize, height: usize, scale: f32) -> [usize; 4] {
    let (beside, middle) = (BESIDE * scale, height as f32 / 2.0);
    let within = |v: f32, most: usize| v.round().clamp(0.0, most as f32) as usize;
    let (left, right) = (within(x - beside, width), within(x + beside, width));
    [left, within(middle - ABOVE * scale, height), right, within(middle + BELOW * scale, height)]
}

/// What the bar would look like in a box without anything on it. It runs evenly from one side
/// of an icon to the other.
struct Behind {
    left: usize,
    width: usize,
    top: usize,
    /// The colours at both ends of each row.
    ends: Vec<[[f32; 3]; 2]>,
}

impl Behind {
    fn new(bar: &Plane, [left, top, right, bottom]: [usize; 4]) -> Behind {
        // Averaged over a few rows, or the bar's grain would turn into streaks.
        let end = |x: usize, y: usize| {
            let rows = y.saturating_sub(2).max(top)..(y + 3).min(bottom);
            let n = rows.len() as f32;
            rows.fold([0.0; 3], |sum, y| [0, 1, 2].map(|c| sum[c] + bar.at(x, y)[c] / n))
        };
        let ends = (top..bottom).map(|y| [end(left, y), end(right - 1, y)]).collect();
        Behind { left, width: right - left, top, ends }
    }

    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let [from, to] = self.ends[y - self.top];
        let t = (x - self.left) as f32 / (self.width - 1).max(1) as f32;
        [0, 1, 2].map(|c| from[c] + (to[c] - from[c]) * t)
    }
}

/// The bar without the icon at `x`.
pub fn bare(bar: &Plane, x: f32, scale: f32) -> Piece {
    let at = surroundings(x, bar.w, bar.h, scale);
    let behind = Behind::new(bar, at);
    Piece::new(at, |x, y| (behind.at(x, y), 1.0))
}

/// The icon at `x` with its badge, cut out of the bar.
pub fn cut_out(bar: &Plane, x: f32, scale: f32) -> Piece {
    let at = surroundings(x, bar.w, bar.h, scale);
    let behind = Behind::new(bar, at);
    Piece::new(at, |x, y| {
        let (here, behind) = (bar.at(x, y), behind.at(x, y));
        let solid = ((furthest(here, behind) - FAINT) / (CLEAR - FAINT)).clamp(0.0, 1.0);
        // What is left of the pixel once the bar's share is taken out of it.
        ([0, 1, 2].map(|c| here[c] - behind[c] * (1.0 - solid)), solid)
    })
}

/// The badge on the icon at `x`, if there is one: a round patch near a corner that is not
/// part of the app's own icon. Its box is filled to the corners with its own colour, ready to
/// be cut round.
///
/// It has to be that particular. Fenn moves an icon a little when the pointer is on it, and
/// resizes it in its own way, so along every edge there is something that does not match.
pub fn badge(bar: &Plane, x: f32, face: &Face, scale: f32) -> Option<Piece> {
    let [left, top, right, bottom] = surroundings(x, bar.w, bar.h, scale);
    let (w, h) = (right - left, bottom - top);
    let behind = Behind::new(bar, [left, top, right, bottom]);
    let other: Vec<bool> = (0..w * h)
        .map(|i| {
            let (x, y) = (left + i % w, top + i / w);
            let inside = x >= face.x && y >= face.y && x - face.x < face.icon.w && y - face.y < face.icon.h;
            let [r, g, b, a] = if inside { face.icon.px[(y - face.y) * face.icon.w + x - face.x] } else { [0.0; 4] };
            let behind = behind.at(x, y);
            furthest(bar.at(x, y), [0, 1, 2].map(|c| [r, g, b][c] * a + behind[c] * (1.0 - a))) > OTHER
        })
        .collect();
    // Leaves out whatever is nowhere three pixels thick, such as those edges, before they can
    // join up with a badge.
    let thick = |x: usize, y: usize| (y..y + 3).all(|y| (x..x + 3).all(|x| other[y * w + x]));
    let mut kept = vec![false; w * h];
    for (x, y) in (0..h.saturating_sub(2)).flat_map(|y| (0..w.saturating_sub(2)).map(move |x| (x, y))) {
        if thick(x, y) {
            (y..y + 3).for_each(|y| kept[y * w + x..][..3].fill(true));
        }
    }
    let mut other = kept;
    // Goes through the connected patches, clearing each one on the way.
    for start in 0..other.len() {
        if !other[start] {
            continue;
        }
        let mut patch = vec![start];
        other[start] = false;
        let mut next = 0;
        while let Some(&i) = patch.get(next) {
            next += 1;
            let sides = [(i % w > 0).then(|| i - 1), (i % w + 1 < w).then_some(i + 1), i.checked_sub(w), Some(i + w)];
            for side in sides.into_iter().flatten().filter(|&side| side < w * h) {
                if std::mem::take(&mut other[side]) {
                    patch.push(side);
                }
            }
        }
        let columns = patch.iter().map(|i| i % w);
        let rows = patch.iter().map(|i| i / w);
        let (l, r) = (columns.clone().min()?, columns.max()? + 1);
        let (t, b) = (rows.clone().min()?, rows.max()? + 1);
        let size = [(r - l) as f32, (b - t) as f32];
        let off_centre = (left as f32 + (l + r) as f32 / 2.0 - x).abs() > 4.0 * scale
            && (top as f32 + (t + b) as f32 / 2.0 - bar.h as f32 / 2.0).abs() > 3.0 * scale;
        let filled = patch.len() as f32 / (size[0] * size[1]);
        if !off_centre || filled < FILLED || size.iter().any(|v| !BADGE.contains(&(v / scale))) {
            continue;
        }
        // Most of it is its own colour, the rest its number.
        let own = [0, 1, 2].map(|c| {
            let mut values: Vec<f32> = patch.iter().map(|i| bar.at(left + i % w, top + i / w)[c]).collect();
            values.sort_by(f32::total_cmp);
            values[values.len() / 2]
        });
        let at = [left + l, top + t, left + r, top + b];
        let radius = size[0].min(size[1]) / 2.0;
        return Some(Piece::new(at, |x, y| {
            let from_end = |v: usize, from: usize, size: f32| {
                let v = (v - from) as f32 + 0.5;
                (radius - v.min(size - v)).max(0.0)
            };
            let away = from_end(x, at[0], size[0]).hypot(from_end(y, at[1], size[1]));
            (if away > radius - 1.5 { own } else { bar.at(x, y) }, 1.0)
        }));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::MAC;

    /// A shaded, grainy bar with a square icon at each of `at` and small tray icons at the end.
    fn bar(at: &[usize]) -> Plane {
        let (w, h) = (900, 50);
        let mut px: Vec<[f32; 3]> =
            (0..w * h).map(|i| [30.0 + (i % w) as f32 / 30.0 + (i * 7 % 5) as f32, 28.0, 32.0]).collect();
        let mut square = |x: usize, half: usize, colour| {
            for (x, y) in (x - half..x + half).flat_map(|x| (25 - half..25 + half).map(move |y| (x, y))) {
                px[y * w + x] = colour;
            }
        };
        at.iter().for_each(|&x| square(x, 11, [200.0, 90.0, 60.0]));
        [700, 722, 744, 766, 788, 810].iter().for_each(|&x| square(x, 7, [220.0; 3]));
        Plane { px, w, h }
    }

    #[test]
    fn finds_the_apps_but_not_the_tray() {
        // Two, a divider, then more; the one that would be at 299 cannot be seen.
        let found = icons(&bar(&[112, 156, 211, 255, 343, 387]), 1.0);
        let expected = [112.0, 156.0, 211.0, 255.0, 299.0, 343.0, 387.0];
        assert_eq!(found.len(), expected.len(), "{found:?}");
        assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() <= 1.0), "{found:?}");
        // A highlight that has merged with a badge.
        let mut lit = bar(&[112, 156, 200, 244, 288]);
        (0..20).for_each(|i| lit.px[(16 + i) * 900 + 211 + i % 10] = [250.0; 3]);
        let found = icons(&lit, 1.0);
        assert!(found.len() == 5 && found.iter().zip(0..).all(|(x, i)| (x - 112.0 - i as f32 * 44.0).abs() <= 1.0));
        assert!(icons(&bar(&[]), 1.0).is_empty(), "the tray alone is not a row of apps");
    }

    #[test]
    fn finds_start_and_search_away_from_the_apps() {
        let near = |found: &[f32], expected: &[f32]| {
            found.len() == expected.len() && found.iter().zip(expected).all(|(a, b)| (a - b).abs() <= 1.0)
        };
        for apps in [&[450][..], &[428, 472], &[406, 450, 494], &[362, 406, 450, 494, 538]] {
            let at: Vec<usize> = [27, 71].iter().chain(apps).copied().collect();
            let expected: Vec<f32> = at.iter().map(|&x| x as f32).collect();
            let found = icons(&bar(&at), 1.0);
            assert!(near(&found, &expected), "{found:?}");
            assert_eq!(leading(&found, 1.0), 2);
            // Search can be switched off.
            let found = icons(&bar(&[&at[..1], apps].concat()), 1.0);
            assert!(near(&found, &[&expected[..1], &expected[2..]].concat()), "{found:?}");
            assert_eq!(leading(&found, 1.0), 1);
        }
        assert!(icons(&bar(&[27, 71]), 1.0).is_empty(), "no apps");
        let found = icons(&bar(&[27, 71, 126, 170]), 1.0);
        assert!(near(&found, &[27.0, 71.0, 126.0, 170.0]), "all in one row at the left: {found:?}");
    }

    #[test]
    fn a_wave_never_reorders_icons_or_leaves_the_bar() {
        for (size, reach, spread) in [(1.7, 2.5, 0.5), (2.5, 1.0, 1.0), (2.5, 5.0, 1.0), (1.0, 3.0, 1.0)] {
            let look = Look { size, reach, spread, ..MAC };
            for pointer in (0..=440).step_by(5) {
                let placed: Vec<(f32, f32)> =
                    (0..=10).map(|i| place(i as f32 * PITCH, pointer as f32, PITCH, 1.0, &look)).collect();
                assert!(placed.windows(2).all(|w| w[0].0 < w[1].0), "{look:?} {pointer}");
                assert!(placed.iter().all(|p| p.1 >= 1.0 && p.1 <= size + 1e-4));
                // The icon nearest to the pointer stays the one a click there would open.
                let nearest = (pointer as f32 / PITCH).round() as usize;
                let distance = |i: usize| (placed[i].0 - pointer as f32).abs();
                assert!((0..=10).all(|i| distance(nearest) <= distance(i) + 0.01), "{look:?} {pointer}");
            }
        }
        assert_eq!(place(100.0, 100.0, PITCH, 0.0, &MAC), (100.0, 1.0), "no effect until it fades in");
    }

    fn pixel(p: &Piece, x: usize, y: usize) -> [u8; 4] {
        let [left, top, right, _] = p.at;
        p.pixels.bgra[((y - top) * (right - left) + x - left) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn an_icon_can_be_taken_off_the_bar() {
        let bar = bar(&[112]);
        let icon = cut_out(&bar, 112.0, 1.0);
        assert_eq!(pixel(&icon, 112, 25), [60, 90, 200, 255]);
        assert_eq!(pixel(&icon, 98, 25)[3], 0, "the bar itself stays behind");
        let middle = pixel(&bare(&bar, 112.0, 1.0), 112, 25);
        assert!(middle[2] < 45 && middle[3] == 255, "{middle:?}");
    }

    #[test]
    fn only_a_badge_is_taken_for_one() {
        let mut bar = bar(&[112]);
        // Stripes, the hardest pattern to match.
        let icon = Icon {
            px: (0..22 * 22)
                .map(|i| if i / 22 % 4 < 2 { [250.0, 250.0, 250.0, 1.0] } else { [20.0, 20.0, 20.0, 1.0] })
                .collect(),
            w: 22,
            h: 22,
        };
        for (i, p) in icon.px.iter().enumerate() {
            bar.px[(14 + i / 22) * 900 + 101 + i % 22] = [p[0], p[1], p[2]];
        }
        for (x, y) in [(101, 14), (101, 13), (102, 15), (100, 14)] {
            let found = badge(&bar, 112.0, &Face { icon: &icon, x, y }, 1.0);
            assert!(found.is_none(), "an icon one pixel aside is no badge: {:?}", found.map(|p| p.at));
        }
        for (x, y) in (0..14).flat_map(|x| (0..14).map(move |y| (x, y))) {
            if (x as f32 - 6.5).hypot(y as f32 - 6.5) < 7.0 {
                bar.px[(26 + y) * 900 + 114 + x] = [250.0, 60.0, 70.0];
            }
        }
        let found = badge(&bar, 112.0, &Face { icon: &icon, x: 101, y: 14 }, 1.0).expect("a badge");
        assert_eq!(found.at, [114, 26, 128, 40]);
        assert_eq!(pixel(&found, 114, 26), [70, 60, 250, 255], "its corners have its colour");
    }

    #[test]
    fn start_and_search_come_before_the_divider() {
        assert_eq!(leading(&[22.0, 66.0, 121.0, 165.0], 1.0), 2);
        assert_eq!(leading(&[22.0, 77.0, 121.0], 1.0), 1);
        assert_eq!(leading(&[22.0, 66.0, 110.0], 1.0), 0);
    }
}
