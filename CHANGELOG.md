# Changelog

All notable changes to this project are documented here.

## [2.2.0] - 2026-12-09

### Features

- Flag sessions waiting on you in the tray and add code-change stats

### Miscellaneous

- Release 2.1.0
- Release 2.2.0

## [2.1.0] - 2026-12-08

### Features

- Add a menu-bar tray with a glance at today and live activity
- Give the main window a native macOS look

### Miscellaneous

- Release 2.0.0
- Release 2.1.0

## [2.0.0] - 2026-12-08

### Features

- [**breaking**] Read usage from the opencode v2 api instead of its database

### Bug Fixes

- Keep activity, token and session views readable
- Count repeats and timings where they happened, and find every service
- Show a real cache-hit rate and a readable succeeded badge

### Documentation

- Describe chronotile 2 on the opencode v2 api
- Refresh the readme, site and screenshots for 2.0

### Miscellaneous

- Changed gitignore
- Release 2.0.0
- Release 1.1.0

## [1.1.0] - 2026-10-01

### Features

- Add claude code as a data source with a combined view

### Miscellaneous

- Release 1.0.1
- Release 1.1.0

## [1.0.1] - 2026-08-26

### Miscellaneous

- Release 1.0.0
- Refactoring of overview page

## [1.0.0] - 2026-08-24

### Features

- Price the usage opencode records as free

### Bug Fixes

- Stop a fresh install failing on the first cache rebuild

### Documentation

- Correct outdated and untrue claims on the site and readme
- Describe the models.dev request and the pages it feeds

### Miscellaneous

- Release 0.9.0

## [0.9.0] - 2026-08-24

### Refactoring

- Replace the custom query hook with tanstack query

### Miscellaneous

- Release 0.8.0

## [0.8.0] - 2026-08-24

### Features

- Adopt apple-style motion, materials and typography

### Miscellaneous

- Release 0.7.0

## [0.7.0] - 2026-08-24

### Features

- Show the full-year spend heatmap and highlight the selected range

### Miscellaneous

- Release 0.6.0

## [0.6.0] - 2026-08-24

### Features

- Add skills page with per-skill load analytics

### Miscellaneous

- Release 0.5.0

## [0.5.0] - 2026-08-24

### Features

- Check for updates at launch and from the macOS app menu

### Styling

- Drop the model cost-share legend and reveal full agent names on hover

### Miscellaneous

- Release 0.4.0

## [0.4.0] - 2026-08-24

### Features

- Add session tree, model variants, ranged heatmap and index rebuild

### Miscellaneous

- Ignore local .tmp workspace
- Release 0.3.1

## [0.3.1] - 2026-08-14

### Miscellaneous

- Release 0.3.0
- Rename local storage key

## [0.3.0] - 2026-08-14

### Features

- Add self-update plumbing to the tauri backend
- Add updater and process plugin js dependencies
- Add update check and install to settings
- Publish signed updater artifacts and manifest on release

### Documentation

- Document in-app updates and signing secrets

### Miscellaneous

- Release 0.2.1

## [0.2.1] - 2026-08-14

### Features

- Distinguish git and directory projects with icons

### Miscellaneous

- Release 0.2.0

## [0.2.0] - 2026-08-13

### Features

- Add github pages landing page

### Miscellaneous

- Release 0.1.1
- Add github pages deploy workflow

## [0.1.1] - 2026-08-13

### Features

- Build windows and linux bundles in the release workflow

### Miscellaneous

- Release 0.1.0
- Support apple code signing and notarization in release workflow

## [0.1.0] - 2026-08-13

### Features

- Initial commit
- Chronotile - opencode usage analytics desktop app
- Move refresh action to a standalone header button

### Documentation

- Add comprehensive readme and mit license

### Miscellaneous

- Replace vite favicon with chronotile mark
- Add tag-driven release workflow with changelog sync

