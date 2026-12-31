//! Bitmaps in memory: running GDI drawing on them and reading the screen.

use std::mem::size_of;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;

/// BGRA pixels, top row first.
pub struct Pixels {
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl Pixels {
    /// Whether nothing has been drawn yet below where a window has its title bar.
    pub fn blank(&self) -> bool {
        const TITLE: usize = 48;
        const STEP: usize = 3;
        let (width, height) = (self.width as usize, self.height as usize);
        let mut seen = (TITLE.min(height)..height * 19 / 20).step_by(STEP).flat_map(|y| {
            (width / 20..width * 19 / 20).step_by(STEP).map(move |x| &self.bgra[(y * width + x) * 4..][..4])
        });
        let Some(first) = seen.next() else { return true };
        seen.all(|p| p.iter().zip(first).all(|(a, b)| a.abs_diff(*b) < 8))
    }

    /// The part of `width` by `height` pixels whose left upper corner is at (x, y).
    pub fn part(&self, x: usize, y: usize, width: usize, height: usize) -> Pixels {
        let row = |y: usize| &self.bgra[(y * self.width as usize + x) * 4..][..width * 4];
        Pixels { bgra: (y..y + height).flat_map(row).copied().collect(), width: width as u32, height: height as u32 }
    }

    /// The picture with `margin` see-through pixels around it, so that its edges stay smooth
    /// wherever they come to lie between the screen's pixels.
    pub fn padded(&self, margin: u32) -> Pixels {
        let (width, height) = (self.width + 2 * margin, self.height + 2 * margin);
        let mut bgra = vec![0; (width * height * 4) as usize];
        for y in 0..self.height as usize {
            let to = ((y + margin as usize) * width as usize + margin as usize) * 4;
            let row = self.width as usize * 4;
            bgra[to..to + row].copy_from_slice(&self.bgra[y * row..][..row]);
        }
        Pixels { bgra, width, height }
    }

    /// Four times as large, for pictures of which there is no larger version. Edges are kept
    /// crisp instead of being smeared over the new pixels.
    pub fn enlarged(&self) -> Pixels {
        const TIMES: usize = 4;
        /// How much steeper edges become.
        const CRISP: f32 = 1.8;
        let (w, h) = (self.width as usize, self.height as usize);
        // Catmull-Rom weights of the four pixels around each of the new positions.
        let weights: [[f32; 4]; TIMES] = std::array::from_fn(|i| {
            let t = ((i as f32 + 0.5) / TIMES as f32 + 0.5).fract();
            let (t2, t3) = (t * t, t * t * t);
            [-t + 2.0 * t2 - t3, 2.0 - 5.0 * t2 + 3.0 * t3, t + 4.0 * t2 - 3.0 * t3, t3 - t2].map(|v| v / 2.0)
        });
        // The first of those four, which may lie outside the picture.
        let first = |i: usize| (i as i32 * 2 + 1 - TIMES as i32).div_euclid(2 * TIMES as i32) - 1;
        let inside = |i: i32, n: usize| i.clamp(0, n as i32 - 1) as usize;
        let at = |x: usize, y: usize| -> [f32; 4] {
            let i = (y * w + x) * 4;
            [0, 1, 2, 3].map(|c| self.bgra[i + c] as f32)
        };
        let blend = |of: [[f32; 4]; 4], by: [f32; 4]| {
            [0, 1, 2, 3].map(|c| of[0][c] * by[0] + of[1][c] * by[1] + of[2][c] * by[2] + of[3][c] * by[3])
        };
        // Downwards first, then across.
        let mut tall = Vec::with_capacity(w * h * TIMES);
        for (y, x) in (0..h * TIMES).flat_map(|y| (0..w).map(move |x| (y, x))) {
            let rows = [0, 1, 2, 3].map(|j| at(x, inside(first(y) + j, h)));
            tall.push(blend(rows, weights[y % TIMES]));
        }
        let mut bgra = Vec::with_capacity(self.bgra.len() * TIMES * TIMES);
        for (y, x) in (0..h * TIMES).flat_map(|y| (0..w * TIMES).map(move |x| (y, x))) {
            let columns = [0, 1, 2, 3].map(|i| inside(first(x) + i, w));
            let sum = blend(columns.map(|column| tall[y * w + column]), weights[x % TIMES]);
            // The four old pixels that the new one lies between.
            let rows = [1, 2].map(|j| inside(first(y) + j, h));
            let [a, b] = rows.map(|row| at(columns[1], row));
            let [c, d] = rows.map(|row| at(columns[2], row));
            for i in 0..4 {
                let (low, high) = (a[i].min(b[i]).min(c[i]).min(d[i]), a[i].max(b[i]).max(c[i]).max(d[i]));
                let middle = (low + high) / 2.0;
                bgra.push((middle + (sum[i] - middle) * CRISP).clamp(low, high).round() as u8);
            }
        }
        Pixels { bgra, width: (w * TIMES) as u32, height: (h * TIMES) as u32 }
    }
}

/// Runs `draw` on a fresh bitmap and returns its pixels.
pub fn bitmap(width: i32, height: i32, draw: impl FnOnce(HDC) -> bool) -> Option<Pixels> {
    if width <= 0 || height <= 0 {
        return None;
    }
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let made = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut out = None;
        if let Ok(section) = made {
            let old = SelectObject(dc, section.into());
            if draw(dc) {
                let _ = GdiFlush();
                let bgra = std::slice::from_raw_parts(bits as *const u8, (width * height * 4) as usize).to_vec();
                out = Some(Pixels { bgra, width: width as u32, height: height as u32 });
            }
            SelectObject(dc, old);
            let _ = DeleteObject(section.into());
        }
        let _ = DeleteDC(dc);
        out
    }
}

