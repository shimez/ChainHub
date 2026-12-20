#requires -Version 7.2
# Run from a clean checkout. Only a completed pair has a builds.json ledger.
# Distribution requires the Microsoft Visual C++ v14 Redistributable (x64).
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$checker = Join-Path $PSScriptRoot 'build-privacy.ps1'
$checkerHash = (Get-FileHash -LiteralPath $checker).Hash
. $checker

function GitText([string[]]$Arguments) {
    $lines = & git --no-optional-locks @Arguments
    if ($LASTEXITCODE) { throw "Git provenance unavailable: $Arguments" }
    return ($lines -join "`n")
}

function CleanHead {
    if ((GitText @('rev-parse','--show-prefix')) -ne '') { throw 'Not the repository root' }
    $id = GitText @('rev-parse','--verify','HEAD')
    if ($id -cnotmatch '^[a-f0-9]{40}([a-f0-9]{24})?$') { throw 'Unknown HEAD' }
    if (GitText @('status','--porcelain=v1','--untracked-files=all')) { throw 'Dirty checkout' }
    return $id
}

function CheckImage($File, $Edition, $Version, $Head, $Dumpbin, $Log) {
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($File)
    $description = "ChainHub $Edition Edition $($Head.Substring(0,12))"
    if ($info.ProductName -cne 'ChainHub' -or $info.FileDescription -cne $description -or
        $info.Comments -cne $Head -or $info.FileVersion -cne $Version -or $info.ProductVersion -cne $Version) {
        throw "Unexpected image identity: $File"
    }
    $imports = & $Dumpbin /nologo /headers /imports $File
    if ($LASTEXITCODE) { throw 'PE inspection failed' }
    $imports | Set-Content $Log
    $pe = $imports -join "`n"
    if ($pe -notmatch '(?im)^\s*8664\s' -or $pe -notmatch '(?im)^\s*kernel32\.dll\s*$' -or
        ($pe -match '\bQueryInterruptTime\b') -ne ($Edition -eq 'Trial') -or
        $pe -notmatch '(?im)^\s*VCRUNTIME140\.dll\s*$' -or
        $pe -match '(?im)^\s*(?!VCRUNTIME140\.dll\s*$)(vcruntime|msvcp|concrt|vcomp|msvcr\d|ucrtbased)[\w.-]*\.dll\s*$') {
        throw "Unexpected machine, Edition or CRT imports: $File"
    }
}

