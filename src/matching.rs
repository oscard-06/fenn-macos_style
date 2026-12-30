//! Finds a small picture (an icon) inside a larger one (a screenshot of the bar).

use crate::pixels::Pixels;

/// A match must be good, and clearly better than anywhere else on the bar.
const MIN_SCORE: f32 = 0.6;
const MIN_MARGIN: f32 = 0.15;
/// Several windows of one app have an icon each. Copies must be better matches than that, and
/// all about as good.
const COPY_SCORE: f32 = 0.85;
const COPY_MARGIN: f32 = 0.06;
/// What a match is marked down by if the quarter under a badge had to be left out.
const UNSEEN: f32 = 0.1;
/// Distance from an icon to the bar pixels that give its background.
pub const RING: usize = 2;

/// A picture with see-through parts.
#[derive(Clone)]
pub struct Icon {
    /// Red, green, blue 0 to 255 and alpha 0 to 1.
    pub px: Vec<[f32; 4]>,
    pub w: usize,
    pub h: usize,
}

impl Icon {
    /// None if the picture is entirely see-through.
    pub fn new(p: &Pixels, premultiplied: bool) -> Option<Icon> {
        let px: Vec<[f32; 4]> = p
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let a = p[3] as f32 / 255.0;
                let k = if premultiplied && a > 0.0 { 1.0 / a } else { 1.0 };
                [p[2] as f32 * k, p[1] as f32 * k, p[0] as f32 * k, a]
            })
            .collect();
        px.iter().any(|p| p[3] > 0.5).then_some(Icon { px, w: p.width as usize, h: p.height as usize })
    }

    /// Windows puts an icon that comes only in a small size in the middle of a large, all but
    /// empty picture. This cuts that away; other icons stay as they are, margins and all.
    pub fn unframed(self) -> Icon {
        let solid = |i: &usize| self.px[*i][3] > 0.5;
        let columns = || (0..self.px.len()).filter(solid).map(|i| i % self.w);
        let rows = || (0..self.px.len()).filter(solid).map(|i| i / self.w);
        let (Some(left), Some(right)) = (columns().min(), columns().max()) else { return self };
        let (Some(top), Some(bottom)) = (rows().min(), rows().max()) else { return self };
        let (w, h) = (right + 1 - left, bottom + 1 - top);
        if w * 2 > self.w || h * 2 > self.h {
            return self;
        }
        let px = (0..w * h).map(|i| self.px[(top + i / w) * self.w + left + i % w]).collect();
        Icon { px, w, h }
    }

    /// Its colours multiplied by its transparency, as the graphics card wants them.
    pub fn to_pixels(&self) -> Pixels {
        let bgra = self.px.iter().flat_map(|&[r, g, b, a]| [b * a, g * a, r * a, a * 255.0].map(|c| c.round() as u8));
        Pixels { bgra: bgra.collect(), width: self.w as u32, height: self.h as u32 }
    }

    /// Averaged down (or up) to `longest` pixels on the longest side.
    pub fn resized(&self, longest: usize) -> Icon {
        let k = longest as f32 / self.w.max(self.h) as f32;
        let size = |n: usize| ((n as f32 * k).round() as usize).max(1);
        let (w, h) = (size(self.w), size(self.h));
        let span = |i: usize, n: usize| {
            let from = ((i as f32 / k) as usize).min(n - 1);
            from..(((i + 1) as f32 / k).ceil() as usize).clamp(from + 1, n)
        };
        let px = (0..w * h)
            .map(|i| {
                let (xs, ys) = (span(i % w, self.w), span(i / w, self.h));
                let n = (xs.len() * ys.len()) as f32;
                let mut sum = [0.0f32; 4];
                for p in ys.flat_map(|y| xs.clone().map(move |x| y * self.w + x)).map(|at| self.px[at]) {
                    (0..3).for_each(|c| sum[c] += p[c] * p[3]);
                    sum[3] += p[3];
                }
                let colour = |c: usize| if sum[3] > 0.0 { sum[c] / sum[3] } else { 0.0 };
                [colour(0), colour(1), colour(2), sum[3] / n]
            })
            .collect();
        Icon { px, w, h }
    }
}

/// An opaque picture to search in.
pub struct Plane {
    pub px: Vec<[f32; 3]>,
    pub w: usize,
    pub h: usize,
}

