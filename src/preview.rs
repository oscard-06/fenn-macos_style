//! A little desktop that shows what a look does, drawn with Fenn's canvas shapes from the same
//! arithmetic as the real thing.

use serde_json::{Value, json};

use crate::dock;
use crate::genie::{self, Area};
use crate::settings::Look;

/// The apps on the little bar: colour and icon.
const APPS: [(&str, &str); 7] = [
    ("#FF7A59", "folder"),
    ("#34C77B", "chat-circle"),
    ("#4DA3FF", "compass"),
    ("#FF5CA8", "music-note"),
    ("#F5B83D", "sun"),
    ("#A66BFF", "game-controller"),
    ("#2BC4C4", "camera"),
];
/// Which of them the window belongs to.
const APP: usize = 4;
/// Pauses while the preview plays, in seconds: before the window opens again, and at the end.
const PAUSE: f32 = 0.3;

/// What the little desktop is doing.
#[derive(Clone, Copy)]
pub enum Scene {
    /// The window at some point on its way, 0 open to 1 inside the bar.
    Window(f32),
    /// The pointer somewhere along the bar, 0 to 1.
    Pointer(f32),
}

/// The window's progress `t` seconds into the preview, or None when it is over.
pub fn window_at(t: f32, look: &Look) -> Option<f32> {
    if t < look.closing {
        Some(look.easing.at(t / look.closing))
    } else if t < look.closing + PAUSE {
        Some(1.0)
    } else if t < look.closing + PAUSE + look.opening {
        Some(1.0 - look.easing.at((t - look.closing - PAUSE) / look.opening))
    } else {
        None
    }
}

/// Where the pointer is `t` seconds into the preview: once along the bar and back.
pub fn pointer_at(t: f32) -> Option<f32> {
    const SECONDS: f32 = 3.0;
    (t < SECONDS).then(|| 0.5 - 0.42 * (t / SECONDS * std::f32::consts::TAU).sin())
}

/// The shapes of a scene `width` by `height` points, with a wallpaper in the colour `tint`.
pub fn shapes(scene: Scene, look: &Look, tint: &str, width: f32, height: f32) -> Vec<Value> {
    let mut out = wallpaper(tint, width, height);
    // Everything on the bar is sized by the distance between icons.
    let pitch = (width * 0.115).min(30.0);
    let bar = Area {
        left: (width - pitch * 7.6) / 2.0,
        top: height - pitch * 1.2,
        right: (width + pitch * 7.6) / 2.0,
        bottom: height - pitch * 0.15,
    };
    let icon = |i: usize| width / 2.0 + (i as f32 - 3.0) * pitch;

    if let Scene::Window(progress) = scene {
        let window = Area { left: width * 0.14, top: height * 0.1, right: width * 0.8, bottom: height * 0.66 };
        let (x, half) = (icon(APP), pitch * 0.3);
        let slot = Area { left: x - half, top: bar.top + 2.0, right: x + half, bottom: bar.bottom - 2.0 };
        // The scale stands for a full screen, so the curve is that of a real window.
        draw_window(
            &mut out,
            &genie::rows(progress, window, slot, width / 1600.0, look),
            genie::strength(progress, look),
        );
    }

    out.push(json!({"type": "rect", "x": bar.left, "y": bar.top, "w": bar.right - bar.left, "h": bar.bottom - bar.top,
        "radius": pitch * 0.3, "fill": "#14121FE0", "stroke": "#FFFFFF38"}));
    let pointer = if let Scene::Pointer(at) = scene { Some(bar.left + at * (bar.right - bar.left)) } else { None };
    let shelf = (bar.top + bar.bottom) / 2.0 + pitch * 0.32;
    let mut icons: Vec<(usize, f32, f32)> = (0..APPS.len())
        .map(|i| {
            let (x, size) = pointer.map_or((icon(i), 1.0), |p| dock::place(icon(i), p, pitch, 1.0, look));
            (i, x, size)
        })
        .collect();
    icons.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (i, x, size) in icons {
        let side = pitch * 0.64 * size;
        out.push(json!({"type": "rect", "x": x - side / 2.0, "y": shelf - side, "w": side, "h": side,
            "radius": side * 0.26, "fill": APPS[i].0}));
        out.push(json!({"type": "icon", "x": x, "y": shelf - side / 2.0, "icon": APPS[i].1, "size": side * 0.62,
            "color": "white", "fill": true}));
    }
    if let Some(x) = pointer {
        out.push(json!({"type": "icon", "x": x + 4.0, "y": shelf - pitch * 0.1, "icon": "cursor", "size": 15,
            "color": "white", "fill": true}));
    }
    out
}

