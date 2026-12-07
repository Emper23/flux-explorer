# Performance measurement

## Method

Windows x64, 12 logical CPU cores, approximately 15.9 GiB physical RAM. Node.js 24.22.2, release binaries, WebView2 with a disposable profile. Test files are synthetic small text files, not personal data. No forced garbage collection. Measurements are local observations, not a comparison with Windows Explorer or a cross-machine speed claim.

```powershell
node tests/webview-perf.cjs src-tauri/target/flux-0.7.0/release/FluxExplorer.exe 10000 12 src-tauri/target/soak-0.7.0.json
```

Use a fresh, isolated app instance. The optional cycle count is 0–60; 0 performs only the original viewport checks. Each stress cycle alternates a one-file folder with a 10,000-file folder, changes the view, checks the final file is reachable, returns to the top, and waits briefly. At the end, the test returns to details view and samples after idle periods.

Private bytes are the sum of committed private memory for the root process and its descendants (including WebView2). Working-set sums can double-count shared pages. CPU is a percentage of one logical core over the sample interval, based on processes present at both samples; it excludes CPU used by processes that disappear before the next sample. JavaScript heap and DOM counters describe the inspected WebView target. Peaks are sampled, not continuous maxima. Navigation timings include IPC and polling. Reports do not include user paths or file contents.

## v0.7.0 reference

12 cycles, 10,000 files, approximately 36.9 seconds. All viewport checks and navigation cycles passed. Seven processes were sampled.

| Metric | Result |
|---|---:|
| Navigation median | 123 ms |
| Navigation p95 | 235 ms |
| Baseline private bytes (all sampled processes) | 276.8 MiB |
| Peak sampled private bytes | 320.7 MiB |
| Final private bytes | 267.8 MiB |
| Final app-process private bytes | 9.08 MiB |
| Peak sampled JS heap | 14.86 MiB |
| Final JS heap | 3.67 MiB |
| Final CPU sample | 0% of one logical core |

The private memory and JavaScript heap decreased after the idle period. This short workload cannot establish the absence of memory leaks. Longer sessions, images, slow disks, network folders, different file types, concurrent file operations and other machines remain untested.

## v0.8.0 comparison

Same 10,000-file workload, 12 cycles, 34.3 seconds. All viewport checks and navigation cycles passed. Seven processes sampled.

| Metric | v0.7.0 | v0.8.0 |
|---|---:|---:|
| Navigation median | 123 ms | 115 ms |
| Navigation p95 | 235 ms | 327 ms |
| Baseline private bytes | 276.8 MiB | 270.1 MiB |
| Peak sampled private bytes | 320.7 MiB | 325.9 MiB |
| Final private bytes | 267.8 MiB | 260.2 MiB |
| Final app-process private bytes | 9.08 MiB | 9.27 MiB |
| Peak sampled JS heap | 14.86 MiB | 14.88 MiB |
| Final JS heap | 3.67 MiB | 3.65 MiB |
| Final CPU sample (one core) | 0% | 0.26% |

The median was lower and final total private bytes were lower in this run, but p95 and sampled peak private bytes increased. A single short run per build does not establish a general speed improvement or exclude memory leaks. Raw JSON reports are in the ignored target directory.