impl Plane {
    pub fn new(p: &Pixels) -> Plane {
        let px = p.bgra.as_chunks::<4>().0.iter().map(|p| [p[2] as f32, p[1] as f32, p[0] as f32]).collect();
        Plane { px, w: p.width as usize, h: p.height as usize }
    }

    pub fn at(&self, x: usize, y: usize) -> [f32; 3] {
        self.px[y * self.w + x]
    }

    /// The bar's average colour just around a box.
    fn around(&self, x: usize, y: usize, w: usize, h: usize) -> [f32; 3] {
        let sides = (x..x + w).flat_map(|x| [(x, y - RING), (x, y + h + RING - 1)]);
        let ends = (y..y + h).flat_map(|y| [(x - RING, y), (x + w + RING - 1, y)]);
        let mut sum = [0.0f32; 3];
        for (x, y) in sides.chain(ends) {
            let p = self.px[y * self.w + x];
            (0..3).for_each(|c| sum[c] += p[c]);
        }
        sum.map(|s| s / (2 * (w + h)) as f32)
    }

    /// How far the average colour at (x, y) is from what it would be with the icon there. Much
    /// quicker than `score`, but says only what it is not.
    pub fn colour_distance(&self, icon: &Icon, x: usize, y: usize) -> f32 {
        if x < RING || y < RING || x + icon.w + RING > self.w || y + icon.h + RING > self.h {
            return f32::MAX;
        }
        let behind = self.around(x, y, icon.w, icon.h);
        let mut sum = [0.0f32; 3];
        for (i, p) in icon.px.iter().enumerate() {
            let here = self.at(x + i % icon.w, y + i / icon.w);
            (0..3).for_each(|c| sum[c] += here[c] - p[c] * p[3] - behind[c] * (1.0 - p[3]));
        }
        sum.iter().map(|s| s.abs()).sum::<f32>() / icon.px.len() as f32
    }

    /// How well the icon, laid over the bar's own colour, matches the bar at (x, y): up to 1.
    /// There must be `RING` pixels to spare all around.
    pub fn score(&self, icon: &Icon, x: usize, y: usize) -> f32 {
        let behind = self.around(x, y, icon.w, icon.h);
        // Sums over the quarter that a badge may cover, and over the rest.
        let mut sums = [[0.0f32; 6]; 2];
        for iy in 0..icon.h {
            for ix in 0..icon.w {
                let p = icon.px[iy * icon.w + ix];
                let q = self.px[(y + iy) * self.w + x + ix];
                let sum = &mut sums[usize::from(ix < icon.w / 2 || iy < icon.h / 2)];
                for c in 0..3 {
                    let a = p[c] * p[3] + behind[c] * (1.0 - p[3]);
                    let terms = [1.0, q[c], a, q[c] * q[c], a * a, q[c] * a];
                    (0..6).for_each(|i| sum[i] += terms[i]);
                }
            }
        }
        let alike = |[n, s, t, ss, tt, st]: [f32; 6]| {
            let spread = (ss - s * s / n) * (tt - t * t / n);
            // Flat areas match anything.
            if spread <= n * n * 4.0 { 0.0 } else { (st - s * t / n) / spread.sqrt() }
        };
        let [covered, rest] = sums;
        let whole = [0, 1, 2, 3, 4, 5].map(|i| covered[i] + rest[i]);
        alike(whole).max(alike(rest) - UNSEEN)
    }