/// Soft circles of light in one colour, `#RRGGBB`, on a night sky.
fn wallpaper(tint: &str, width: f32, height: f32) -> Vec<Value> {
    let sky =
        |fill: String| json!({"type": "rect", "x": 0, "y": 0, "w": width, "h": height, "radius": 12, "fill": fill});
    let mut out = vec![sky("#1D1836".into()), sky(format!("{tint}4D"))];
    let circles = [(0.8, 0.3, 0.3, "59"), (0.8, 0.3, 0.19, "80"), (0.2, 0.65, 0.36, "40"), (0.5, 0.75, 0.42, "33")];
    for (x, y, r, alpha) in circles {
        out.push(json!({"type": "circle", "x": x * width, "y": y * height, "r": r * height, "fill": format!("{tint}{alpha}")}));
    }
    out
}

/// The window as a stack of slices, coloured by what of it each one shows.
fn draw_window(out: &mut Vec<Value>, rows: &[genie::Row], strength: f32) {
    let alpha = |hex: &str| format!("{hex}{:02X}", (strength.clamp(0.0, 1.0) * 255.0) as u8);
    // From the top: title bar, a heading, lines of text, the rest of the page.
    let colour = |v: f32| match v {
        v if v < 0.13 => "#E9E6F5",
        v if v < 0.45 => "#FFC95C",
        v if v < 0.5 => "#FFFFFF",
        v if v < 0.56 => "#C9C4DE",
        v if v < 0.63 => "#FFFFFF",
        v if v < 0.69 => "#C9C4DE",
        v if v < 0.76 => "#FFFFFF",
        v if v < 0.82 => "#C9C4DE",
        _ => "#FFFFFF",
    };
    // Enough slices for a smooth edge, and few enough to send thirty times a second.
    const SLICES: usize = 44;
    let at = |v: f32| {
        let i = rows.partition_point(|r| r.v < v).clamp(1, rows.len() - 1);
        let (a, b) = (rows[i - 1], rows[i]);
        let t = if b.v > a.v { ((v - a.v) / (b.v - a.v)).clamp(0.0, 1.0) } else { 1.0 };
        let mix = |a: f32, b: f32| a + (b - a) * t;
        (mix(a.y, b.y), mix(a.left, b.left), mix(a.right, b.right))
    };
    let round = |v: f32| (v * 10.0).round() / 10.0;
    for i in 0..SLICES {
        let (v, next) = (i as f32 / SLICES as f32, (i + 1) as f32 / SLICES as f32);
        let ((y, l, r), (y2, l2, r2)) = (at(v), at(next));
        if y2 - y < 0.02 {
            continue;
        }
        // Overlapping a little hides the seams, but would show in a see-through window.
        let y2 = if strength >= 1.0 { y2 + 0.6 } else { y2 };
        let points = [[l, y], [r, y], [r2, y2], [l2, y2]].map(|p| p.map(round));
        out.push(json!({"type": "polygon", "points": points, "fill": alpha(colour(v + 0.5 / SLICES as f32))}));
    }
    let (y, left, right) = at(0.065);
    for (i, colour) in ["#FF5F57", "#FEBC2E", "#28C840"].iter().enumerate() {
        let size = (right - left) / 160.0;
        let x = left + (8.0 + 9.0 * i as f32) * size;
        out.push(
            json!({"type": "circle", "x": round(x), "y": round(y), "r": round(2.6 * size), "fill": alpha(colour)}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{MAC, built_in};

    #[test]
    fn the_preview_closes_the_window_opens_it_and_ends() {
        assert_eq!(window_at(0.0, &MAC), Some(0.0));
        assert_eq!(window_at(MAC.closing + PAUSE / 2.0, &MAC), Some(1.0));
        assert!(window_at(MAC.closing + PAUSE + MAC.opening * 0.99, &MAC).unwrap() < 0.05);
        assert_eq!(window_at(MAC.closing + PAUSE + MAC.opening, &MAC), None);
        assert!(pointer_at(1.0).is_some() && pointer_at(3.0).is_none());
    }

    #[test]
    fn every_look_can_be_drawn_at_any_moment() {
        for look in built_in().iter().map(|p| p.look) {
            for step in 0..=20 {
                let at = step as f32 / 20.0;
                for scene in [Scene::Window(at), Scene::Pointer(at)] {
                    let text = json!(shapes(scene, &look, "#4DA3FF", 240.0, 170.0)).to_string();
                    assert!(!text.contains("null"), "a number that is not one: {text}");
                    assert!(text.len() < 16_000, "{} bytes is much to send at every frame", text.len());
                }
            }
        }
    }
}
