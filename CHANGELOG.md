# Changelog

All notable changes to Stressfield are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/). No version has been released yet.

## [Unreleased]

### Added

- Checks for two solver weaknesses, each switchable: a warning for MYSTRAN buckling of solid elements, and
  CalculiX buckling asked for at least 6 modes with only the lowest asked ones kept.
- `--data` option; runs with `--settings` or `--shot` no longer write to the user's data folders.
- Neutral finite element model with coordinate systems, topology, validation,
  mass summary, edits and a native JSON file format.
- Nastran bulk data reader and writer.
- CalculiX input deck reader and writer.
- Result readers for MYSTRAN F06 and CalculiX FRD and DAT files.
- Scene building, camera and picking for the 3D view.
- Strength calculations with theory notes: composite laminates, interlaminar
  shear and tension, joints, metallic strength and stability, composite and
  sandwich panels, fatigue and damage tolerance.
- Application shell: docked layout, dark theme, panes, preferences and a
  picture mode for screenshots. Several commands are present but disabled.
- Logo, icons and wordmarks.
- Benchmark fixtures from MYSTRAN 19.0.0 and CalculiX 2.24, with solver notes.
- Architecture notes, roadmap, readme and MIT licence.
