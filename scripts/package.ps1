#requires -Version 7.2
# Run on Windows. Supply the approved hashes separately from the input copies.
# InputDirectory contains only Full/ and Trial/, each with the 18 delivery files.
# ApprovalCsv: Edition,Path,SHA256 (one row per file per edition).
# OutputDirectory must be new. Only a complete pair has packages.json.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$InputDirectory,
    [Parameter(Mandatory)][string]$BuildLedger,
    [Parameter(Mandatory)][string]$ApprovalCsv,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$LedgerSHA256,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ApprovalSHA256,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$Head,
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+(-rc\.\d+)?$')][string]$Version,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [switch]$VerificationOnly,
    [string]$CheckArchives
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$checker = Join-Path $PSScriptRoot 'build-privacy.ps1'
$checkerHash = (Get-FileHash -LiteralPath $checker).Hash
. $checker
$roots = Get-PrivacyRoots $repo
$editions = 'Full','Trial'
$files = @(
    'chainhub.exe','Quick-Start.md','Quick-Start.ja.md','LICENSE','THIRD-PARTY-NOTICES.md'
    'licenses/CC-BY-SA-4.0.txt','licenses/ChainPad.txt','licenses/Lucide-LICENSE.txt'
    'licenses/crates.md','licenses/crates.txt','licenses/source-credits.txt'
    'licenses/rust/Apache-2.0.txt','licenses/rust/BSD-2-Clause.txt','licenses/rust/COPYRIGHT-library.html'
    'licenses/rust/LLVM-exception.txt','licenses/rust/MIT.txt','licenses/rust/NCSA.txt','licenses/rust/Unicode-3.0.txt'
)

function Assert-Source {
    $current = git --no-optional-locks -C $repo rev-parse HEAD
    if ($LASTEXITCODE -or $current -cne $Head) { throw 'HEAD mismatch' }
    $status = git --no-optional-locks -C $repo status --porcelain=v1 -uall
    if ($LASTEXITCODE -or (!$VerificationOnly -and $status)) { throw 'Clean checkout required' }
    $manifest = Get-Content -LiteralPath "$repo/Cargo.toml" -Raw
    if ($manifest -cnotmatch '(?m)^version\s*=\s*"([^"]+)"' -or $Matches[1] -cne $Version) {
        throw 'Version mismatch'
    }
}

function Digest([string]$Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
}

function Assert-Tree([string]$Root, [string[]]$Allowed) {
    # Check directory entries before descending. Never follow directory links.
    $dirs = [Collections.Generic.Queue[string]]::new()
    $dirs.Enqueue($Root)
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    while ($dirs.Count) {
        $dir = Get-Item -LiteralPath $dirs.Dequeue() -Force
        if (!$dir.PSIsContainer -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Invalid input directory'
        }
        foreach ($item in $dir.EnumerateFileSystemInfos()) {
            $name = [IO.Path]::GetRelativePath($Root,$item.FullName).Replace('\','/')
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Link rejected: $name" }
            if ($item -is [IO.DirectoryInfo]) {
                if (!$Allowed.Where({$_.StartsWith("$name/",[StringComparison]::Ordinal)})) {
                    throw "Unexpected directory: $name"
                }
                $dirs.Enqueue($item.FullName)
            } elseif ([Array]::IndexOf($Allowed,$name) -lt 0 -or !$seen.Add($name)) {
                throw "Unexpected file: $name"
            }
        }
    }
    if (!$seen.SetEquals($Allowed)) { throw 'Missing input file' }
}

function Assert-Image($Build, [string]$Path, [string]$Edition) {
    Assert-PrivacyRecord $Build $checkerHash
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
    $short = $Head.Substring(0,12)
    if ($info.ProductName -cne 'ChainHub' -or $info.FileDescription -cne "ChainHub $Edition Edition $short" -or
        $info.Comments -cne $Head -or $info.FileVersion -cne $Version -or $info.ProductVersion -cne $Version) {
        throw "PE identity mismatch: $Edition"
    }
    if ($Build.head -cne $Head -or $Build.version -cne $Version -or $Build.edition -cne $Edition -or
        $Build.target -cne 'x86_64-pc-windows-msvc' -or $Build.purpose -cne 'distribution-candidate' -or
        $Build.crt -cne 'dynamic' -or $Build.targetFeature -cne '-crt-static' -or $Build.runtimeBundled -or
        $Build.runtimeImport -cne 'VCRUNTIME140.dll' -or $Build.features.Count -ne [int]($Edition -ceq 'Trial') -or
        ($Edition -ceq 'Trial' -and $Build.features[0] -cne 'trial') -or
        $Build.bytes -ne (Get-Item -LiteralPath $Path).Length -or $Build.sha256 -ne (Digest $Path) -or
        $Build.lockSHA256 -ne (Digest "$repo/Cargo.lock") -or $Build.scriptSHA256 -ne (Digest "$repo/scripts/build-editions.ps1") -or
        $Build.resourceScriptSHA256 -ne (Digest "$repo/build.rs")) { throw "Build mismatch: $Edition" }
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) { throw 'Expected AMD64 PE' }
        $reader.BaseStream.Position += 18
        if ($reader.ReadUInt16() -ne 0x20b) { throw 'Expected PE32+' }
    } finally { $reader.Dispose() }
}

