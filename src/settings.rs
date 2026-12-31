//! Everything the user can change, the looks that come with the plugin, and the file it is
//! all kept in.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::{Map, Value, json};

/// The kind of movement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    /// Pours into the bar like the genie on a Mac.
    Genie,
    /// Shrinks evenly, as the Mac's plainer "Scale effect" does.
    Scale,
}

impl Style {
    pub const ALL: [(Style, &str); 2] = [(Style::Genie, "Genie"), (Style::Scale, "Scale")];
}

/// How the time is spread over the movement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    Natural,
    Snappy,
    Gentle,
    Rush,
}

impl Easing {
    pub const ALL: [(Easing, &str); 4] =
        [(Easing::Natural, "Natural"), (Easing::Snappy, "Snappy"), (Easing::Gentle, "Gentle"), (Easing::Rush, "Rush")];

    /// How far along the movement is after the part `t` of its time, both 0 to 1.
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Natural => t, // the movement itself starts and ends softly
            Easing::Snappy => 1.0 - (1.0 - t).powi(2),
            Easing::Gentle => t * t * (3.0 - 2.0 * t),
            Easing::Rush => t * t,
        }
    }
}

/// Everything about how the plugin looks: what a preset holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub style: Style,
    pub easing: Easing,
    /// Seconds a window takes into the bar, and back out.
    pub closing: f32,
    pub opening: f32,
    /// How strongly the sides bend; 1 is the Mac's.
    pub curve: f32,
    /// How far the bottom of a window runs ahead of its top, 0 to 1.
    pub stretch: f32,
    /// How see-through a window gets on its way, 0 to 1.
    pub fade: f32,
    /// How many times slower it goes with Shift held.
    pub slow: f32,
    /// How many times its size the icon under the pointer grows to.
    pub size: f32,
    /// How many icons to each side grow with it.
    pub reach: f32,
    /// How far the neighbours move aside, 0 to 1.
    pub spread: f32,
    /// How many milliseconds the icons trail the pointer by.
    pub glide: f32,
}

/// The Mac's genie, as measured from a recording, with a Dock-like magnification.
pub const MAC: Look = Look {
    style: Style::Genie,
    easing: Easing::Natural,
    closing: 0.497,
    opening: 0.497,
    curve: 1.0,
    stretch: 0.0,
    fade: 0.0,
    slow: 10.0,
    size: 2.0,
    reach: 2.5,
    spread: 0.5,
    glide: 35.0,
};

/// Which part of the page a setting is on.
#[derive(Clone, Copy, PartialEq)]
pub enum Group {
    Animation,
    Magnify,
}

/// A setting that is a number: one slider on the page and one entry in the file.
pub struct Knob {
    pub id: &'static str,
    pub group: Group,
    pub label: &'static str,
    pub hint: &'static str,
    pub icon: &'static str,
    pub color: &'static str,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    /// The value as the user reads it.
    pub show: fn(f32) -> String,
    /// Where the value lives in a look.
    pub of: fn(&mut Look) -> &mut f32,
}

impl Knob {
    pub fn get(&self, look: &Look) -> f32 {
        *(self.of)(&mut look.clone())
    }

    /// Sets it, kept within bounds. A number that is not one is ignored.
    pub fn set(&self, look: &mut Look, value: f32) {
        if value.is_finite() {
            *(self.of)(look) = value.clamp(self.min, self.max);
        }
    }
}

fn seconds(v: f32) -> String {
    format!("{v:.2} s")
}

fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

fn times(v: f32) -> String {
    format!("{v:.1}×")
}

