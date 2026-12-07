param([string]$InventoryPath, [switch]$FetchUpstream, [string]$OutputDirectory, [switch]$NoUpdateInventory)
$ErrorActionPreference='Stop'
$project=Split-Path $PSScriptRoot -Parent
$target=Join-Path $project 'src-tauri\target'
if(!$InventoryPath){$InventoryPath=Join-Path $target 'windows-dependencies-unique.txt'}
if(!(Test-Path -LiteralPath $InventoryPath)){throw 'Generate the locked Windows cargo tree first; see CONTRIBUTING.md.'}
$roots=Get-ChildItem "$env:USERPROFILE\.cargo\registry\src" -Directory
$out=if($OutputDirectory){$OutputDirectory}else{Join-Path $target ('third-party-notices-'+[Guid]::NewGuid().ToString('N'))}
if(Test-Path -LiteralPath $out){throw 'Notice output directory already exists'}
$null=New-Item -ItemType Directory -Path $out
$lines=@('# Third-party dependency inventory','','This inventory is generated from the locked Windows x64 normal dependency graph. It includes proc macros and may include build-time tooling. It is not a legal-compliance certification. Flux Explorer source is MIT licensed; dependencies retain their own licenses.','','The exact crate sources are linked below. For MPL-2.0 covered files, obtain the corresponding source from those exact crate packages. Upstream license obligations and any separate installer components must be reviewed before distributing binaries.','','| Crate | Declared license | Collected notice files |','|---|---|---|')
# Exact upstream revisions from the cached crate's .cargo_vcs_info.json.
$upstream=@{
 'alloc-stdlib-0.3.0' = @{ url='https://raw.githubusercontent.com/dropbox/rust-alloc-no-stdlib/0a81fd6928ea3b33c8cd484aa4575d50ffb98012/LICENSE'; check='Redistribution and use'; label='LICENSE-upstream.txt' }
 'selectors-0.41.0' = @{ url='https://www.mozilla.org/MPL/2.0/index.txt'; check='Mozilla Public License'; label='LICENSE-MPL-2.0.txt' }
 'webview2-com-0.39.1' = @{ url='https://raw.githubusercontent.com/wravery/webview2-rs/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE'; check='MIT License'; label='LICENSE-upstream.txt' }
 'webview2-com-macros-0.8.1' = @{ url='https://raw.githubusercontent.com/wravery/webview2-rs/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE'; check='MIT License'; label='LICENSE-upstream.txt' }
 'webview2-com-sys-0.39.1' = @{ url='https://raw.githubusercontent.com/wravery/webview2-rs/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE'; check='MIT License'; label='LICENSE-upstream.txt' }
}
$missing=@()
$count=0
foreach($line in Get-Content -LiteralPath $InventoryPath){
    if($line -match '^tidy-vault v'){continue}
    if($line -notmatch '^([A-Za-z0-9_-]+) v([A-Za-z0-9.+_-]+)(?: \(proc-macro\))? \| (.+)$'){throw "Unrecognized inventory row"}
    $name=$Matches[1];$ver=$Matches[2];$license=$Matches[3]
    $dir=$roots | ForEach-Object {Join-Path $_.FullName "$name-$ver"} | Where-Object {Test-Path -LiteralPath $_ -PathType Container} | Select-Object -First 1
    $files=@()
    if($dir){$files=@(Get-ChildItem -LiteralPath $dir -File | Where-Object {$_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|COPYRIGHT)([._-]|$)'})}
    if($files.Count){
        $dest=Join-Path $out "$name-$ver"
        $null=New-Item -ItemType Directory -Path $dest
        foreach($file in $files){Copy-Item -LiteralPath $file.FullName -Destination $dest}
        $notice=($files.Name -join ', ')
    }elseif($FetchUpstream -and $upstream.ContainsKey("$name-$ver")){
        $entry=$upstream["$name-$ver"]
        try {
            $response=Invoke-WebRequest -UseBasicParsing -Uri $entry.url -TimeoutSec 20
            $content=[string]$response.Content
            if($response.StatusCode -ne 200 -or $content.Length -lt 500 -or $content.Length -gt 100000 -or !$content.Contains($entry.check)){throw 'Unexpected license response'}
            $dest=Join-Path $out "$name-$ver"
            $null=New-Item -ItemType Directory -Path $dest
            [IO.File]::WriteAllText((Join-Path $dest $entry.label),$content,[Text.UTF8Encoding]::new($false))
            @("Source: "+$entry.url,"Crate: https://crates.io/crates/$name/$ver","Retrieved UTC: "+[DateTime]::UtcNow.ToString('o')) | Set-Content -LiteralPath (Join-Path $dest 'SOURCE.txt') -Encoding UTF8
            if($name -eq 'selectors'){
                Add-Content -LiteralPath (Join-Path $dest 'SOURCE.txt') -Value 'The cached crate has MPL-2.0 source headers and no standalone license file. This is the official Mozilla license text, not an upstream repository-specific copyright file. Corresponding source: https://github.com/servo/stylo/tree/34d25f741765a0bdb894f8271852e633299352d8/selectors'
            }
            $notice="$($entry.label) (upstream; SOURCE.txt)"
        }catch{
            Write-Warning "Unable to retrieve notice for $name $ver : $($_.Exception.Message)"
            $notice='Review upstream source'
            $missing+= "$name $ver"
        }
    }else{
        $notice='Review upstream source'
        $missing+= "$name $ver"
    }
    $lines+= "| [$name $ver](https://crates.io/crates/$name/$ver) | $license | $notice |"
    $count++
}
$lines+= @('','## Outstanding review','','Missing top-level license/notice files are flagged above. Inspect source headers and upstream notices as needed. This inventory does not resolve all redistribution obligations, prove which dependencies are linked into the executable, or cover every installer component.')
$lines | Set-Content -LiteralPath (Join-Path $out 'THIRD_PARTY_NOTICES.md') -Encoding UTF8
if(!$NoUpdateInventory){Copy-Item -LiteralPath (Join-Path $out 'THIRD_PARTY_NOTICES.md') -Destination (Join-Path $project 'THIRD_PARTY_NOTICES.md') -Force}
Write-Output "Dependencies: $count; top-level notices missing: $($missing.Count)"
$missing
Write-Output "Notice bundle: $out"
if($missing.Count){exit 2}
