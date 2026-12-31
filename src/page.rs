//! The plugin's tile and page in the notch: what they show, and what a click there does.

use std::time::Instant;

use serde_json::{Value, json};

use crate::preview::{self, Scene};
use crate::settings::{COLORS, Easing, Group, ICONS, KNOBS, Knob, MAC, Preset, Settings, Style, built_in};

/// Size of the page's content in points, for when Fenn has not said yet. `page_size` in
/// plugin.toml is this plus the header.
const WIDTH: f32 = 616.0;
/// The left column, with the preview.
const SIDE: f32 = 250.0;
/// Cards in a row, and the space between them.
const COLUMNS: usize = 4;
const GAP: f32 = 10.0;
/// Colours of the three tabs and their icons.
const ANIMATION: &str = "#FF5CA8";
const MAGNIFY: &str = "#4DA3FF";
const LOOKS: &str = "#F5B83D";

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Animation,
    Magnify,
    Looks,
}

const TABS: [(Tab, &str); 3] = [(Tab::Animation, "Animation"), (Tab::Magnify, "Dock icons"), (Tab::Looks, "Presets")];

/// What the user did, as far as the rest of the plugin is concerned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    None,
    /// Settings changed that are still being dragged: use them, but do not write them yet.
    Trying,
    /// Settings changed for good.
    Settled,
}

pub struct Page {
    open: bool,
    width: f32,
    tab: Tab,
    /// When the preview started playing.
    playing: Option<Instant>,
    /// The slider being dragged, with the value it was last sent. Fenn moves a slider that is
    /// sent a new value, so it must not get one while the user holds it.
    held: Option<(&'static str, f32)>,
    /// Which face a look saved next will have.
    color: usize,
    icon: usize,
    /// Goes up with every look saved: a text box is only emptied by becoming another one.
    named: u32,
    /// The look deleted last, and where it was, in case that was a mistake.
    deleted: Option<(usize, Preset)>,
}

impl Page {
    pub fn new() -> Page {
        let tab = Tab::Animation;
        Page { open: false, width: WIDTH, tab, playing: None, held: None, color: 0, icon: 0, named: 0, deleted: None }
    }

    pub fn opened(&mut self) {
        self.open = true;
        self.play();
    }

    /// A slider can still be held then, and Fenn may never say that it was let go.
    pub fn closed(&mut self) -> Change {
        self.open = false;
        self.playing = None;
        if self.held.take().is_some() { Change::Settled } else { Change::None }
    }

    /// Notes how wide Fenn has made it.
    pub fn resized(&mut self, width: f32) {
        self.width = width.max(480.0);
    }

    /// Whether the preview is moving, so that the page wants drawing again soon.
    pub fn playing(&self) -> bool {
        self.open && self.playing.is_some()
    }

    fn play(&mut self) {
        self.playing = Some(Instant::now());
    }