/// What is on screen in `r`.
pub fn screenshot(r: RECT) -> Option<Pixels> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    bitmap(w, h, |dc| unsafe {
        let screen = GetDC(None);
        let done = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY).is_ok();
        ReleaseDC(None, screen);
        done
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enlarging_keeps_flat_areas_and_places() {
        // White on the right half of 6 by 6.
        let bgra: Vec<u8> = (0..36).flat_map(|i| [if i % 6 < 3 { 0 } else { 255 }; 4]).collect();
        let large = Pixels { bgra, width: 6, height: 6 }.enlarged();
        assert_eq!((large.width, large.height), (24, 24));
        let row: Vec<u8> = (0..24).map(|x| large.bgra[(12 * 24 + x) * 4]).collect();
        assert!(row[..10].iter().all(|&v| v == 0) && row[14..].iter().all(|&v| v == 255), "{row:?}");
        assert!(row.windows(2).all(|w| w[0] <= w[1]) && row[11] as i32 + row[12] as i32 == 255, "{row:?}");
    }

    #[test]
    fn padding_surrounds_the_picture() {
        let padded = Pixels { bgra: vec![9; 2 * 3 * 4], width: 2, height: 3 }.padded(2);
        assert_eq!((padded.width, padded.height, padded.part(2, 2, 2, 3).bgra), (6, 7, vec![9; 24]));
        assert_eq!(padded.bgra.iter().filter(|&&v| v == 9).count(), 24);
    }

    #[test]
    fn a_window_is_blank_until_something_shows_below_its_title() {
        let mut window = Pixels { bgra: vec![30; 400 * 300 * 4], width: 400, height: 300 };
        let mut draw = |y: usize| {
            window.bgra[(y * 400 + 100) * 4..][..20 * 4].fill(200);
            window.blank()
        };
        assert!(draw(20), "that is the title");
        assert!(!draw(48 + 30), "a word in the window");
        assert!(Pixels { bgra: vec![0; 4], width: 1, height: 1 }.blank());
    }
}
