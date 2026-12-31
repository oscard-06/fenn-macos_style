# Changelog

What is new in each version of macOS Style, newest first. Dates are year-month-day.

## [1.1.2] - 2026-12-31

### Fixed

- **Dragging icons along the taskbar is smooth.** Magnified icons were drawn over the ones being
  moved. They now step aside during a drag and come back after it.

## [1.1.1] - 2026-12-31

### Fixed

- **Apps no longer flash up before their opening animation.** Windows' own animation could show the
  window for about 0.2 seconds first, as it did with Terminal. New windows are now hidden before
  Windows shows them.
- **Apps that keep running after you close their window** pour out as well when you open them again
  from the taskbar.
- **Windows of apps like Gemini and Figma go to the right icon.** Such an app has a pinned icon and
  a second one for its open window. Windows now go to the second, and no longer to the middle of the
  taskbar if the app's launcher was given another icon in Fenn.

## [1.1.0] - 2026-12-31

### Added

- **Apps pour out of their icon when you open them from the taskbar**, not only when you restore
  them. It follows your preset or your own settings, like every other window. "Animate opening apps"
  on the Animation tab turns it off.

## [1.0.2] - 2026-12-30

### Fixed

- **Windows come out of their own icon** when you click it to minimise and again to restore. Fenn
  shrinks an icon a little while it is pressed. Some were not recognised at that size, and the window
  could come out of another icon that looked similar.
- **Slider changes are always kept.** One was lost at the next start if Fenn did not say that the
  slider had been let go, for example because the page closed first.

### Changed

- For an app that you gave another icon in Fenn, only that icon is looked for on the taskbar, no
  longer the app's original one as well.

## [1.0.1] - 2026-12-30

### Fixed

- **Works on all five of Fenn's taskbar styles.**
  - Floating: icons are sharp and whole when they grow, and windows land on their icon. The plugin
    was looking 6 pixels too low.
  - Islands and Full width: "Start and search too" works, and icons grow even with only one or two
    apps on the taskbar.

## [1.0.0] - 2026-12-30

The first release.

### Added

- **The genie effect** for minimising and restoring windows, within 1 point on average of a 120 fps
  recording of a real Mac. Hold Shift for slow motion.
- **Dock magnification** for the icons on Fenn's taskbar, badges included. Start and search can join
  in.
- **Presets:** six to start from, and room for 24 of your own.
- **A page in the notch** where all of it can be changed, with a live preview.

[1.1.2]: https://github.com/oscard-06/fenn-macos_style/compare/v1.1.1...v1.1.2
[1.1.1]: https://github.com/oscard-06/fenn-macos_style/compare/v1.1.0...v1.1.1
[1.1.0]: https://github.com/oscard-06/fenn-macos_style/compare/v1.0.2...v1.1.0
[1.0.2]: https://github.com/oscard-06/fenn-macos_style/compare/v1.0.1...v1.0.2
[1.0.1]: https://github.com/oscard-06/fenn-macos_style/compare/v1.0.0...v1.0.1
[1.0.0]: https://github.com/oscard-06/fenn-macos_style/releases/tag/v1.0.0
