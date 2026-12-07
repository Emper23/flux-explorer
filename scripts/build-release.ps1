param([string]$SevenZip = 'C:\Program Files\7-Zip\7z.exe')
$ErrorActionPreference='Stop'
$project=Split-Path $PSScriptRoot -Parent
$rust=Join-Path $project 'src-tauri'
$target=Join-Path $rust 'target'
$config=Get-Content (Join-Path $rust 'tauri.conf.json') -Raw | ConvertFrom-Json
$version=[string]$config.version
if($version -notmatch '^\d+\.\d+\.\d+$'){throw 'Unsupported release version'}
$stage=Join-Path $target "flux-$version"
$release=Join-Path $stage 'release'
if(Test-Path -LiteralPath $stage){throw "Release stage exists; preserve it and choose a fresh version or manually move the stage: $stage"}
if(!(Test-Path -LiteralPath $SevenZip -PathType Leaf)){throw '7-Zip is required'}
$env:Path="$env:USERPROFILE\.cargo\bin;$env:Path"
function Check-Native([string]$label){if($LASTEXITCODE -ne 0){throw "$label failed ($LASTEXITCODE)"}}
$oldTarget=$env:CARGO_TARGET_DIR
Push-Location $project
try {
    node --check ui/app.js; Check-Native 'JavaScript syntax'
    node tests/ui-regression.cjs; Check-Native 'UI regressions'
    node tests/performance.cjs; Check-Native 'Virtual rendering'
    Set-Location $rust
    $env:CARGO_TARGET_DIR=$target
    cargo test --locked --lib -j 2; Check-Native 'Rust tests'
    $auditTool=Join-Path $target 'audit-tools\bin\cargo-audit.exe'
    if(!(Test-Path -LiteralPath $auditTool)){ $auditTool=(Get-Command cargo-audit.exe -ErrorAction Stop).Source }
    $auditText=(& $auditTool audit --json | Out-String)
    Check-Native 'RustSec audit'
    $audit=$auditText | ConvertFrom-Json
    if($audit.vulnerabilities.found -ne $false){throw 'Known vulnerability found'}
    cargo build --release --locked -j 2; Check-Native 'Release compilation'
    $null=New-Item -ItemType Directory -Path $release
    $exe=Join-Path $release 'FluxExplorer.exe'
    Copy-Item -LiteralPath (Join-Path $target 'release\tidy-vault.exe') -Destination $exe
    $env:CARGO_TARGET_DIR=$stage
    cargo tauri bundle --bundles nsis --ci; Check-Native 'NSIS packaging'
    $setup=Join-Path $release "bundle\nsis\Flux Explorer_$($version)_x64-setup.exe"
    & (Join-Path $PSScriptRoot 'verify-installer.ps1') -ReleaseDir $release -SevenZip $SevenZip
    $inventory=Join-Path $stage 'windows-dependencies.txt'
    $graph=@(cargo tree --locked --offline --target x86_64-pc-windows-msvc --edges normal --prefix none --format '{p} | {l}' --no-dedupe)
    Check-Native 'Dependency graph'
    $graph | Sort-Object -Unique | Set-Content -LiteralPath $inventory -Encoding UTF8
    $notices=Join-Path $stage 'notices'
    & (Join-Path $PSScriptRoot 'collect-notices.ps1') -InventoryPath $inventory -OutputDirectory $notices -FetchUpstream -NoUpdateInventory
    $zip=Join-Path $release 'Third-party-notices.zip'
    Add-Type -AssemblyName System.IO.Compression,System.IO.Compression.FileSystem
    $files=@(Get-ChildItem -LiteralPath $notices -File -Recurse)
    $archive=[IO.Compression.ZipFile]::Open($zip,[IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach($file in $files){
            $name=$file.FullName.Substring($notices.Length+1).Replace('\','/')
            $entry=$archive.CreateEntry($name,[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime=[DateTimeOffset]::new(1980,1,1,0,0,0,[TimeSpan]::Zero)
            $source=$file.OpenRead()
            try{$dest=$entry.Open();try{$source.CopyTo($dest)}finally{$dest.Dispose()}}finally{$source.Dispose()}
        }
    }finally{$archive.Dispose()}
    $archive=[IO.Compression.ZipFile]::OpenRead($zip)
    try{
        $expected=@(Get-Content $inventory | Where-Object {$_ -notmatch '^tidy-vault v'}).Count
        $dirs=@($archive.Entries | Where-Object {$_.FullName -match '/'} | ForEach-Object {($_.FullName -split '/')[0]} | Sort-Object -Unique)
        if($dirs.Count -ne $expected -or $archive.Entries.Count -ne $files.Count){throw 'Notice inventory mismatch'}
    }finally{$archive.Dispose()}
    & $SevenZip t $zip; Check-Native 'Notice archive'
    $license=Join-Path $release 'LICENSE.txt'
    Copy-Item -LiteralPath (Join-Path $project 'LICENSE') -Destination $license
    $auditFile=Join-Path $release 'RUSTSEC-AUDIT.json'
    $auditText | Set-Content -LiteralPath $auditFile -Encoding UTF8
    $manifest=Join-Path $release 'RELEASE-METADATA.json'
    $rustVersion=(& rustc --version | Out-String).Trim(); Check-Native 'Rust version'
    $cliVersion=(& cargo tauri --version | Out-String).Trim(); Check-Native 'Tauri CLI version'
    [ordered]@{version=$version;createdUtc=[DateTime]::UtcNow.ToString('o');target='x86_64-pc-windows-msvc';rust=$rustVersion;tauriCli=$cliVersion;cargoLockSha256=(Get-FileHash (Join-Path $rust 'Cargo.lock') -Algorithm SHA256).Hash;exeSignature=(Get-AuthenticodeSignature -LiteralPath $exe).Status.ToString();installerSignature=(Get-AuthenticodeSignature -LiteralPath $setup).Status.ToString();installerExecuted=$false;runtimeTested=$false;published=$false;noticeEntries=$expected} | ConvertTo-Json | Set-Content -LiteralPath $manifest -Encoding UTF8
    $items=@($exe,$setup,$zip,$license,$auditFile,$manifest)
    Get-FileHash -LiteralPath $items -Algorithm SHA256 | ForEach-Object {$_.Hash.ToLowerInvariant()+'  '+$_.Path.Substring($release.Length+1).Replace('\','/')} | Set-Content -LiteralPath (Join-Path $release 'SHA256SUMS.txt') -Encoding ASCII
    Write-Output "Build and package verification passed: $release"
    Write-Output 'No installation, signing, publication or shortcut change was performed.'
}finally{
    $env:CARGO_TARGET_DIR=$oldTarget
    Pop-Location
}
