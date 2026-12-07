# Security policy

Flux Explorer is pre-release software with access to files available to the current Windows user. It is not a sandbox for untrusted content.

## Supported versions

The current development version (0.8.x) is reviewed on a best-effort basis. There is no production support or security response SLA.

## Reporting a vulnerability

If private vulnerability reporting is enabled on the project's eventual GitHub repository, use Security > Report a vulnerability. Otherwise request a private reporting channel from the maintainers without publishing exploit details, personal file paths, or credentials. Do not test against other users' systems.

Include the affected version, platform, minimal reproduction using disposable files, expected and actual behavior, and impact. Do not attach private files.

## Known limitations

- Cut across volumes is rejected rather than falling back to copy/delete. Copy to the destination, verify it, and delete the source separately if appropriate.
- Recursive copy rejects symbolic links and directory reparse points. Failed copies can leave incomplete destination folders.
- Organization and undo now use a write-ahead journal and incremental history. This is not a fully atomic multi-file transaction. If `history.pending.json` is unresolved, organization and undo stop; preserve the journal and review the recorded source/destination with a maintainer. Never delete the journal or move files blindly. Back up important files.
- Duplicate hashes are rechecked before recycle, but external changes between verification and deletion remain possible. Recycle Bin usage is not immediate disk-space reclamation.
- The instance lock only protects builds that implement it. Close older versions before using 0.3.x.
- Directory junction races, concurrent instances, dependency advisories, installer behavior, and memory use still need deeper testing.
- File clipboard uses CF_HDROP and an optional Preferred DropEffect; clipboard changes during a move are guarded by sequence numbers. Clipboard contents are not exported or logged. Native clipboard interoperability requires additional manual testing across applications.
- Session restore is opt-in, uses local WebView2 storage, and omits UNC paths. Mapped network drives can still be drive-letter paths.
- Transfer cancellation is cooperative. Completed moves/copies remain; cancellation of a recursive copy may leave a partial destination directory. Never automatically delete an existing destination to recover from an error. The transfer controller serializes copy/move batches, not every other filesystem operation.
- Release artifacts are unsigned until a signing process is established.
