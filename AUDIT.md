# Pre-release audit record

Date: 2026-12-07

## Dependency audit

Tool: cargo-audit 0.23.0. RustSec database commit: 7720381ba9643c278c87f0a39c94c5e129d1522d (2026-12-05). Cargo.lock contains 427 packages including the root package. Audit exit code: 0; known vulnerability findings: 0; informational warnings: 1.

- RUSTSEC-2026-0543: chrono 0.4.45 is unmaintained. In v0.7.0, application date/time handling was migrated to Jiff 0.2.46. The locked Windows x64 dependency graph no longer includes chrono; Cargo.lock still contains it through an optional serde_with dependency, so the full-lockfile audit reports the same informational warning. Do not manually remove lockfile entries. This is not an observed exploitable vulnerability.
- This is a snapshot of the advisory database, not a security guarantee. Re-run the audit before distribution.

## License review

The v0.7.0 Windows x64 normal dependency graph contains 222 third-party entries (including proc macros). THIRD_PARTY_NOTICES.md lists the declared licenses and collected notice filenames. The notice collection reported zero missing entries after recognizing LICENCE and obtaining missing files from pinned upstream revisions or the official MPL text. Review source headers, notice coverage and separately bundled installer components before publication; this is an inventory, not a legal compliance certification.

## Functional verification

Version 0.6.0: 22 Rust tests passed, JavaScript regression and mocked 100,000-file rendering tests passed. An isolated WebView build passed real copy/move, conflict handling, cancellation (4 of 2,000 entries copied; all source files retained), and 10,000-file navigation. The production executable passed transfer operations but live native-title-bar switching did not reliably restore custom frame geometry. Version 0.6.1 changes that setting to apply at startup. Production executable WebView tests passed: native frame inset 31 px after restart, custom inset restored to 1 px after restart, preferences and session restored, cancellation after 2 of 2,000 files copied with all sources preserved. Release build and NSIS packaging succeeded.

Version 0.7.0: 24 Rust tests passed (including time format and DST tests), JavaScript regressions and mock rendering passed. Production WebView tests passed settings, independent split view, conflict handling, move, cancellation (3 of 2,000 copied, all source files retained), title bar restart, session restore and navigation/selection in a real 10,000-file folder. The NSIS archive passed 7-Zip integrity testing; its embedded executable matched the standalone executable after the exact Tauri UNK-to-NSS bundle marker change was modeled. Installer execution was not tested.

Version 0.8.0: 24 Rust tests passed; automated release script completed with exit code 0, including source regressions, RustSec audit, release compilation, NSIS payload verification, 222 dependency notices and checksum manifest. Production executable passed all executed WebView stress and functional checks (12 cycles, 10,000 real synthetic files; see PERFORMANCE.md), including conflict policy, same-volume move, cancellation after 3 of 2,000 copies with all originals retained, and session/title-bar restart. Clipboard mutation was skipped to preserve existing clipboard contents. The manually triggered GitHub workflow is prepared but has not run remotely.

Outstanding: real cross-program clipboard interoperability, installer/upgrade/uninstall in a disposable VM, full license review, signing, and release approval. No public release or remote repository is configured.
