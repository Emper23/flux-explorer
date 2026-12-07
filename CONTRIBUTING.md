# Contributing to Flux Explorer

Flux Explorer is a Windows file manager built with Rust and Tauri 2, with a local HTML/CSS/JavaScript UI.

## Local development

Requirements: Windows x64, WebView2 Runtime, Visual Studio Build Tools with Desktop development with C++, Rust stable (MSVC), and Node.js for JavaScript syntax checks.

```powershell
cd src-tauri
cargo test --locked --lib
cargo run --locked
```

To create the Windows installer, install Tauri CLI 2.x (the current development version is 2.13.0), then run:

```powershell
cargo install tauri-cli --version 2.13.0 --locked
cargo tauri build --bundles nsis --ci -- --locked
```

## Release candidate automation

On Windows, install the pinned Tauri CLI and cargo-audit, ensure Node.js 24 and 7-Zip are available, then run from the project root:

```powershell
cargo install tauri-cli --version 2.13.0 --locked
cargo install cargo-audit --version 0.23.0 --locked
.\scripts\build-release.ps1
```

The script refuses to overwrite an existing version stage, runs source tests and RustSec, checks the NSIS archive/payload, collects notices and writes a checksum manifest and release metadata under src-tauri/target/flux-VERSION/release. It does not install, sign, promote or publish the application. The manual GitHub workflow uploads unreviewed candidate artifacts only. A locked build is not a claim of bit-for-bit reproducibility across toolchains.

## Installer payload and license inventory

With 7-Zip installed, test the NSIS archive and compare its executable to the corresponding standalone release:

```powershell
.\scripts\verify-installer.ps1 -ReleaseDir .\src-tauri\target\release
```

This allows only the known Tauri bundle marker change when comparing SHA-256 hashes. It does not execute the installer. Test installation, upgrade and uninstall separately in a disposable Windows VM.

To regenerate the third-party notice inventory from the locked Windows graph:

```powershell
cd src-tauri
cargo tree --locked --offline --target x86_64-pc-windows-msvc --edges normal --prefix none --format '{p} | {l}' --no-dedupe > target/windows-dependencies.txt
Get-Content target/windows-dependencies.txt | Sort-Object -Unique | Set-Content target/windows-dependencies-unique.txt
cd ..
.\scripts\collect-notices.ps1 -FetchUpstream
```

The upstream fallback uses pinned crate revisions and the official MPL text. Review the generated bundle before distribution.

## Isolated WebView testing

Use Node.js 22+ and Windows WebView2. Build a test-only executable with separate temporary app data:

```powershell
cd src-tauri
cargo build --locked --features isolated-test-profile
cd ..
node tests/webview-native.cjs src-tauri/target/debug/tidy-vault.exe
node tests/webview-perf.cjs src-tauri/target/debug/tidy-vault.exe 10000
```

To run a bounded stress workload with 10,000 files and 12 navigation/scroll cycles, append the cycle count and an optional JSON report path:

```powershell
node tests/webview-perf.cjs src-tauri/target/debug/tidy-vault.exe 10000 12 src-tauri/target/soak.json
```

The process-tree sample includes WebView2 descendants. Private bytes represent private committed memory; summed working sets can double-count shared pages. CPU is sampled as a percentage of one logical core for processes present at both sample points. Navigation includes IPC and polling; heap/DOM counters are sampled, not a leak detector. The script does not force garbage collection. Cycle count is bounded to 60.

The scripts create disposable profiles and fixtures; the real clipboard is modified only when initially empty and the sequence still matches. Do not distribute the isolated test executable. The production release is built without this feature.

## Changes

- Use focused changes and explain the behavior, risks, and how it was tested.
- Add regression tests for filesystem changes. Use temporary directories, never personal files.
- Do not overwrite or delete existing destinations silently. Do not retry destructive operations automatically.
- Keep IPC commands scoped to the local trusted UI; do not expose credentials or personal paths in logs.
- For UI changes, test window controls, keyboard navigation, and opening folders.

Before proposing a pull request, run `node --check ui/app.js` and `node tests/ui-regression.cjs` from the project root and the Rust tests above. Report any tests that could not be run. Contributions are licensed under the repository's MIT license.
