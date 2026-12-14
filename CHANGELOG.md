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

[Unreleased]: https://github.com/jeorjebot/scannio/compare/28f7339...next
