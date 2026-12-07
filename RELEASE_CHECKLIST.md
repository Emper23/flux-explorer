# Release checklist

Do not treat a successful compilation as a stable release.

## Build and verification

- [ ] Review the exact source revision and Cargo.lock; use a clean working tree.
- [ ] Run node --check ui/app.js, node tests/ui-regression.cjs and node tests/performance.cjs.
- [ ] Run cargo test --locked --lib.
- [ ] Run isolated WebView tests on disposable fixtures (see CONTRIBUTING.md).
- [ ] Run the production executable without test-only environment flags; verify navigation and window controls.
- [ ] Test copy, move, partial cancellation, duplicate conflicts, and recovery with disposable files.
- [ ] Test clipboard interoperability with Windows Explorer in both directions.
- [ ] Run cargo audit using the current RustSec database; resolve or document each finding.
- [ ] Review third-party licenses and include all required notices with the distributed artifacts.
- [ ] Build the Windows x64 NSIS installer with no isolated-test-profile feature.
- [ ] Run scripts/verify-installer.ps1 against the release directory to check archive integrity and executable payload.
- [ ] Test install, upgrade, and uninstall in a clean Windows VM. Verify that user documents and app data are not removed unexpectedly.
- [ ] Verify artifact SHA-256 checksums and Authenticode signing status.
- [ ] Prepare release notes with known limitations and test evidence.
- [ ] Obtain maintainer approval before publishing.

## Publication

Publish only the reviewed source and approved release assets. Do not publish user data, logs, debug builds, temporary test fixtures, signing keys or target directories. Keep a previous verified version available for rollback. Do not promise benchmark results or production support without evidence.

Unsigned builds may trigger Windows SmartScreen. A checksum verifies file integrity, not publisher identity.