/// Every number that can be set, in the order the page shows them.
pub const KNOBS: [Knob; 10] = [
    Knob {
        id: "closing",
        group: Group::Animation,
        label: "Minimise",
        hint: "How long a window takes to pour into the bar",
        icon: "arrow-down",
        color: "#FF7A59",
        min: 0.1,
        max: 2.0,
        step: 0.01,
        show: seconds,
        of: |l| &mut l.closing,
    },
    Knob {
        id: "opening",
        group: Group::Animation,
        label: "Open",
        hint: "How long it takes to pour back out",
        icon: "arrow-up",
        color: "#34C77B",
        min: 0.1,
        max: 2.0,
        step: 0.01,
        show: seconds,
        of: |l| &mut l.opening,
    },
    Knob {
        id: "curve",
        group: Group::Animation,
        label: "Curve",
        hint: "How early the sides pinch in; 100% is the Mac's",
        icon: "hourglass",
        color: "#A66BFF",
        min: 0.4,
        max: 2.5,
        step: 0.05,
        show: percent,
        of: |l| &mut l.curve,
    },
    Knob {
        id: "stretch",
        group: Group::Animation,
        label: "Stretch",
        hint: "How far the bottom of the window runs ahead of the top",
        icon: "arrows-vertical",
        color: "#FF5CA8",
        min: 0.0,
        max: 1.0,
        step: 0.05,
        show: percent,
        of: |l| &mut l.stretch,
    },
    Knob {
        id: "fade",
        group: Group::Animation,
        label: "Fade",
        hint: "How see-through the window gets on its way",
        icon: "ghost",
        color: "#4DA3FF",
        min: 0.0,
        max: 1.0,
        step: 0.05,
        show: percent,
        of: |l| &mut l.fade,
    },
    Knob {
        id: "slow",
        group: Group::Animation,
        label: "Shift",
        hint: "How many times slower it plays with Shift held",
        icon: "clock-countdown",
        color: "#F5B83D",
        min: 2.0,
        max: 20.0,
        step: 1.0,
        show: |v| format!("{v:.0}× slower"),
        of: |l| &mut l.slow,
    },
    Knob {
        id: "size",
        group: Group::Magnify,
        label: "Size",
        hint: "How large the icon under the pointer grows",
        icon: "magnifying-glass-plus",
        color: "#4DA3FF",
        min: 1.0,
        max: 2.5,
        step: 0.05,
        show: times,
        of: |l| &mut l.size,
    },
    Knob {
        id: "reach",
        group: Group::Magnify,
        label: "Reach",
        hint: "How many icons on each side grow with it",
        icon: "broadcast",
        color: "#34C77B",
        min: 1.0,
        max: 5.0,
        step: 0.25,
        show: |v| format!("{v:.1} icons"),
        of: |l| &mut l.reach,
    },
    Knob {
        id: "spread",
        group: Group::Magnify,
        label: "Spread",
        hint: "How far the neighbours move aside",
        icon: "arrows-out-line-horizontal",
        color: "#FF7A59",
        min: 0.0,
        max: 1.0,
        step: 0.05,
        show: percent,
        of: |l| &mut l.spread,
    },
    Knob {
        id: "glide",
        group: Group::Magnify,
        label: "Glide",
        hint: "How softly the icons follow the pointer",
        icon: "wind",
        color: "#A66BFF",
        min: 0.0,
        max: 150.0,
        step: 5.0,
        show: |v| format!("{v:.0} ms"),
        of: |l| &mut l.glide,
    },
];

/// A look with a name, and a face to know it by.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub icon: String,
    pub color: String,
    pub look: Look,
}

/// The faces a saved look can have.
pub const COLORS: [&str; 8] = ["#FF5CA8", "#FF7A59", "#F5B83D", "#34C77B", "#2BC4C4", "#4DA3FF", "#7C6BFF", "#A66BFF"];
pub const ICONS: [&str; 8] = ["star", "heart", "lightning", "flame", "leaf", "moon", "sparkle", "rocket-launch"];

/// Longest name that fits on a card, in characters.
const NAME: usize = 18;
/// As many of the user's own looks as are kept.
pub const MOST: usize = 24;