function Tool($File) {
    $f = Get-Item -LiteralPath $File
    return @{ name=$f.Name; version=$f.VersionInfo.FileVersion; sha256=(Get-FileHash $f.FullName).Hash }
}

Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    $head = CleanHead
    $target = 'x86_64-pc-windows-msvc'
    $crt = 'dynamic'
    $flag = '-crt-static'
    $roots = Get-PrivacyRoots $PWD.Path
    $rustflags = @("-Ctarget-feature=$flag") + @(Get-RemapFlags $roots)
    $meta = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -or $meta.packages.Count -ne 1) { throw 'Cannot identify product version' }
    $version = $meta.packages[0].version
    $lock = (Get-FileHash Cargo.lock).Hash
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -format json | ConvertFrom-Json
    if ($LASTEXITCODE -or !$vs) { throw 'MSVC x64 tools required' }
    $vc = $vs[0].installationPath + '\VC'
    $tools = (Get-Content "$vc\Auxiliary\Build\Microsoft.VCToolsVersion.default.txt" -Raw).Trim()
    $msvc = "$vc\Tools\MSVC\$tools"
    $bin = "$msvc\bin\Hostx64\x64"
    $kits = "${env:ProgramFiles(x86)}\Windows Kits\10"
    $sdk = Get-ChildItem "$kits\Lib" -Directory | Where-Object {
        (Test-Path "$kits\bin\$($_.Name)\x64\rc.exe") -and
        (Test-Path "$_\ucrt\x64\libucrt.lib") -and (Test-Path "$_\um\x64\kernel32.lib")
    } | Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1 -ExpandProperty Name
    if (!$sdk) { throw 'Windows SDK x64 required' }
    $rc = "$kits\bin\$sdk\x64\rc.exe"
    $rust = rustc -Vv
    if ($LASTEXITCODE) { throw 'rustc unavailable' }
    $cargo = cargo -V
    if ($LASTEXITCODE) { throw 'cargo unavailable' }
    $root = Join-Path $PWD "target/editions/distribution-$crt-$([guid]::NewGuid())"
    $null = New-Item -ItemType Directory $root
    Write-Host "Build root: $root"
    $records = foreach ($edition in 'Full','Trial') {
        if ((CleanHead) -cne $head) { throw 'HEAD changed' }
        $dir = Join-Path $root $edition
        $null = New-Item -ItemType Directory $dir
        $opts = @('rustc','--bin','chainhub','--locked','--release','--target',$target,'--target-dir',$dir,'-vv')
        $features = @()
        if ($edition -eq 'Trial') {
            $features = @('trial')
            $opts += @('--features','trial')
        }
        $opts += @('--','-C',"link-arg=/LINKREPROFULLPATHRSP:$dir\link.rsp",'-C',"link-arg=/MAP:$dir\link.map")
        # Explicit --target keeps target flags off host build scripts and proc macros.
        $start = [Diagnostics.ProcessStartInfo]::new('cargo')
        $start.WorkingDirectory = $PWD.Path
        $start.UseShellExecute = $false
        $start.RedirectStandardError = $true
        foreach ($arg in $opts) { $start.ArgumentList.Add($arg) }
        foreach ($key in 'RUSTFLAGS','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','LINK','_LINK_') {
            $null = $start.Environment.Remove($key)
        }
        $start.Environment['CARGO_ENCODED_RUSTFLAGS'] = $rustflags -join [char]31
        $start.Environment['CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER'] = "$bin\link.exe"
        $start.Environment['CHAINHUB_RC'] = $rc
        $start.Environment['LIB'] = "$msvc\lib\x64;$kits\Lib\$sdk\ucrt\x64;$kits\Lib\$sdk\um\x64"
        $start.Environment['PATH'] = "$bin;$kits\bin\$sdk\x64;$env:PATH"
        $utc = [datetime]::UtcNow
        $process = [Diagnostics.Process]::Start($start)
        $log = "$dir\cargo.log"
        $process.StandardError.ReadToEnd() | Set-Content $log
        $process.WaitForExit()
        if ($process.ExitCode) { throw "Build failed: $log" }
        if ((CleanHead) -cne $head -or (Get-FileHash Cargo.lock).Hash -ne $lock) { throw 'Source changed' }
        $exe = Get-Item "$dir\$target\release\chainhub.exe"
        CheckImage $exe.FullName $edition $version $head "$bin\dumpbin.exe" "$dir\pe.txt"
        # Both edition roots carry the same notices and complete license tree.
        if ((Get-FileHash licenses/Lucide-LICENSE.txt).Hash -ne '3C57143F22DAC950EFEBF84002E360BBA5458C7B90FE583B0667AAAEF1A7256E') {
            throw 'Lucide license differs from the approved original'
        }
        Copy-Item LICENSE,THIRD-PARTY-NOTICES.md,licenses -Destination $dir -Recurse
        foreach ($file in 'THIRD-PARTY-NOTICES.md','licenses/Lucide-LICENSE.txt') {
            if ((Get-FileHash "$dir/$file").Hash -ne (Get-FileHash $file).Hash) {
                throw "License mismatch: $file"
            }
        }
        $fingerprints = @(Get-ChildItem "$dir\$target\release\.fingerprint\chainhub-*\bin-chainhub.json")
        if ($fingerprints.Count -ne 1) { throw 'Ambiguous feature provenance' }
        $fingerprint = Get-Content $fingerprints[0] -Raw | ConvertFrom-Json
        $actual = $fingerprint.features
        if ($actual -cne (ConvertTo-Json -InputObject $features -Compress)) { throw 'Feature mismatch' }
        if (($fingerprint.rustflags -join [char]31) -cne ($rustflags -join [char]31)) {
            throw 'Build privacy: target rustflags mismatch'
        }
        $imageHash = (Get-FileHash $exe.FullName).Hash
        $scan = Test-PrivatePaths $exe.FullName $roots $imageHash
        [ordered]@{
            head=$head; short=$head.Substring(0,12); version=$version; edition=$edition
            target=$target; features=$features; crt=$crt; targetFeature=$flag
            arguments=@($opts | ForEach-Object { $_.Replace($dir,'<edition-output>') })
            privacy=[ordered]@{
                policy='chainhub-paths-v1'; method='rustc --remap-path-prefix'; verified=$true
                checkerSHA256=$checkerHash; scan=$scan
            }
            purpose='distribution-candidate'; runtime='Microsoft Visual C++ v14 Redistributable (x64)'
            runtimeBundled=$false; runtimeImport='VCRUNTIME140.dll'
            rustc=$rust; cargo=$cargo; visualStudio=$vs[0].installationVersion; product=$vs[0].productId
            tools=$tools; sdk=$sdk; linker=Tool "$bin\link.exe"; compiler=Tool "$bin\cl.exe"; rc=Tool $rc
            lockSHA256=$lock; scriptSHA256=(Get-FileHash $PSCommandPath).Hash
            resourceScriptSHA256=(Get-FileHash build.rs).Hash
            startedUtc=$utc; finishedUtc=[datetime]::UtcNow; bytes=$exe.Length
            sha256=$imageHash; linkInputsSHA256=(Get-FileHash "$dir\link.rsp").Hash
            mapSHA256=(Get-FileHash "$dir\link.map").Hash; peSHA256=(Get-FileHash "$dir\pe.txt").Hash
        }
    }
    foreach ($record in $records) {
        $image = "$root\$($record.edition)\$target\release\chainhub.exe"
        if ((Get-FileHash $image).Hash -ne $record.sha256) { throw 'Image changed during build' }
    }
    if ((CleanHead) -cne $head) { throw 'HEAD changed' }
    if ((Get-FileHash -LiteralPath $checker).Hash -cne $checkerHash) { throw 'Build privacy: checker changed' }
    $records | ConvertTo-Json -Depth 5 | Set-Content "$root\builds.json"
} finally {
    Pop-Location
}