    /// Handles a click or a change on the page.
    pub fn event(&mut self, id: &str, kind: &str, value: &Value, settings: &mut Settings) -> Change {
        let (word, rest) = id.split_once(':').unwrap_or((id, ""));
        let choice = value["index"].as_u64().unwrap_or(0) as usize;
        match (word, kind) {
            ("tab", _) => {
                self.tab = TABS.get(choice).map_or(Tab::Animation, |t| t.0);
                self.play();
            }
            ("play", _) => self.play(),
            ("on", _) => {
                settings.on = value.as_bool().unwrap_or(!settings.on);
                return Change::Settled;
            }
            ("launch", _) => {
                settings.launch = value.as_bool().unwrap_or(!settings.launch);
                return Change::Settled;
            }
            ("magnify", _) => {
                settings.magnify = value.as_bool().unwrap_or(!settings.magnify);
                return Change::Settled;
            }
            ("buttons", _) => {
                settings.buttons = value.as_bool().unwrap_or(!settings.buttons);
                return Change::Settled;
            }
            ("style", _) => {
                settings.look.style = Style::ALL.get(choice).map_or(Style::Genie, |s| s.0);
                self.play();
                return Change::Settled;
            }
            ("easing", _) => {
                settings.look.easing = Easing::ALL.get(choice).map_or(Easing::Natural, |e| e.0);
                self.play();
                return Change::Settled;
            }
            ("reset", _) => {
                self.reset(settings);
                return Change::Settled;
            }
            ("knob", _) => {
                let (Some(knob), Some(value)) = (KNOBS.iter().find(|k| k.id == rest), value.as_f64()) else {
                    return Change::None;
                };
                let before = knob.get(&settings.look);
                knob.set(&mut settings.look, value as f32);
                if kind == "commit" {
                    self.held = None;
                    self.play();
                    return Change::Settled;
                }
                if self.held.is_none_or(|(id, _)| id != knob.id) {
                    self.held = Some((knob.id, before));
                }
                // Holding still shows the effect of the slider best.
                self.playing = None;
                return Change::Trying;
            }
            ("use", _) => {
                let own = rest.strip_prefix('s').and_then(|i| i.parse().ok()).filter(|&i| i < settings.saved.len());
                if let Some(i) = own.filter(|_| on_bin(value, self.card_width())) {
                    self.deleted = Some((i, settings.saved.remove(i)));
                    return Change::Settled;
                }
                if let Some(preset) = find(rest, settings) {
                    settings.look = preset.look;
                    return Change::Settled;
                }
            }
            ("undo", _) => {
                if let Some((i, preset)) = self.deleted.take() {
                    settings.saved.insert(i.min(settings.saved.len()), preset);
                    return Change::Settled;
                }
            }
            ("undone", _) => self.deleted = None,
            ("colors", _) => self.color = swatch(value, COLORS.len()),
            ("icons", _) => self.icon = swatch(value, ICONS.len()),
            ("name", "submit")
                if settings.keep(value.as_str().unwrap_or_default(), ICONS[self.icon], COLORS[self.color]) =>
            {
                self.named += 1;
                // The next one gets another face, unless the user picks one.
                self.color = (self.color + 3) % COLORS.len();
                self.icon = (self.icon + 1) % ICONS.len();
                return Change::Settled;
            }
            _ => {}
        }
        Change::None
    }

    /// Puts the settings on the present tab back to the Mac's.
    fn reset(&mut self, settings: &mut Settings) {
        let group = if self.tab == Tab::Magnify { Group::Magnify } else { Group::Animation };
        for knob in KNOBS.iter().filter(|k| k.group == group) {
            knob.set(&mut settings.look, knob.get(&MAC));
        }
        if group == Group::Animation {
            (settings.look.style, settings.look.easing) = (MAC.style, MAC.easing);
        }
        self.play();
    }

