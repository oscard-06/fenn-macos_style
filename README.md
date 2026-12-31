<p align="center"><img src="assets/banner.png" alt="macOS Style for Fenn: the genie effect and Dock magnification on Windows 11"></p>

<p align="center"><b>Minimise a window on Windows and it just… vanishes.<br>With macOS Style it pours into its icon, and pours back out when you want it.</b></p>

<p align="center"><img src="assets/genie.gif" width="820" alt="Three windows pouring into their own icons on Fenn's taskbar, and back out"></p>

<p align="center"><sub>Recorded on a real desktop, at real speed.</sub></p>

A plugin for [Fenn](https://fenn.click) that brings two things people miss from a Mac: the **genie
effect**, and **Dock icons that grow** under your pointer. One small program written in Rust, nothing
else to install.

<p align="center">
  <a href="https://github.com/oscard-06/fenn-macos_style/releases/latest"><b>Download</b></a> ·
  <a href="https://github.com/oscard-06/fenn-macos_style/releases/download/v1.0.0/macos-style-trailer.mp4"><b>Trailer</b></a> ·
  <a href="#make-it-yours"><b>Make it yours</b></a> ·
  <a href="#good-to-know"><b>Good to know</b></a> ·
  <a href="CHANGELOG.md"><b>What's new</b></a>
</p>

## Get it

Open [macOS Style on Fenn's website](https://fenn.click/plugins/macos-style), press **Install in
Fenn**, and minimise something.

Or do it by hand: download the `macos-style` zip from the
[latest release](https://github.com/oscard-06/fenn-macos_style/releases/latest) and drop it on Fenn's
notch. New versions can be there a little earlier, as Fenn's website reviews each one first.

You need Windows 11, with Fenn's taskbar switched on at the bottom of the screen, in any of its
five styles.

> **Try this first:** hold <kbd>Shift</kbd> while you minimise or restore. Slow motion, just like on a Mac.

## Icons that wave

<p align="center"><img src="assets/dock.gif" width="792" alt="Taskbar icons growing and parting as the pointer moves over them"></p>

Icons swell to twice their size and their neighbours make way. They are drawn from each app's own
artwork, so they stay sharp, and badges come along. Start and search keep still unless you say
otherwise.

## As close as we could measure

"Looks about right" was not good enough. The shape and timing follow
[Raphael Salaja's analysis](https://www.raphaelsalaja.com/work/genie) of the macOS Dock, and a test
holds them against his 120 fps recording of a real minimise:

| | |
|---|---|
| **On average** | within **1 point** of the real thing |
| **At worst** | never more than **4 points** off |

Several windows of the same app? Each one goes to its own icon.

Apps you open from the taskbar pour out of their icon too, in whichever preset you use. Prefer them
to open the usual way? Switch off **Animate opening apps**.

## Make it yours

Click the tile in the notch. A small desktop shows every change as you make it.

<p align="center"><img src="assets/animation.png" width="646" alt="The Animation tab: style, pace and six sliders beside a live preview"></p>

<table>
  <tr>
    <td width="50%"><img src="assets/dock-icons.png" alt="The Dock icons tab: size, reach, spread and glide"></td>
    <td width="50%"><img src="assets/presets.png" alt="The Presets tab with six built-in looks"></td>
  </tr>
  <tr>
    <td><b>Dock icons.</b> How large they grow, how many join in, how far they part, how smoothly they follow.</td>
    <td><b>Presets.</b> Six to start from, and up to 24 of your own: pick a colour and an icon, type a name, press Enter.</td>
  </tr>
</table>

### Six looks in the box

<p align="center"><img src="assets/presets.gif" width="720" alt="The six presets, each pouring away in its own way"></p>

| Preset | What it feels like |
|---|---|
| **macOS** | The one you know |
| **Swift** | Gone in 0.3 seconds |
| **Silk** | Slow, soft and a little see-through |
| **Elastic** | The bottom runs ahead, the top catches up |
| **Vortex** | Down the plughole |
| **Minimal** | No genie, just a neat shrink |

A preset holds the settings of both tabs, but not the switches at the top that turn each effect on
or off.

<p align="center">
  <a href="https://github.com/oscard-06/fenn-macos_style/releases/download/v1.0.0/macos-style-trailer.mp4"><img src="assets/trailer.png" width="640" alt="Watch the trailer (35 seconds, with sound)"></a><br>
  <sub>35 seconds, with sound</sub>
</p>

## Good to know

**Nothing leaves your PC.** The plugin looks at pictures of your windows and of the taskbar to do its
work. They stay in memory and are never saved, and it makes no network connections.

<details>
<summary><b>What it does on your PC</b></summary>

- Turns off Windows' own animations (minimise, maximise, close) for ordinary app windows
  while it runs, one window at a time. No Windows setting is changed.
- Keeps a minimised window fully transparent, so that it does not flash before it pours back
  out. The windows are listed in the plugin's data folder; a second small process shows them
  again if the plugin is killed, and so does the next start.
- Hides an app's new window as it is made after you click the app's icon on the taskbar, until
  there is something to see in it, for at most 0.4 seconds once it is on screen. Any other new
  window that appears in the 10 seconds after a click is hidden for a moment too, while the
  plugin checks whose it is.
- Finds icons by looking for the app's picture in a screenshot of the taskbar. If it is not
  there, the window goes to the pointer if that is on the bar, else to where the icon last
  was, else to the middle.
- Reads Fenn's settings file for your pinned apps, the icons you gave them and the style of the
  taskbar. It never writes to it.
- Tells the windows of one app apart by the icon you click, else by the order they were opened in.
- Draws the magnified icons on a click-through layer over the bar. Fenn's own icons are painted
  out below it, not changed. To follow badges and highlights it reads the bar's picture while
  the pointer is there, and the icons that Windows and Fenn's settings have for your apps.
- Keeps a picture of each minimised window in graphics memory until it is restored, and an
  off-screen stand-in for each open one.

</details>

<details>
<summary><b>Limits</b></summary>

- Left without the effect: fullscreen windows without a title bar, programs run as
  administrator, and everything if animations are off in Windows' accessibility settings.
- A window that supplies its own see-through picture (`UpdateLayeredWindow`) pours in, but
  comes back at once: Windows gives no way to hide it that could be undone.
- What pours out is the window as it was when minimised. Anything that changed since appears
  when it lands.
- An app that takes longer than 10 seconds to open, or whose icon is not recognised, opens the
  usual way. So does one opened from the Start menu or by a shortcut. One that shows nothing in
  its window at first pours out empty and fills in afterwards.
- If the plugin starts while an app already has several windows open, it can mix up their icons,
  unless you minimise by clicking the icon.
- Magnified icons do not show in screenshots and recordings; the bar looks ordinary there. The
  picture above was made with a build that allows it.
- An icon that matches none that Windows or Fenn has for the app is enlarged from the bar's own
  small picture, so it is less sharp: Start and search if they are included, and for about half
  a second an app that has just been opened.
- The bar itself does not grow: a click goes to what Fenn has under the pointer. The tray, the
  clock and plugins are not magnified.
- Windows says that a window was minimised a few milliseconds after it has gone. Its stand-in
  is nearly always there in time; now and then it is a frame or two late.
- Not tried: several monitors, HDR, display scaling above 100%, a taskbar that hides itself.

</details>

## Under the hood

One thread animates windows and talks to Fenn, one draws the magnified icons, and one reads the
bar for it, so that nothing holds up a frame. They sleep until there is something to do, and
draw only while something moves.

An arrow means "uses". Click a box to open its file.

```mermaid
%% Started from https://gitdiagram.com/oscard-06/fenn-macos_style, arrows redrawn from the code
flowchart TD

subgraph group_start["Start and safety"]
  main["Starts and ends everything<br/>[main.rs]"]
  events["Window events, talk with Fenn<br/>[events.rs]"]
  hidden["Hidden windows and their list<br/>[hidden.rs]"]
  guard["Second process, the safety net<br/>[guard.rs]"]
end

subgraph group_core["Decides what to do"]
  app["The state, and each event<br/>[app.rs]"]
end

subgraph group_effect["Genie effect"]
  overlay["Windows on the move<br/>[overlay.rs]"]
  genie["The shape at any moment<br/>[genie.rs]"]
  mirror["Stand-ins for windows<br/>[mirror.rs]"]
end

subgraph group_icons["Dock magnification"]
  magnifier["Follows the pointer<br/>[magnifier.rs]"]
  reader["Reads the bar<br/>[reader.rs]"]
  dock["Finds icons, makes the wave<br/>[dock.rs]"]
end

subgraph group_page["Page in the notch"]
  page["Tile and page<br/>[page.rs]"]
  preview["The small desktop<br/>[preview.rs]"]
  settings["Settings and presets<br/>[settings.rs]"]
end

subgraph group_shared["Shared"]
  surface["Draws on the screen<br/>[surface.rs]"]
  bar["Where the taskbar is<br/>[bar.rs]"]
  icons["Loads app icons<br/>[icons.rs]"]
  matching["Finds a picture in another<br/>[matching.rs]"]
  pixels["Screenshots and bitmaps<br/>[pixels.rs]"]
end

main -->|"starts"| guard
main -->|"runs"| app
main -->|"watches windows"| events
main -->|"opens"| hidden
guard -->|"shows windows again"| hidden
app -->|"takes events from"| events
app -->|"hides and shows"| hidden
app -->|"animates"| overlay
app -->|"prepares stand-ins"| mirror
app -->|"switches and tunes"| magnifier
app -->|"finds a window's icon"| icons
app -->|"finds the taskbar"| bar
app -->|"takes screenshots"| pixels
app -->|"shows"| page
overlay -->|"asks for the shape"| genie
overlay -->|"draws on"| surface
overlay -->|"follows magnified icons"| magnifier
magnifier -->|"asks what is there"| reader
magnifier -->|"asks for the wave"| dock
magnifier -->|"draws on"| surface
magnifier -->|"finds the taskbar"| bar
reader -->|"finds icons and badges"| dock
reader -->|"gets sharp artwork"| icons
reader -->|"recognises apps"| matching
reader -->|"takes screenshots"| pixels
reader -->|"finds the taskbar"| bar
icons -->|"looks on the bar"| matching
bar -->|"asks for the bar's style"| icons
icons -->|"takes screenshots"| pixels
mirror -->|"copies windows"| pixels
page -->|"draws"| preview
page -->|"changes"| settings
preview -->|"same shape"| genie
preview -->|"same wave"| dock

click main "https://github.com/oscard-06/fenn-macos_style/blob/main/src/main.rs"
click events "https://github.com/oscard-06/fenn-macos_style/blob/main/src/events.rs"
click hidden "https://github.com/oscard-06/fenn-macos_style/blob/main/src/hidden.rs"
click guard "https://github.com/oscard-06/fenn-macos_style/blob/main/src/guard.rs"
click app "https://github.com/oscard-06/fenn-macos_style/blob/main/src/app.rs"
click overlay "https://github.com/oscard-06/fenn-macos_style/blob/main/src/overlay.rs"
click genie "https://github.com/oscard-06/fenn-macos_style/blob/main/src/genie.rs"
click mirror "https://github.com/oscard-06/fenn-macos_style/blob/main/src/mirror.rs"
click magnifier "https://github.com/oscard-06/fenn-macos_style/blob/main/src/magnifier.rs"
click reader "https://github.com/oscard-06/fenn-macos_style/blob/main/src/reader.rs"
click dock "https://github.com/oscard-06/fenn-macos_style/blob/main/src/dock.rs"
click page "https://github.com/oscard-06/fenn-macos_style/blob/main/src/page.rs"
click preview "https://github.com/oscard-06/fenn-macos_style/blob/main/src/preview.rs"
click settings "https://github.com/oscard-06/fenn-macos_style/blob/main/src/settings.rs"
click surface "https://github.com/oscard-06/fenn-macos_style/blob/main/src/surface.rs"
click bar "https://github.com/oscard-06/fenn-macos_style/blob/main/src/bar.rs"
click icons "https://github.com/oscard-06/fenn-macos_style/blob/main/src/icons.rs"
click matching "https://github.com/oscard-06/fenn-macos_style/blob/main/src/matching.rs"
click pixels "https://github.com/oscard-06/fenn-macos_style/blob/main/src/pixels.rs"

classDef toneBlue fill:#dbeafe,stroke:#2563eb,stroke-width:1.5px,color:#172554
classDef toneAmber fill:#fef3c7,stroke:#d97706,stroke-width:1.5px,color:#78350f
classDef toneMint fill:#dcfce7,stroke:#16a34a,stroke-width:1.5px,color:#14532d
classDef toneRose fill:#ffe4e6,stroke:#e11d48,stroke-width:1.5px,color:#881337
classDef toneIndigo fill:#e0e7ff,stroke:#4f46e5,stroke-width:1.5px,color:#312e81
classDef toneTeal fill:#ccfbf1,stroke:#0f766e,stroke-width:1.5px,color:#134e4a
class main,events,hidden,guard toneBlue
class app toneRose
class overlay,genie,mirror toneAmber
class magnifier,reader,dock toneMint
class page,preview,settings toneIndigo
class surface,bar,icons,matching,pixels toneTeal
```

<details>
<summary><b>What is in each file</b></summary>

| File | What it does |
|---|---|
| `src/main.rs` | Starts everything, and puts everything back at the end |
| `src/app.rs` | The state, and what to do about each event. **Start reading here** |
| `src/events.rs` | Window events from Windows, messages from and to Fenn |
| `src/genie.rs` | The shape of the effect at any moment: pure arithmetic |
| `src/overlay.rs` | The windows that are moving, and where each one is |
| `src/surface.rs`, `surface.hlsl` | A see-through layer on the screen, drawn by the graphics card |
| `src/magnifier.rs` | Magnification: follows the pointer and draws the icons larger |
| `src/reader.rs` | Reads the bar for it: recognises the icons and keeps track of them |
| `src/dock.rs` | The arithmetic of both: finding icons and badges, and the wave |
| `src/settings.rs` | Every setting with its slider, the presets, and the file they are kept in |
| `src/page.rs`, `preview.rs` | The tile, the page in the notch, and the small desktop on it |
| `src/mirror.rs` | Stand-ins that copy a window, and take its place the moment it vanishes |
| `src/hidden.rs` | Keeps minimised windows transparent, and the list that brings them back |
| `src/guard.rs` | The second process, for when the first is killed |
| `src/bar.rs` | Where Fenn's taskbar is |
| `src/icons.rs`, `matching.rs` | Loads an app's icon, and finds it on the bar. Reads Fenn's settings |
| `src/window.rs`, `pixels.rs` | Small helpers for other programs' windows and for bitmaps |
| `tests/macos-recording.txt` | The recording the shape is tested against |

</details>

### Build it yourself

Needs Rust and the Visual C++ build tools.

```powershell
./build.ps1
cargo test
cargo clippy --all-targets
```

`build.ps1` makes `bin/macos-style.exe`. Fenn runs its own copy of the plugin, so copy `bin`,
`plugin.toml`, `README.md` and `LICENSE` to `%APPDATA%\Fenn\plugins\macos-style` to use a new build;
switch the plugin off first, as Windows locks a running .exe.

## Thanks

To [Raphael Salaja](https://www.raphaelsalaja.com/work/genie), for taking the Dock apart frame by
frame and publishing the recording (MIT).

[MIT licence](LICENSE). Not affiliated with Apple. macOS is a trademark of Apple Inc.