function Expand-Checked([string]$Archive, [string]$Destination, $Expected) {
    $zip = [IO.Compression.ZipFile]::OpenRead($Archive)
    try {
        $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        foreach ($entry in $zip.Entries) {
            $name = $entry.FullName
            if (!$seen.Add($name)) { throw "Duplicate ZIP entry: $name" }
            # Exact ordinal membership rejects aliases, traversal, drives and directory entries.
            if ([Array]::IndexOf($files,$name) -lt 0) { throw "Invalid ZIP path: $name" }
            if ($entry.Length -ne $Expected[$name].bytes) { throw "ZIP size mismatch: $name" }
        }
        if ($seen.Count -ne $files.Count) { throw 'Missing ZIP entry' }
        $null = New-Item -ItemType Directory -Path $Destination
        foreach ($entry in $zip.Entries) {
            $path = Join-Path $Destination $entry.FullName
            $null = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$path,$false)
            if ((Digest $path) -ne $Expected[$entry.FullName].sha256) { throw "ZIP hash mismatch: $($entry.FullName)" }
            $null = Test-PrivatePaths $path $roots $Expected[$entry.FullName].sha256
        }
        Assert-Tree $Destination $files
    } finally { $zip.Dispose() }
}

Assert-Source
if ($CheckArchives -and !$VerificationOnly) { throw 'Archive recheck is for verification only' }
$inputRoot = (Get-Item -LiteralPath $InputDirectory).FullName
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (Test-Path -LiteralPath $output) { throw 'Output already exists' }
if ($output.StartsWith("$inputRoot\",[StringComparison]::OrdinalIgnoreCase)) { throw 'Output inside input' }
if ((Digest $BuildLedger) -ne $LedgerSHA256 -or (Digest $ApprovalCsv) -ne $ApprovalSHA256) { throw 'Ledger hash mismatch' }
$builds = Get-Content -Raw -LiteralPath $BuildLedger | ConvertFrom-Json
$approved = @(Import-Csv -LiteralPath $ApprovalCsv)
if ($builds.Count -ne 2 -or $approved.Count -ne 2*$files.Count) { throw 'Incomplete ledger' }
$paths = foreach ($ed in $editions) { foreach ($name in $files) { "$ed/$name" } }
Assert-Tree $inputRoot $paths
$inputs = @{}
foreach ($ed in $editions) {
    $build = @($builds | Where-Object edition -CEQ $ed)
    if ($build.Count -ne 1) { throw "Missing or duplicate Edition: $ed" }
    Assert-Image $build[0] "$inputRoot/$ed/chainhub.exe" $ed
    $expected = [ordered]@{}
    foreach ($name in $files) {
        $row = @($approved.Where({$_.Edition -ceq $ed -and $_.Path -ceq $name}))
        $path = "$inputRoot/$ed/$name"
        $hash = Digest $path
        if ($row.Count -ne 1 -or $row[0].SHA256 -ne $hash -or
            ($name -ceq 'chainhub.exe' -and $hash -ne $build[0].sha256)) { throw "Approval mismatch: $ed/$name" }
        if ($name -cne 'chainhub.exe') {
            $source = if ($name.StartsWith('Quick-Start')) { "distribution/$name" } else { $name }
            if ((Digest "$repo/$source") -ne $hash) { throw "Source mismatch: $source" }
        }
        $expected[$name] = @{bytes=(Get-Item -LiteralPath $path).Length; sha256=$hash}
    }
    $inputs[$ed] = $expected
}

# Publish the pair only after verification. A failure removes only our private staging area.
$temp = Join-Path (Split-Path $output -Parent) ("chainhub-stage-" + [guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $temp
try {
    $prefix = if ($VerificationOnly) { 'H3-TEST-' } else { '' }
    $records = foreach ($ed in $editions) {
        $file = "${prefix}ChainHub-$Version-$ed-win-x64.zip"
        $archive = Join-Path $temp $file
        if ($CheckArchives) {
            [IO.File]::Copy((Get-Item -LiteralPath (Join-Path $CheckArchives $file)).FullName,$archive,$false)
        } else {
            $zip = [IO.Compression.ZipFile]::Open($archive,[IO.Compression.ZipArchiveMode]::Create)
            try {
                foreach ($name in $files) {
                    $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,"$inputRoot/$ed/$name",$name)
                }
            } finally { $zip.Dispose() }
        }
        Expand-Checked $archive "$temp/$ed" $inputs[$ed]
        $build = $builds | Where-Object edition -CEQ $ed
        [ordered]@{
            edition=$ed; archive=$file; bytes=(Get-Item -LiteralPath $archive).Length; sha256=Digest $archive
            privacy=[ordered]@{
                policy='chainhub-paths-v1'; checkerSHA256=$checkerHash; verified=$true
                checkedUtc=[datetime]::UtcNow.ToString('o'); inspected=$files.Count; hits=0
            }
            files=$inputs[$ed]; build=$build | Select-Object target,features,crt,targetFeature,tools,sdk,visualStudio,rustc,cargo,lockSHA256,scriptSHA256,resourceScriptSHA256,linkInputsSHA256,mapSHA256,peSHA256,bytes,sha256
        }
    }
    Assert-Source
    if ((Digest $checker) -cne $checkerHash) { throw 'Build privacy: checker changed' }
    if ((Digest $BuildLedger) -ne $LedgerSHA256 -or (Digest $ApprovalCsv) -ne $ApprovalSHA256) { throw 'Ledger changed' }
    $record = [ordered]@{
        head=$Head; version=$Version; verificationOnly=[bool]$VerificationOnly; checkedExisting=[bool]$CheckArchives
        recordedUtc=[datetime]::UtcNow.ToString('o'); ledgerSHA256=$LedgerSHA256; approvalSHA256=$ApprovalSHA256
        packageScriptSHA256=Digest $PSCommandPath; packages=$records
    }
    $record | ConvertTo-Json -Depth 9 | Set-Content -LiteralPath "$temp/packages.json" -Encoding utf8NoBOM
    [IO.Directory]::Move($temp,$output)
} finally {
    if ([IO.Directory]::Exists($temp)) { [IO.Directory]::Delete($temp,$true) }
}
