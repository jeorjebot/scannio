# Working on scannio

Conventions for anyone — person or agent — changing this fork. `README.md`
describes what scannio is and how it is built; this file holds the habits.

## Where this fork is going

This is a fork of [nbadino/scannio](https://github.com/nbadino/scannio). The
work here is meant to go back upstream as a pull request, so every change is
written to be reviewed by someone who did not see it being made.

The interface stays **egui**. A Tauri + Svelte front end was measured against it
on real hardware and dropped: egui does the same job with less CPU and less
latency per frame.

## Language

Everything new is in **English**: code, comments, identifiers, file names,
branch names, commit messages, `README.md`, `docs/` and this file. Upstream
code is written in Italian; leave it alone unless the change is about
translating it, and then translate a whole unit (a file, a screen) in a commit
of its own.

## Formatting

Upstream code is **not** formatted with `rustfmt`, and this fork keeps it that
way. Do not run `cargo fmt` on the workspace: it would rewrite every file and
bury the real change in a diff nobody can review. Match the style of the code
around you.

## Branches

| Branch     | What it is                                                         |
|------------|--------------------------------------------------------------------|
| `main`     | a mirror of `upstream/main`, never committed to directly           |
| `next`     | where finished work lands; the pull request upstream starts here   |
| `feat/...` | one feature, branched from `next`                                  |
| `fix/...`  | one fix, branched from `next`                                      |

A branch is rebased on `next` and fast-forwarded into it, so the history of
`next` stays a straight line of meaningful commits. Pushing to `upstream` is
disabled in the local clone on purpose: anything for nbadino goes through a
pull request.

Some work — reorganising shots into sessions, reviewing which features stay —
is explored without committing until the shape is agreed. Only the agreed
result is committed.

## Commit messages

[Gitmoji](https://gitmoji.dev/): the emoji itself, a space, then a subject in
the imperative, under about seventy characters, with no full stop.

```
✨ Capture from the camera through AVFoundation on macOS

Frames arrive as BGRA and only the latest is kept, so a slow analysis
drops frames instead of queueing them.
```

| Emoji | For                                   |
|-------|---------------------------------------|
| ✨    | a new feature                          |
| 🐛    | a bug fix                              |
| ♻️    | a refactor that changes no behaviour   |
| ⚡️    | a performance improvement              |
| 💄    | interface and styling                  |
| 🌐    | translation and localisation           |
| ✅    | tests                                  |
| 📝    | documentation                          |
| 🔧    | configuration                          |
| 👷    | CI                                     |
| ⬆️    | dependencies                           |
| 🔖    | a release                              |
| 🚚    | moving or renaming things              |
| 🔥    | removing code or files                 |

The body says what the subject cannot: why it was done this way, what was
ruled out. Skip it when the subject says everything.

A commit that adds a changelog entry carries the entry together with the change
it describes.

## The changelog

`CHANGELOG.md` follows [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/)
and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Add an entry whenever a change alters what someone can do, see or rely on,
including a fixed bug. Do not add one for a refactor, a test, a comment or a
dependency bump that changes nothing observable.

Entries go under `## [Unreleased]`, in one of the sections Keep a Changelog
defines: `Added`, `Changed`, `Deprecated`, `Removed`, `Fixed`, `Security`.
Write for someone who uses scannio and has not read the code: say what it does
for them, one entry per thing, a full sentence each. No commit hashes, no
internal type names.

## Before you commit

`just check` builds the workspace and runs every test. `just check-linux` does
the same on Linux in a Docker container, so a change to platform code can be
checked from any machine; CI runs both on Linux, macOS and Windows. Tests come first: a test
is watched failing before the code that makes it pass. `just lint` runs Clippy;
upstream already has warnings, so it is advisory, but do not add new ones.

## The camera and the scanner

Code that talks to a scanner sends it **only** standard UVC requests: reading
values, and setting standard controls (focus, exposure) to values inside the
range the device itself reports. Never write to vendor extension units, never
send a command that was not observed in a capture of the vendor's own software,
never anything that looks like a firmware update. A scanner that stops
responding is not something a test can give back.

## Trying it

`just gui` opens the interface on the first camera, external ones first.
`just demo` opens it without hardware. On macOS, run these from Terminal: the
camera permission belongs to the app that launched scannio.