    /// Width of a card, with four of them in a row.
    fn card_width(&self) -> f32 {
        ((self.width - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32).floor() - 2.0
    }

    // ---- Views ----

    /// The message with the tile: the look in use, in its colours.
    pub fn tile(settings: &Settings) -> Value {
        let (name, icon, color) = face(settings);
        let on = settings.on || settings.magnify;
        let state = match (settings.on, settings.magnify) {
            (true, true) => "Genie effect and magnified icons are on",
            (true, false) => "Genie effect is on",
            (false, true) => "Magnified icons are on",
            (false, false) => "Everything is off",
        };
        json!({"type": "tile", "view": {
        "type": "column", "gap": 1, "align": "center", "justify": "center",
        "tooltip": format!("{state}. Click to customise."),
        "children": [
            {"type": "icon", "icon": if on { icon.as_str() } else { "magic-wand" }, "size": 23, "fill": on,
             "color": if on { color.as_str() } else { "dim" }},
            {"type": "text", "text": if on { name.as_str() } else { "Off" }, "size": "small", "color": "dim"},
        ]}})
    }

    /// The message with the page as it is now. Moves the preview on.
    pub fn view(&mut self, settings: &Settings) -> Value {
        let selected = TABS.iter().position(|t| t.0 == self.tab);
        let (color, icon) = match self.tab {
            Tab::Animation => (ANIMATION, "magic-wand"),
            Tab::Magnify => (MAGNIFY, "magnifying-glass-plus"),
            Tab::Looks => (LOOKS, "palette"),
        };
        let head = json!({"type": "row", "gap": 10, "align": "center", "children": [
            badge(icon, color, 30.0),
            {"type": "chips", "id": "tab", "options": TABS.map(|t| t.1), "selected": selected},
            {"type": "spacer"},
            {"type": "toggle", "id": "on", "value": settings.on, "label": "Genie",
             "tooltip": "Animate windows going to and from the taskbar"},
            {"type": "toggle", "id": "magnify", "value": settings.magnify, "label": "Magnify",
             "tooltip": "Grow the taskbar's icons around the pointer"},
        ]});
        let mut body = vec![head];
        match self.tab {
            Tab::Looks => body.extend(self.looks(settings)),
            _ => body.push(self.adjust(settings)),
        }
        let mut actions = Vec::new();
        if self.tab != Tab::Looks {
            actions.push(json!({"id": "play", "icon": "play", "tooltip": "Play the preview"}));
            actions.push(
                json!({"id": "reset", "icon": "arrow-counter-clockwise", "tooltip": "Back to the Mac's settings"}),
            );
        }
        json!({"type": "page", "actions": actions,
               "view": {"type": "column", "gap": 12, "children": body}})
    }

    /// The preview beside the sliders of the present tab. Rows do not go inside these columns:
    /// Fenn would give each of them all the height that is left.
    fn adjust(&mut self, settings: &Settings) -> Value {
        let (group, color) = match self.tab {
            Tab::Magnify => (Group::Magnify, MAGNIFY),
            _ => (Group::Animation, ANIMATION),
        };
        let mut side = vec![self.stage(settings, 176.0)];
        if group == Group::Animation {
            let style = Style::ALL.iter().position(|s| s.0 == settings.look.style);
            let easing = Easing::ALL.iter().position(|e| e.0 == settings.look.easing);
            side.push(caption("shapes", "Style", color));
            side.push(json!({"type": "chips", "id": "style", "options": Style::ALL.map(|s| s.1), "selected": style}));
            side.push(caption("wave-sine", "Pace", color));
            side.push(
                json!({"type": "chips", "id": "easing", "options": Easing::ALL.map(|e| e.1), "selected": easing}),
            );
            side.push(json!({"type": "toggle", "id": "launch", "value": settings.launch,
                "label": "Animate opening apps", "tooltip": "Apps opened from the taskbar pour out of their icon as well"}));
        } else {
            let (name, icon, color) = face(settings);
            side.push(caption(&icon, &name, &color));
            // Wrapped text would take the width of the whole page.
            let lines = [
                "Move the pointer along the taskbar",
                "to try it. A click still opens the app",
                "it is on, as before.",
            ];
            let line = |(i, text): (usize, &str)| json!({"type": "text", "x": 1, "y": 9 + 17 * i, "text": text, "size": 12.5, "color": "dim"});
            let lines: Vec<Value> = lines.into_iter().enumerate().map(line).collect();
            side.push(json!({"type": "canvas", "width": SIDE, "height": 56, "shapes": lines}));
            side.push(json!({"type": "toggle", "id": "buttons", "value": settings.buttons,
                "label": "Start and search too", "tooltip": "Magnify those two buttons along with the apps"}));
        }
        let knobs: Vec<Value> = KNOBS.iter().filter(|k| k.group == group).map(|k| self.slider(k, settings)).collect();
        json!({"type": "row", "gap": 18, "children": [
            {"type": "column", "gap": 8, "children": side},
            {"type": "column", "gap": 8, "children": knobs},
        ]})
    }

    /// The little desktop, playing or still.
    fn stage(&mut self, settings: &Settings, height: f32) -> Value {
        let t = self.playing.map(|started| started.elapsed().as_secs_f32());
        let look = &settings.look;
        let scene = if self.tab == Tab::Magnify {
            let at = t.and_then(preview::pointer_at);
            if at.is_none() {
                self.playing = None;
            }
            Scene::Pointer(at.unwrap_or(0.5))
        } else {
            let at = t.and_then(|t| preview::window_at(t, look));
            if at.is_none() {
                self.playing = None;
            }
            // While a slider is held, the window hangs half way, where its shape shows most.
            Scene::Window(at.unwrap_or(if self.held.is_some() { 0.45 } else { 0.0 }))
        };
        json!({"type": "canvas", "id": "play", "width": SIDE, "height": height, "tooltip": "Click to play",
               "shapes": preview::shapes(scene, look, &face(settings).2, SIDE, height)})
    }

    /// One setting: a coloured icon, its name and value, and the slider.
    fn slider(&self, knob: &Knob, settings: &Settings) -> Value {
        const HEIGHT: f32 = 24.0;
        let value = knob.get(&settings.look);
        let sent = self.held.filter(|h| h.0 == knob.id).map_or(value, |h| h.1);
        let width = self.width - SIDE - 18.0 - 4.0;
        let mut shapes = badge_shapes(knob.icon, knob.color, HEIGHT);
        let middle = HEIGHT / 2.0;
        shapes.push(
            json!({"type": "text", "x": HEIGHT + 9.0, "y": middle, "text": knob.label, "size": 14, "color": "text"}),
        );
        shapes.push(json!({"type": "text", "x": width - 2.0, "y": middle, "text": (knob.show)(value), "size": 14,
            "color": knob.color, "anchor": "end", "bold": true}));
        json!({"type": "column", "gap": 2, "tooltip": knob.hint, "children": [
            {"type": "canvas", "width": width, "height": HEIGHT, "shapes": shapes},
            {"type": "slider", "id": format!("knob:{}", knob.id), "value": sent, "min": knob.min, "max": knob.max,
             "step": knob.step, "width": width},
        ]})
    }

    /// The cards of all looks, and the means to save another.
    fn looks(&mut self, settings: &Settings) -> [Value; 2] {
        self.playing = None; // nothing on this tab moves
        let width = self.card_width();
        let own = settings.saved.iter().enumerate().map(|(i, p)| (format!("s{i}"), p.clone()));
        let all = built_in().into_iter().enumerate().map(|(i, p)| (format!("b{i}"), p)).chain(own);
        let cards: Vec<Value> = all.map(|(id, preset)| card(&id, &preset, settings, width)).collect();

        let mut save = vec![
            badge(ICONS[self.icon], COLORS[self.color], 30.0),
            json!({"type": "input", "id": format!("name:{}", self.named), "width": 200,
                   "hint": "Name this look, press Enter"}),
            swatches("colors", COLORS.len(), |i, x, y| {
                let mut dot = vec![json!({"type": "circle", "x": x, "y": y, "r": 7, "fill": COLORS[i]})];
                if i == self.color {
                    dot.push(json!({"type": "circle", "x": x, "y": y, "r": 9.5, "stroke": "text", "width": 1.5}));
                }
                dot
            }),
            swatches("icons", ICONS.len(), |i, x, y| {
                let color = if i == self.icon { COLORS[self.color] } else { "faint" };
                vec![
                    json!({"type": "icon", "x": x, "y": y, "icon": ICONS[i], "size": 16, "color": color, "fill": true}),
                ]
            }),
            // Without one, Fenn gives a centred row all the height that is left.
            json!({"type": "spacer"}),
        ];
        if let Some((_, preset)) = &self.deleted {
            save = vec![
                badge("trash", "#8A8799", 30.0),
                json!({"type": "text", "text": format!("Deleted “{}”", preset.name)}),
                json!({"type": "spacer"}),
                json!({"type": "button", "id": "undo", "icon": "arrow-counter-clockwise", "label": "Undo", "primary": true}),
                json!({"type": "button", "id": "undone", "icon": "x", "tooltip": "Keep it deleted"}),
            ];
        }
        [
            json!({"type": "row", "gap": 10, "align": "center", "children": save}),
            json!({"type": "column", "id": "looks", "scroll": true, "children": [
                {"type": "grid", "columns": COLUMNS, "gap": GAP, "children": cards},
            ]}),
        ]
    }
}

/// A look by the number its card has: `b0` comes with the plugin, `s0` is the user's own.
fn find(card: &str, settings: &Settings) -> Option<Preset> {
    let i: usize = card.get(1..)?.parse().ok()?;
    if card.starts_with('b') { built_in().get(i).cloned() } else { settings.saved.get(i).cloned() }
}

/// Name, icon and colour of the look in use, or of one that has not been saved.
fn face(settings: &Settings) -> (String, String, String) {
    match settings.saved.iter().chain(&built_in()).find(|p| p.look == settings.look) {
        Some(p) => (p.name.clone(), p.icon.clone(), p.color.clone()),
        None => ("Custom".into(), "sliders-horizontal".into(), LOOKS.into()),
    }
}

/// Distance between the choices in a row of them, in points.
const SWATCH: f32 = 22.0;

/// A row of things to choose from; `draw` gives the shapes of one around its centre.
fn swatches(id: &str, count: usize, draw: impl Fn(usize, f32, f32) -> Vec<Value>) -> Value {
    let shapes: Vec<Value> = (0..count).flat_map(|i| draw(i, (i as f32 + 0.5) * SWATCH, 12.0)).collect();
    json!({"type": "canvas", "id": id, "width": count as f32 * SWATCH, "height": 24, "shapes": shapes})
}

/// Which of `count` choices a click was on.
fn swatch(click: &Value, count: usize) -> usize {
    ((click["x"].as_f64().unwrap_or(0.0) as f32 / SWATCH).max(0.0) as usize).min(count - 1)
}

/// A white icon on a coloured tile.
fn badge(icon: &str, color: &str, size: f32) -> Value {
    json!({"type": "canvas", "width": size, "height": size, "shapes": badge_shapes(icon, color, size)})
}

fn badge_shapes(icon: &str, color: &str, size: f32) -> Vec<Value> {
    let (middle, radius) = (size / 2.0, size * 0.28);
    vec![
        json!({"type": "rect", "x": 0, "y": 0, "w": size, "h": size, "radius": radius, "fill": color}),
        // Light from above.
        json!({"type": "rect", "x": 0, "y": 0, "w": size, "h": middle, "radius": radius, "fill": "#FFFFFF1F"}),
        json!({"type": "icon", "x": middle, "y": middle, "icon": icon, "size": size * 0.6, "color": "white", "fill": true}),
    ]
}

/// A heading in the left column.
fn caption(icon: &str, text: &str, color: &str) -> Value {
    json!({"type": "canvas", "width": SIDE, "height": 20, "shapes": [
        {"type": "icon", "x": 8, "y": 10, "icon": icon, "size": 16, "color": color, "fill": true},
        {"type": "text", "x": 23, "y": 10, "text": text, "size": 14, "color": "text", "bold": true},
    ]})
}

/// Sizes of a card and the picture on it, in points. The rest is for the name.
const CARD: f32 = 116.0;
const PICTURE: f32 = 86.0;

/// Whether a click on a card of this width was on its bin.
fn on_bin(click: &Value, width: f32) -> bool {
    let at = |axis: &str| click[axis].as_f64().unwrap_or(0.0) as f32;
    at("x") > width - 28.0 && at("y") > PICTURE
}

/// A name cut to what fits on a card beside the bin.
fn short(name: &str) -> String {
    if name.chars().count() <= 12 { name.into() } else { name.chars().take(11).chain(['…']).collect() }
}

/// A look as a card to click on, with a picture of a window half way.
fn card(id: &str, preset: &Preset, settings: &Settings, width: f32) -> Value {
    let used = preset.look == settings.look;
    let mut shapes =
        vec![json!({"type": "rect", "x": 0, "y": 0, "w": width, "h": CARD, "radius": 12, "fill": "#FFFFFF12"})];
    shapes.extend(preview::shapes(Scene::Window(0.45), &preset.look, &preset.color, width, PICTURE));
    let middle = (PICTURE + CARD) / 2.0;
    shapes.push(json!({"type": "icon", "x": 17, "y": middle, "icon": preset.icon, "size": 16, "color": preset.color, "fill": true}));
    shapes.push(json!({"type": "text", "x": 31, "y": middle, "text": short(&preset.name), "size": 14, "color": "text", "bold": used}));
    if id.starts_with('s') {
        shapes
            .push(json!({"type": "icon", "x": width - 15.0, "y": middle, "icon": "trash", "size": 15, "color": "dim"}));
    }
    if used {
        shapes.push(json!({"type": "rect", "x": 1, "y": 1, "w": width - 2.0, "h": CARD - 2.0, "radius": 11,
            "stroke": preset.color, "width": 2}));
        shapes.push(json!({"type": "circle", "x": width - 15.0, "y": 15, "r": 8, "fill": preset.color}));
        shapes.push(json!({"type": "icon", "x": width - 15.0, "y": 15, "icon": "check", "size": 11, "color": "white"}));
    }
    json!({"type": "canvas", "id": format!("use:{id}"), "width": width, "height": CARD, "shapes": shapes,
           "tooltip": format!("Use {}", preset.name)})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start() -> (Page, Settings) {
        let settings = Settings { on: true, launch: true, magnify: true, buttons: false, look: MAC, saved: Vec::new() };
        (Page::new(), settings)
    }

    /// The value a slider is sent, found by its id anywhere in a view.
    fn sent(view: &Value, id: &str) -> Option<f64> {
        if view["id"] == id && view["type"] == "slider" {
            return view["value"].as_f64();
        }
        let parts = view.as_array().into_iter().flatten().chain(view.as_object().into_iter().flat_map(|o| o.values()));
        parts.filter(|v| v.is_array() || v.is_object()).find_map(|v| sent(v, id))
    }

    #[test]
    fn a_slider_is_left_alone_while_it_is_held() {
        let (mut page, mut settings) = start();
        assert_eq!(page.event("knob:curve", "change", &json!(1.5), &mut settings), Change::Trying);
        assert_eq!(page.event("knob:curve", "change", &json!(2.0), &mut settings), Change::Trying);
        assert_eq!((settings.look.curve, sent(&page.view(&settings), "knob:curve")), (2.0, Some(1.0)));
        assert_eq!(page.event("knob:curve", "commit", &json!(2.0), &mut settings), Change::Settled);
        assert_eq!(sent(&page.view(&settings), "knob:curve"), Some(2.0));
    }

    #[test]
    fn a_slider_still_held_when_the_page_closes_counts() {
        let (mut page, mut settings) = start();
        assert!(page.closed() == Change::None, "nothing was changed");
        assert!(page.event("knob:size", "change", &json!(1.4), &mut settings) == Change::Trying);
        assert!(page.closed() == Change::Settled && settings.look.size == 1.4);
        page.event("knob:size", "change", &json!(1.6), &mut settings);
        page.event("knob:size", "commit", &json!(1.6), &mut settings);
        assert!(page.closed() == Change::None, "it has been saved already");
    }

    #[test]
    fn a_look_can_be_saved_used_deleted_and_brought_back() {
        let (mut page, mut settings) = start();
        settings.look.stretch = 0.6;
        assert_eq!(page.event("name:0", "submit", &json!("Mine"), &mut settings), Change::Settled);
        let mine = settings.saved[0].clone();
        page.event("use:b0", "click", &Value::Null, &mut settings);
        assert_eq!(settings.look, MAC);
        page.event("use:s0", "click", &Value::Null, &mut settings);
        assert_eq!(settings.look, mine.look);
        page.event("use:s0", "click", &json!({"x": page.card_width() - 10.0, "y": 100}), &mut settings);
        assert!(settings.saved.is_empty());
        page.event("undo", "click", &Value::Null, &mut settings);
        assert_eq!(settings.saved, [mine]);
    }

    #[test]
    fn nonsense_from_outside_changes_nothing() {
        let (mut page, mut settings) = start();
        let before = settings.clone();
        for (id, value) in [
            ("use:b99", Value::Null),
            ("use:s0", Value::Null),
            ("use:", Value::Null),
            ("use:é", Value::Null),
            ("use:s0", json!({"x": 140, "y": 100})),
            ("undo", Value::Null),
            ("knob:none", json!(1)),
            ("knob:curve", json!("fast")),
            ("colors", json!({"x": 1e9, "y": 0})),
            ("name:0", json!("Typing")),
        ] {
            assert_eq!(page.event(id, "change", &value, &mut settings), Change::None, "{id}");
        }
        assert_eq!(settings, before);
    }

    #[test]
    fn resetting_a_tab_leaves_the_other_alone() {
        let (mut page, mut settings) = start();
        (settings.look.fade, settings.look.size) = (0.5, 2.0);
        page.event("reset", "click", &Value::Null, &mut settings);
        assert_eq!((settings.look.fade, settings.look.size), (0.0, 2.0));
    }
}