/// The looks that come with the plugin.
pub fn built_in() -> Vec<Preset> {
    let preset = |name: &str, icon: &str, color: &str, look| Preset {
        name: name.into(),
        icon: icon.into(),
        color: color.into(),
        look,
    };
    vec![
        preset("macOS", "apple-logo", "#4DA3FF", MAC),
        preset(
            "Swift",
            "lightning",
            "#F5B83D",
            Look { easing: Easing::Snappy, closing: 0.3, opening: 0.26, size: 1.5, reach: 2.0, glide: 15.0, ..MAC },
        ),
        preset(
            "Silk",
            "feather",
            "#A66BFF",
            Look {
                easing: Easing::Gentle,
                closing: 0.85,
                opening: 0.75,
                stretch: 0.25,
                fade: 0.25,
                reach: 3.5,
                glide: 90.0,
                ..MAC
            },
        ),
        preset(
            "Elastic",
            "arrows-vertical",
            "#FF5CA8",
            Look { closing: 0.7, opening: 0.6, curve: 1.4, stretch: 0.85, size: 2.1, spread: 1.0, ..MAC },
        ),
        preset(
            "Vortex",
            "spiral",
            "#34C77B",
            Look { easing: Easing::Rush, closing: 0.55, curve: 2.5, stretch: 0.5, fade: 0.4, size: 1.9, ..MAC },
        ),
        preset(
            "Minimal",
            "arrows-in",
            "#FF7A59",
            Look {
                style: Style::Scale,
                easing: Easing::Snappy,
                closing: 0.28,
                opening: 0.24,
                fade: 0.8,
                size: 1.3,
                reach: 1.5,
                spread: 0.2,
                ..MAC
            },
        ),
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Whether windows are animated.
    pub on: bool,
    /// Whether apps opened from the bar are animated as well.
    pub launch: bool,
    /// Whether the bar's icons are magnified.
    pub magnify: bool,
    /// Whether Start and search are magnified along with the apps.
    pub buttons: bool,
    pub look: Look,
    /// The looks the user has saved.
    pub saved: Vec<Preset>,
}

fn file(folder: &Path) -> PathBuf {
    folder.join("settings.json")
}

impl Settings {
    /// Reads them from the plugin's data folder. What is missing or makes no sense there gets
    /// its default, so a damaged file loses no more than the damaged part.
    pub fn load(folder: &Path) -> Settings {
        let read: Value =
            fs::read(file(folder)).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        Settings::from_json(&read)
    }

    /// Written beside the old file first, so that a crash half way cannot lose the looks.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let new = folder.join("settings.new");
        fs::write(&new, format!("{:#}", self.to_json()))?;
        fs::rename(new, file(folder))
    }

    fn from_json(v: &Value) -> Settings {
        let saved = v["saved"].as_array().into_iter().flatten().filter_map(preset_from_json).take(MOST).collect();
        Settings {
            on: v["on"].as_bool().unwrap_or(true),
            launch: v["launch"].as_bool().unwrap_or(true),
            magnify: v["magnify"].as_bool().unwrap_or(true),
            buttons: v["buttons"].as_bool().unwrap_or(false),
            look: look_from_json(&v["look"]),
            saved,
        }
    }

    fn to_json(&self) -> Value {
        let saved: Vec<Value> = self
            .saved
            .iter()
            .map(|p| json!({"name": p.name, "icon": p.icon, "color": p.color, "look": look_to_json(&p.look)}))
            .collect();
        json!({"on": self.on, "launch": self.launch, "magnify": self.magnify, "buttons": self.buttons,
               "look": look_to_json(&self.look), "saved": saved})
    }

    /// Saves the present look as `name`, in place of one of the user's own by that name.
    /// False if there is no name or no room.
    pub fn keep(&mut self, name: &str, icon: &str, color: &str) -> bool {
        let name: String = name.trim().chars().take(NAME).collect();
        let preset = Preset { name, icon: icon.into(), color: color.into(), look: self.look };
        if preset.name.trim().is_empty() {
            return false;
        }
        match self.saved.iter().position(|p| p.name.to_lowercase() == preset.name.to_lowercase()) {
            Some(i) => self.saved[i] = preset,
            None if self.saved.len() < MOST => self.saved.push(preset),
            None => return false,
        }
        true
    }
}

