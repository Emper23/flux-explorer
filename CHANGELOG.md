# Changelog

## 0.8.1 — Optional Windows folder integration

- Add an opt-in default verb for normal filesystem folders and drives, available only from an installed copy of Flux Explorer.
- Preserve existing user-level folder defaults; restore only associations owned by the installed app. Add an NSIS pre-uninstall restoration hook.
- Accept validated local folder paths on launch and forward new folder requests to the existing instance.
- Does not replace the desktop shell, Win+E, virtual shell folders or file type associations. Network/UNC launch paths are not supported.

## 0.8.0 — Release hardening

- Resolve the system time zone once per folder listing, search, duplicate scan and detail inspection rather than once per file.
- Add bounded WebView stress-test cycles and sampled process-tree private memory, working set, handles, CPU, JavaScript heap and DOM counters.
- Add a local release-build script with locked builds, tests, RustSec audit, NSIS payload verification, dependency notices, metadata and checksums.
- Add a manually triggered GitHub Actions release-candidate workflow that uploads artifacts without publishing a release.

## 0.7.0 — Pre-beta maintenance

- Migrate application time formatting and timestamps from Chrono to Jiff; preserve existing history and date-display formats.
- Test historical timestamps, Bangkok time and daylight-saving transitions.
- Collect missing dependency notices from verified upstream revisions and the official MPL text; recognize LICENCE filenames.
- Chrono remains an optional lockfile dependency of serde_with but is absent from the Windows x64 active graph.

## 0.6.1 — Window stability patch

- Apply native/custom title-bar preference at startup instead of switching the Win32 frame live.
- Clearly indicate restart requirement in Settings.
- Extend WebView tests to verify both frame modes after restart and preserve session/preferences.

## 0.6.0 — File operations preview

- Replace Settings dropdowns with theme-aware radio segments and keyboard-accessible switches.
- Add a single active transfer batch for paste and drag/drop, with a progress panel, current file byte count and sampled throughput.
- Use CopyFileExW with fail-if-exists and a cancel callback; check cancellation between source entries and recursive copy steps.
- Add Keep both and Skip conflict policies. No replace option is provided.
- Block normal window close while a transfer is active.
- Completed operations are not rolled back on cancellation. Cross-volume Cut remains disabled and partial destination directories may remain.

## 0.5.0 — Native experience preview

- Windows file clipboard using CF_HDROP and Preferred DropEffect, with sequence-checked updates after partial Cut.
- Optional locally persisted session restore (up to 32 tabs, off by default).
- Settings for dark/light/system themes, view, hidden files, preview pane, session restore and native title bar.
- Independent split folder browser with virtualized rows, Copy/Cut/Paste and navigation.
- Optional native Windows title bar instead of custom integrated controls; Windows owns any available Snap Layout UI.
- Add clipboard encoding, session validation and UI regression tests.

## 0.4.0 — Performance preview

- Virtualize detail rows and both grid sizes, preserving absolute selection indexes.
- Load native icons and thumbnails only for the mounted window; deduplicate icon requests and discard obsolete thumbnail work.
- Bound frontend image caches by bytes and entries with LRU eviction.
- Key native thumbnail cache by path, size, modification time and requested thumbnail dimensions.
- Cap raw image thumbnail fallback size.
- Add deterministic render-window and cache regression tests; benchmarks measure HTML generation, not end-to-end Explorer performance.

## 0.3.0 — Stability preview

- Reject stale navigation and search responses; retain failed Cut paths.
- Verify reviewed duplicate hashes again before recycling files.
- Write a pending move journal before each organizer/undo move and commit history incrementally.
- Preserve corrupted history; block unresolved moves until manually reviewed.
- Atomically replace JSON state and lock the data directory across current-version instances.
- Restrict manual organization to reviewed paths, sizes and categories.
- Preserve existing empty category directories on Undo.
- Move watcher shutdown off the UI thread and add regression tests.

### Earlier hardening included in this release

### Changed
- Hardened file and folder name validation and category directory validation.
- Changed file creation, copying and moves to avoid overwriting existing destinations.
- Rejected automatic copy/delete fallback on failed Cut operations; cross-volume Cut is temporarily unsupported.
- Skipped directory reparse points in recursive search and duplicate scanning.
- Added a local content security policy and bounded UI/native icon caches.
- Balanced COM initialization and cleanup for native icon and thumbnail extraction.
- Serialized custom window-control commands and debounced window-state queries.

### Known limitations
- Installer and uninstaller need end-to-end verification.
- No published security or performance benchmark yet.
- Existing window lifecycle error requires further reproduction.

## 0.2.0
- Windows file explorer with tabs, file previews, Quick Access, native icons, file organization, duplicate finding, and a custom title bar.
- Renamed from TidyExplorer to Flux Explorer and added new branding.
