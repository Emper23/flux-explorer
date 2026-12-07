param(
    [Parameter(Mandatory=$true)][string]$ReleaseDir,
    [string]$SevenZip = 'C:\Program Files\7-Zip\7z.exe'
)
$ErrorActionPreference='Stop'
$release=(Resolve-Path -LiteralPath $ReleaseDir).Path
$exe=Join-Path $release 'FluxExplorer.exe'
$installers=@(Get-ChildItem -LiteralPath (Join-Path $release 'bundle\nsis') -Filter '*_x64-setup.exe' -File)
if(!(Test-Path -LiteralPath $exe -PathType Leaf) -or $installers.Count -ne 1){throw 'Expected one x64 installer and FluxExplorer.exe'}
if(!(Test-Path -LiteralPath $SevenZip -PathType Leaf)){throw '7-Zip executable unavailable'}
$setup=$installers[0].FullName
$temp=Join-Path ([IO.Path]::GetTempPath()) ('FluxInstallerVerify-'+[Guid]::NewGuid().ToString('N'))
$null=New-Item -ItemType Directory -Path $temp
try{
    & $SevenZip t $setup
    if($LASTEXITCODE -ne 0){throw "Archive integrity test failed: $LASTEXITCODE"}
    & $SevenZip e $setup 'FluxExplorer.exe' "-o$temp" -y
    if($LASTEXITCODE -ne 0){throw "Payload extraction failed: $LASTEXITCODE"}
    $payload=Join-Path $temp 'FluxExplorer.exe'
    if(!(Test-Path -LiteralPath $payload -PathType Leaf)){throw 'Missing installed executable payload'}
    $expected=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    $actual=(Get-FileHash -LiteralPath $payload -Algorithm SHA256).Hash
    if($actual -ne $expected){
        # Tauri 2.11.0 bundler's bundle.rs patches exactly this marker for NSIS.
        # Compare the entire payload after modeling only that documented change.
        $encoding=[Text.Encoding]::GetEncoding(28591)
        $source=[IO.File]::ReadAllBytes($exe)
        $installed=[IO.File]::ReadAllBytes($payload)
        $from='__TAURI_BUNDLE_TYPE_VAR_UNK'
        $to='__TAURI_BUNDLE_TYPE_VAR_NSS'
        $s=$encoding.GetString($source)
        $t=$encoding.GetString($installed)
        $i=$s.IndexOf($from,[StringComparison]::Ordinal)
        if($source.Length -ne $installed.Length -or $i -lt 0 -or $s.IndexOf($from,$i+1,[StringComparison]::Ordinal) -ge 0 -or $t.Substring($i,$to.Length) -cne $to){
            throw 'Installer payload differs beyond the expected Tauri bundle marker'
        }
        $replacement=[Text.Encoding]::ASCII.GetBytes($to)
        [Array]::Copy($replacement,0,$source,$i,$replacement.Length)
        $sha=[Security.Cryptography.SHA256]::Create()
        try{$normalized=([BitConverter]::ToString($sha.ComputeHash($source))).Replace('-','')}finally{$sha.Dispose()}
        if($normalized -ne $actual){throw 'Unexpected executable changes after bundle marker normalization'}
        Write-Output 'PASS installer payload differs only by the verified Tauri UNK -> NSS marker'
    }else{Write-Output 'PASS installer payload exactly matches standalone executable'}
    Write-Output "PASS NSIS archive integrity; installer payload SHA-256: $actual"
    Get-Item -LiteralPath $exe,$setup | Select-Object Name,Length
    Write-Output 'Extraction only. Install, upgrade, and uninstall behavior are not tested.'
}finally{
    Remove-Item -LiteralPath $temp -Recurse -Force
}