fn look_to_json(look: &Look) -> Value {
    let mut out = Map::new();
    let name = |all: &[(Style, &str)]| all.iter().find(|s| s.0 == look.style).map(|s| s.1.to_string());
    out.insert("style".into(), json!(name(&Style::ALL)));
    out.insert("easing".into(), json!(Easing::ALL.iter().find(|e| e.0 == look.easing).map(|e| e.1)));
    for knob in &KNOBS {
        // Through text, or 0.3 would be written as 0.30000001192092896.
        let value: f64 = knob.get(look).to_string().parse().unwrap_or_default();
        out.insert(knob.id.into(), json!(value));
    }
    Value::Object(out)
}

fn look_from_json(v: &Value) -> Look {
    let mut look = MAC;
    if let Some(style) = Style::ALL.iter().find(|s| v["style"] == s.1) {
        look.style = style.0;
    }
    if let Some(easing) = Easing::ALL.iter().find(|e| v["easing"] == e.1) {
        look.easing = easing.0;
    }
    for knob in &KNOBS {
        if let Some(value) = v[knob.id].as_f64() {
            knob.set(&mut look, value as f32);
        }
    }
    look
}

fn preset_from_json(v: &Value) -> Option<Preset> {
    let one_of = |all: &[&str], v: &Value| all.iter().find(|a| *v == **a).unwrap_or(&all[0]).to_string();
    let name: String = v["name"].as_str()?.trim().chars().take(NAME).collect();
    (!name.is_empty()).then(|| Preset {
        name,
        icon: one_of(&ICONS, &v["icon"]),
        color: one_of(&COLORS, &v["color"]),
        look: look_from_json(&v["look"]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_survives_being_written_and_read() {
        let mut settings = Settings {
            on: false,
            launch: false,
            magnify: true,
            buttons: true,
            look: built_in()[3].look,
            saved: Vec::new(),
        };
        assert!(settings.keep(" Mine ", "flame", "#34C77B"));
        assert_eq!(Settings::from_json(&settings.to_json()), settings);
        assert_eq!(settings.saved[0].name, "Mine");
    }

    #[test]
    fn a_damaged_file_loses_only_the_damaged_part() {
        let text = r#"{"on": false, "look": {"closing": 99, "opening": "x", "size": 2, "style": "?"},
                       "saved": [7, {"name": " "}, {"name": "ok", "color": "nonsense"}]}"#;
        let read = Settings::from_json(&serde_json::from_str(text).unwrap());
        assert_eq!(read.look, Look { closing: 2.0, size: 2.0, ..MAC });
        assert!(!read.on && read.launch && read.magnify);
        assert_eq!(read.saved.len(), 1);
        assert_eq!(read.saved[0].color, COLORS[0]);
    }

    #[test]
    fn what_the_file_lacks_gets_its_default() {
        assert!(!Settings::from_json(&json!({"on": false})).on);
        assert_eq!(Settings::from_json(&Value::Null).look, MAC);
    }

    #[test]
    fn saving_under_a_name_in_use_replaces_that_look() {
        let mut settings = Settings::from_json(&Value::Null);
        assert!(!settings.keep("  ", ICONS[0], COLORS[0]));
        assert!(settings.keep("One", ICONS[0], COLORS[0]) && settings.keep("one", ICONS[1], COLORS[1]));
        assert_eq!((settings.saved.len(), settings.saved[0].icon.as_str()), (1, ICONS[1]));
        for i in 0..2 * MOST {
            settings.keep(&i.to_string(), ICONS[0], COLORS[0]);
        }
        assert_eq!(settings.saved.len(), MOST);
    }

    #[test]
    fn every_look_that_comes_with_the_plugin_is_within_bounds() {
        for preset in built_in() {
            for knob in &KNOBS {
                assert!((knob.min..=knob.max).contains(&knob.get(&preset.look)), "{} {}", preset.name, knob.id);
            }
        }
    }

    #[test]
    fn time_starts_at_the_start_and_ends_at_the_end() {
        for (easing, name) in Easing::ALL {
            assert_eq!(
                (easing.at(-1.0), easing.at(0.0), easing.at(1.0), easing.at(2.0)),
                (0.0, 0.0, 1.0, 1.0),
                "{name}"
            );
        }
    }
}
