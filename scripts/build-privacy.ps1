# Shared by the distribution build and the ZIP gate. Never serialize the source roots.
function Get-PrivacyRoots([string]$Repo) {
    if (!$env:USERPROFILE) { throw 'Build privacy: USERPROFILE is required' }
    $roots = [ordered]@{
        profile = $env:USERPROFILE
        cargo   = $env:CARGO_HOME ?? (Join-Path $env:USERPROFILE '.cargo')
        rustup  = $env:RUSTUP_HOME ?? (Join-Path $env:USERPROFILE '.rustup')
        source  = $Repo
        output  = Join-Path $Repo 'target/editions'
    }
    foreach ($key in @($roots.Keys)) {
        $value = $roots[$key]
        if (!$value -or $value.Contains([char]31)) { throw "Build privacy: invalid $key root" }
        $path = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($value,$Repo))
        if ($path -eq [IO.Path]::GetPathRoot($path)) { throw "Build privacy: $key cannot be a drive root" }
        $roots[$key] = $path
    }
    return $roots
}

function Get-RemapFlags($Roots) {
    # rustc uses the last matching prefix. Put nested directories last.
    foreach ($key in ($Roots.Keys | Sort-Object { $Roots[$_].Length }, { $_ })) {
        "--remap-path-prefix=$($Roots[$key])=/chainhub-build/$key"
    }
}

function ConvertTo-PrivacyMatchText([string]$Text) {
    # Comparison only: collapse separator runs, including the leading UNC pair.
    return $Text.Replace('\','/') -creplace '/{2,}', '/'
}

function Test-PrivatePaths([string]$File, $Roots, [string]$ExpectedSHA256) {
    # Hash and inspect the same bytes. Binary strings can start at either UTF-16 alignment.
    try {
        $bytes = [IO.File]::ReadAllBytes($File)
        $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
        $patterns = foreach ($path in $Roots.Values) { ConvertTo-PrivacyMatchText $path }
        foreach ($offset in -1,0,1) {
            if ($offset -ge $bytes.Length) { continue }
            $text = if ($offset -lt 0) { [Text.Encoding]::UTF8.GetString($bytes) }
                    else { [Text.Encoding]::Unicode.GetString($bytes,$offset,$bytes.Length-$offset) }
            $text = ConvertTo-PrivacyMatchText $text
            # Also recognize Windows profile paths from a different build account.
            $found = $text -match '[a-z]:/Users/[^/\\\x00]+/'
            foreach ($pattern in $patterns) {
                if ($text.Contains($pattern,[StringComparison]::OrdinalIgnoreCase)) { $found = $true; break }
            }
            if ($found) { break }
        }
    } catch {
        throw "Build privacy: inspection failed for $([IO.Path]::GetFileName($File))"
    }
    if ($found) { throw "Build privacy: local path detected in $([IO.Path]::GetFileName($File))" }
    if ($hash -cne $ExpectedSHA256) { throw 'Build privacy: inspected hash mismatch' }
    return [ordered]@{ sha256=$hash; hits=0; checkedUtc=[datetime]::UtcNow.ToString('o') }
}

function Assert-PrivacyRecord($Build, [string]$CheckerHash) {
    if (!$Build.PSObject.Properties['privacy']) { throw 'Build privacy: missing record; rebuild both editions' }
    $p = $Build.privacy
    $time = [datetimeoffset]::MinValue
    if ($p.policy -isnot [string] -or $p.policy -cne 'chainhub-paths-v1' -or
        $p.method -isnot [string] -or $p.method -cne 'rustc --remap-path-prefix' -or
        $p.checkerSHA256 -isnot [string] -or $p.checkerSHA256 -cne $CheckerHash -or
        $p.verified -isnot [bool] -or !$p.verified -or
        $p.scan.hits -isnot [long] -or $p.scan.hits -ne 0 -or
        $p.scan.sha256 -isnot [string] -or $p.scan.sha256 -cne $Build.sha256 -or
        ![datetimeoffset]::TryParse($p.scan.checkedUtc,[ref]$time)) {
        throw 'Build privacy: invalid verification record'
    }
}