    /// The centres of all copies of `icon` on the bar with their scores, the best first. None if
    /// something else there looks too much like it to tell.
    pub fn find(&self, icon: &Icon) -> Vec<(f32, usize, usize)> {
        if icon.w + 2 * RING + 2 >= self.w || icon.h + 2 * RING + 2 >= self.h {
            return Vec::new();
        }
        // Icons are centred in the bar: scan that row coarsely, then refine the best spots.
        let lowest = self.h - icon.h - RING;
        let middle = ((self.h - icon.h) / 2).clamp(RING, lowest);
        let last = self.w - icon.w - RING;
        let mut spots: Vec<(f32, usize, usize)> =
            (RING..last).step_by(2).map(|x| (self.score(icon, x, middle), x, middle)).collect();
        spots.sort_by(|a, b| b.0.total_cmp(&a.0));
        // All refined alike, so a second copy of the icon scores as high as the first.
        let enough = |(i, spot): &(usize, &(f32, usize, usize))| *i < 8 || spot.0 > spots[0].0 - MIN_MARGIN;
        let mut fine: Vec<(f32, usize, usize)> = spots
            .iter()
            .enumerate()
            .take(64)
            .take_while(enough)
            .filter_map(|(_, &(_, x, _))| {
                (x.saturating_sub(1).max(RING)..(x + 2).min(last))
                    .flat_map(|x| (middle.saturating_sub(3).max(RING)..=(middle + 3).min(lowest)).map(move |y| (x, y)))
                    .map(|(x, y)| (self.score(icon, x, y), x, y))
                    .max_by(|a, b| a.0.total_cmp(&b.0))
            })
            .collect();
        fine.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut copies: Vec<(f32, usize, usize)> = Vec::new();
        let apart = |copies: &[(f32, usize, usize)], x: usize| copies.iter().all(|c| c.1.abs_diff(x) > icon.w);
        for spot in fine.iter().filter(|s| s.0 >= MIN_SCORE) {
            let alike = |best: f32| spot.0 >= COPY_SCORE && best - spot.0 <= COPY_MARGIN;
            if copies.first().is_none_or(|best| alike(best.0)) && apart(&copies, spot.1) {
                copies.push(*spot);
            }
        }
        let other = fine.iter().chain(&spots).filter(|s| apart(&copies, s.1)).map(|s| s.0).fold(0.0, f32::max);
        if copies.iter().any(|copy| copy.0 - other < MIN_MARGIN) {
            return Vec::new();
        }
        copies.iter().map(|&(score, x, y)| (score, x + icon.w / 2, y + icon.h / 2)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shaded bar with busy icons at every 44th pixel, and `logo` at each of `at`.
    fn bar(logo: &Icon, at: &[usize]) -> Plane {
        let (w, h) = (600, 50);
        let mut px: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let base = 150.0 + (x / 10) as f32;
                let busy = x % 44 < 16 && (15..35).contains(&y);
                if busy { [((x * 37 + y * 91) % 255) as f32, base, 90.0] } else { [base; 3] }
            })
            .collect();
        for (x0, i) in at.iter().flat_map(|x| (0..logo.px.len()).map(move |i| (x, i))) {
            let (p, q) = (logo.px[i], &mut px[(17 + i / logo.w) * w + x0 + i % logo.w]);
            (0..3).for_each(|c| q[c] = p[c] * p[3] + q[c] * (1.0 - p[3]));
        }
        Plane { px, w, h }
    }

    /// One flat colour with two see-through holes.
    fn logo() -> Icon {
        let (w, h) = (22, 17);
        let hole = |x: usize, y: usize| (7..11).contains(&y) && ((5..9).contains(&x) || (13..17).contains(&x));
        let px = (0..w * h).map(|i| [88.0, 101.0, 242.0, if hole(i % w, i / w) { 0.0 } else { 1.0 }]).collect();
        Icon { px, w, h }
    }

    #[test]
    fn finds_every_copy_of_an_icon_and_nothing_else() {
        let logo = logo();
        let find = |at: &[usize]| {
            let mut found: Vec<_> = bar(&logo, at).find(&logo).iter().map(|f| (f.1, f.2)).collect();
            found.sort();
            found
        };
        assert_eq!(find(&[239]), [(250, 25)]);
        assert_eq!(find(&[]), []);
        assert_eq!(find(&[195, 239, 283, 503]), [(206, 25), (250, 25), (294, 25), (514, 25)]);
    }

    #[test]
    fn resizing_keeps_the_shape() {
        let big = logo().resized(44);
        assert_eq!((big.w, big.h, big.px[0][3]), (44, 34, 1.0));
    }

    #[test]
    fn a_small_icon_is_cut_out_of_its_frame() {
        let icon = |half: usize| {
            let solid = |i: usize| (i % 64).abs_diff(32) < half && (i / 64).abs_diff(32) < half;
            Icon { px: (0..64 * 64).map(|i| [9.0, 9.0, 9.0, if solid(i) { 1.0 } else { 0.1 }]).collect(), w: 64, h: 64 }
        };
        let cut = icon(8).unframed();
        assert_eq!((cut.w, cut.h), (15, 15));
        assert!(cut.px.iter().all(|p| p[3] == 1.0));
        assert_eq!(icon(25).unframed().w, 64, "an ordinary margin is part of the icon");
    }
}
