//! The shape of the effect at any moment of a minimise: with the default look, that of the
//! macOS genie.
//!
//! Written from Raphael Salaja's published analysis of the Dock
//! (raphaelsalaja.com/work/genie) and checked against his recording of a real minimise.
//! The sides bend towards the slot while the window slides down between them; both
//! follow half a cosine, and progress itself is linear in time. The other looks are
//! variations of our own on the same arithmetic.

use std::f32::consts::PI;

use windows::Win32::Foundation::RECT;

use crate::settings::{Look, Style};

/// Pixels between mesh rows: close enough that the curve has no visible corners.
const ROW: f32 = 4.0;

/// A rectangle in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<RECT> for Area {
    fn from(r: RECT) -> Area {
        Area { left: r.left as f32, top: r.top as f32, right: r.right as f32, bottom: r.bottom as f32 }
    }
}

impl Area {
    pub fn to_rect(self) -> RECT {
        RECT { left: self.left as i32, top: self.top as i32, right: self.right as i32, bottom: self.bottom as i32 }
    }
}

/// One row of the warped window.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    /// How far down the window's picture, 0 to 1.
    pub v: f32,
    pub y: f32,
    pub left: f32,
    pub right: f32,
}

/// Half a cosine from 0 to 1.
fn ease(t: f32) -> f32 {
    0.5 - 0.5 * (PI * t.clamp(0.0, 1.0)).cos()
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The Dock's length for a move of `points`: it grows in steps with the logarithm.
fn length(points: f32) -> f32 {
    (points / 2.0 + 1.0).ln().trunc() * 50.0
}

/// How long each part of the movement takes, in units of the Dock's own.
struct Phases {
    /// Until the sides are fully bent.
    narrow: f32,
    /// Before the slide begins.
    lead: f32,
    slide: f32,
    /// `progress` in the same units.
    along: f32,
    /// How much later than the bottom edge the top edge starts to slide, 0 to 1.
    stretch: f32,
}

impl Phases {
    fn at(progress: f32, window: Area, slot: Area, scale: f32, look: &Look) -> Phases {
        let travel = (slot.top - window.top).max(1.0);
        let gap = (slot.top - window.bottom).clamp(0.0, travel);
        let overlap = (window.bottom - slot.top).max(0.0);
        let sides = (slot.left - window.left).abs() + (slot.right - window.right).abs();

        let bend = length((sides / 8.0).max(overlap * 2.0) / scale);
        let slide = length(travel / scale).max(50.0);
        // The bend ends just as the window's lower edge reaches the slot; a bend that needs
        // longer than that holds the slide back.
        let reach = slide * (1.0 - 2.0 * gap / travel).acos() / PI;
        let lead = (bend - reach).max(0.0);
        // However gentle the curve, the sides must be home by the end.
        let narrow = (bend.max(reach) / look.curve).clamp(1.0, slide + lead);
        Phases { narrow, lead, slide, along: (slide + lead) * progress.clamp(0.0, 1.0), stretch: look.stretch }
    }

    /// How far the sides have bent, 0 to 1.
    fn bent(&self) -> f32 {
        ease(self.along / self.narrow)
    }

    /// How far the row at `v` has slid, 0 to 1.
    fn slid(&self, v: f32) -> f32 {
        // Even fully stretched, each row has a good third of the time for itself.
        let late = 0.65 * self.stretch;
        ease(((self.along - self.lead) / self.slide - late * (1.0 - v)) / (1.0 - late))
    }
}

/// How solid the window is at `progress`, from 1 down to 0 if the look has it fade away.
pub fn strength(progress: f32, look: &Look) -> f32 {
    // The first third stays solid, so that the start still looks like the window itself.
    1.0 - look.fade * ease((progress - 0.33) / 0.67)
}

/// The warped window, top row first. `progress` 0 is the open window, 1 is inside the slot;
/// `scale` is pixels per point.
pub fn rows(progress: f32, window: Area, slot: Area, scale: f32, look: &Look) -> Vec<Row> {
    match look.style {
        Style::Genie => genie(&Phases::at(progress, window, slot, scale, look), window, slot),
        Style::Scale => shrink(ease(progress), window, slot),
    }
}

/// The window shrunk evenly towards the slot.
fn shrink(t: f32, window: Area, slot: Area) -> Vec<Row> {
    let (left, right) = (lerp(window.left, slot.left, t), lerp(window.right, slot.right, t));
    // It keeps its proportions, so it ends as a small window in the middle of the slot.
    let (width, height) = (window.right - window.left, (window.bottom - window.top).max(1.0));
    let half = (right - left) * height / width.max(1.0) / 2.0;
    let middle = lerp((window.top + window.bottom) / 2.0, (slot.top + slot.bottom) / 2.0, t);
    vec![Row { v: 0.0, y: middle - half, left, right }, Row { v: 1.0, y: middle + half, left, right }]
}

fn genie(phases: &Phases, window: Area, slot: Area) -> Vec<Row> {
    let bent = phases.bent();
    let travel = (slot.top - window.top).max(1.0);
    let height = (window.bottom - window.top).max(1.0);
    let row = |v: f32, y: f32| {
        let across = bent * ease((y - window.top) / travel);
        Row { v, y, left: lerp(window.left, slot.left, across), right: lerp(window.right, slot.right, across) }
    };
    let slid = |v: f32| window.top + v * height + phases.slid(v) * travel;

    // The part still above the slot slides between the sides.
    let (top, bottom) = (slid(0.0), slid(1.0));
    let count = ((bottom - top) / ROW).ceil().max(1.0) as usize;
    let mut out = vec![row(0.0, top.min(slot.top.max(window.top)))];
    for v in (1..=count).map(|i| i as f32 / count as f32) {
        let (last, y) = (out[out.len() - 1], slid(v));
        if y > slot.top {
            // Everything past the slot's near edge is squeezed into the slot.
            if last.y < slot.top {
                let cut = lerp(last.v, v, (slot.top - last.y) / (y - last.y));
                out.push(row(cut, slot.top));
            }
            let far = lerp(window.bottom.max(slot.bottom), slot.bottom, bent);
            out.push(row(1.0, bottom.min(far)));
            break;
        }
        out.push(row(v, y));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::MAC;

    const WINDOW: Area = Area { left: 300.0, top: 140.0, right: 1100.0, bottom: 640.0 };
    const SLOT: Area = Area { left: 990.0, top: 1114.0, right: 1025.0, bottom: 1169.0 };

    /// Squared error, points compared and worst error of one recorded outline, in points.
    fn compare(outline: &[(f32, f32)], rows: &[Row]) -> (f32, usize, f32) {
        let (top, bottom) = (rows[0].y, rows.last().unwrap().y.min(SLOT.top));
        let (mut sum, mut n, mut worst) = (0.0f32, 0, 0.0f32);
        for (i, &(x, y)) in outline.iter().enumerate() {
            // The window's own rounded corners are not part of the warp.
            if y < top + 24.0 || y > bottom - 24.0 {
                continue;
            }
            let k = rows.windows(2).find(|w| w[0].y <= y && y <= w[1].y).unwrap();
            let t = (y - k[0].y) / (k[1].y - k[0].y);
            let left = i < outline.len() / 2;
            let side = |r: &Row| if left { r.left } else { r.right };
            let off = (x - lerp(side(&k[0]), side(&k[1]), t)).abs();
            sum += off * off;
            n += 1;
            worst = worst.max(off);
        }
        (sum, n, worst)
    }

    /// The recorder stamps frames a few milliseconds early or late, so each frame may sit
    /// up to half a frame (4.2 ms) off the clock; within that, the shape has to fit.
    #[test]
    fn matches_a_recording_of_macos() {
        const STARTED: f32 = 0.023; // when the recorded animation began
        let (mut sum, mut n, mut worst, mut drift) = (0.0f32, 0, 0.0f32, 0.0f32);
        for line in include_str!("../tests/macos-recording.txt").lines().filter(|l| !l.starts_with('#')) {
            let mut words = line.split(' ');
            let time: f32 = words.next().unwrap().parse().unwrap();
            let outline: Vec<(f32, f32)> = words
                .map(|w| w.split_once(',').unwrap())
                .map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap()))
                .collect();
            let (late, fit) = (-42..=42)
                .map(|tenths| tenths as f32 / 10_000.0)
                .map(|late| {
                    (late, compare(&outline, &rows((time + late - STARTED) / MAC.closing, WINDOW, SLOT, 1.0, &MAC)))
                })
                .min_by(|a, b| (a.1.0 / a.1.1.max(1) as f32).total_cmp(&(b.1.0 / b.1.1.max(1) as f32)))
                .unwrap();
            sum += fit.0;
            n += fit.1;
            worst = worst.max(fit.2);
            drift += late;
        }
        let rms = (sum / n as f32).sqrt();
        println!("{n} points, rms {rms:.2}, worst {worst:.2}, total drift {:.1} ms", drift * 1000.0);
        assert!(n > 1000 && rms < 1.0 && worst < 4.0, "{n} points, rms {rms}, worst {worst}");
    }

    #[test]
    fn starts_as_the_window_and_ends_inside_the_slot() {
        let looks = [
            MAC,
            Look { stretch: 1.0, ..MAC },
            Look { curve: 0.4, stretch: 0.5, ..MAC },
            Look { curve: 2.5, ..MAC },
            Look { style: Style::Scale, ..MAC },
        ];
        // The second window is maximised, the third overlaps the slot, the fourth is below it.
        let windows = [
            WINDOW,
            Area { left: 0.0, top: 0.0, right: 1800.0, bottom: 1110.0 },
            Area { bottom: 1200.0, ..WINDOW },
            Area { top: 1120.0, bottom: 1400.0, ..WINDOW },
        ];
        for (look, window) in looks.iter().flat_map(|look| windows.map(|window| (look, window))) {
            let first = rows(0.0, window, SLOT, 1.0, look);
            assert_eq!((first[0].y, first[0].left, first[0].right), (window.top, window.left, window.right));
            assert!((first.last().unwrap().y - window.bottom).abs() < 0.01, "{window:?}");
            for step in 0..=50 {
                let rows = rows(step as f32 / 50.0, window, SLOT, 1.0, look);
                assert!(rows.iter().all(|r| r.y.is_finite() && r.left <= r.right));
                assert!(rows.windows(2).all(|w| w[1].y >= w[0].y - 0.01 && w[1].v >= w[0].v), "{window:?} {step}");
                assert_eq!((rows[0].v, rows.last().unwrap().v), (0.0, 1.0));
                if step == 50 && window.top < SLOT.top {
                    let inside = |r: &Row| r.y >= SLOT.top - 0.01 && r.y <= SLOT.bottom + 0.01;
                    let across = |r: &Row| r.left >= SLOT.left - 0.01 && r.right <= SLOT.right + 0.01;
                    assert!(rows.iter().all(|r| inside(r) && across(r)), "{look:?} {window:?} {rows:?}");
                }
            }
        }
    }

    #[test]
    fn looks_the_same_at_any_display_scale() {
        let big = |b: Area| Area { left: b.left * 2.0, top: b.top * 2.0, right: b.right * 2.0, bottom: b.bottom * 2.0 };
        let small = Phases::at(0.3, WINDOW, SLOT, 1.0, &MAC);
        let large = Phases::at(0.3, big(WINDOW), big(SLOT), 2.0, &MAC);
        assert!((small.bent() - large.bent()).abs() < 1e-4 && (small.slid(0.5) - large.slid(0.5)).abs() < 1e-4);
    }

    #[test]
    fn stretching_pulls_the_bottom_ahead_of_the_top() {
        let height = |stretch| {
            let rows = rows(0.4, WINDOW, SLOT, 1.0, &Look { stretch, ..MAC });
            rows.last().unwrap().y - rows[0].y
        };
        assert!(height(0.8) > height(0.0) + 50.0);
    }
}
