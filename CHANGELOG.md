# Changelog

All notable changes to this fork of scannio are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Everything before this file existed is the upstream initial commit, version
0.1.0.

## [Unreleased]

### Added

- scannio runs on macOS. It captures from USB cameras and document scanners
  through the system's own camera framework, with no ffmpeg to install, and
  lists external cameras before the built-in one, so a connected scanner is
  the one it opens. On macOS the system always decodes the camera's video, so
  shots are taken from decoded frames rather than from the camera's original
  JPEG. The lamp switch has no effect there: the lamp command exists only for
  the IRIScan Desk on Windows.
- scannio runs on Linux. It captures through Video4Linux2 and, as on Windows,
  keeps the camera's own JPEG, so shots come from the original compressed
  frame. A camera that offers no MJPEG is read through ffmpeg instead.
  Building it needs clang, which the V4L2 bindings use.
- `SCANNIO_RESOLUTION` chooses the camera size the interface opens, as
  `4608x3456` or `max` for the largest the camera offers. On macOS and Linux
  the largest is the default.

### Changed

- On macOS shortcuts are shown with ⌘ instead of Ctrl, "Apri cartella" opens
  the folder in Finder, and exports go to `~/Documents/scannio`.

[Unreleased]: https://github.com/jeorjebot/scannio/compare/28f7339...next
