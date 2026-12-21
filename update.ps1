#Requires -Version 5.1
<#
.SYNOPSIS
    Update Orbem for Windows from the latest stable GitHub release.
.EXAMPLE
    .\update.ps1 -Check
.EXAMPLE
    .\update.ps1 -Path 'D:\Apps\Orbem\orbem.exe'
#>
[CmdletBinding()]
param(
    [switch]$Check,
    [string]$Path
)

$ErrorActionPreference = 'Stop'
function Get-OrbemHash([string]$File) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $stream = [IO.File]::OpenRead($File)
        try { return [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose() }
    } finally { $sha.Dispose() }
}

$repo = 'XbinaryzeroX/orbem'
$gh = (Get-Command gh.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
if (-not $gh) { throw 'Install GitHub CLI, then run gh auth login with access to XbinaryzeroX/orbem.' }

if (-not $Path) {
    $Path = Join-Path $PSScriptRoot 'orbem.exe'
    if (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'app\src-tauri\Cargo.toml') -PathType Leaf) {
        $Path = Join-Path $PSScriptRoot 'app\src-tauri\target\release\orbem.exe'
    }
}
$target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
if ([IO.Path]::GetFileName($target) -notmatch '^orbem(-v\d+\.\d+\.\d+-windows-x64)?\.exe$') {
    throw 'Choose orbem.exe or an Orbem Windows release executable with -Path.'
}
$installed = Test-Path -LiteralPath $target
if ($installed) {
    $current = Get-Item -LiteralPath $target
    if ($current.VersionInfo.ProductName -ne 'Orbem' -or ($current.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Refusing to replace an unrecognized file or link at $target"
    }
}

Write-Host "Checking $repo for updates..."
$metadata = & $gh api --hostname github.com "repos/$repo/releases/latest"
if ($LASTEXITCODE -ne 0) { throw 'Could not read the private release. Check gh auth status and repository access.' }
$release = $metadata | ConvertFrom-Json
$tag = $release.tag_name
if ($tag -cnotmatch '^v\d+\.\d+\.\d+$') { throw 'Unexpected release version.' }
$assetName = "orbem-$tag-windows-x64.exe"
$assets = @($release.assets | Where-Object { $_.name -ceq $assetName })
if ($assets.Count -ne 1 -or $assets[0].digest -notmatch '^sha256:([a-f0-9]{64})$') {
    throw "Missing executable or SHA-256 digest for $tag. Try again when the release is complete."
}
$expected = $Matches[1]
if ($installed) {
    if ((Get-OrbemHash $target) -eq $expected) {
        Write-Host "Orbem $tag is up to date at $target"
        return
    }
    if ([version]$current.VersionInfo.ProductVersion -gt [version]$tag.Substring(1)) {
        Write-Host "Installed Orbem $($current.VersionInfo.ProductVersion) is newer than $tag. Leaving it in place."
        return
    }
}
Write-Host "Orbem $tag is available for $target"
if ($Check) { return }
if (Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($target)) -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $target }) {
    throw 'Close Orbem and run the update again.'
}

# Stage on the same volume so replacement and backup happen in one operation.
$folder = [IO.Path]::GetDirectoryName($target)
[void][IO.Directory]::CreateDirectory($folder)
$download = Join-Path $folder ("orbem-" + [guid]::NewGuid() + ".exe")
try {
    & $gh release download $tag --repo "github.com/$repo" --pattern $assetName --output $download
    if ($LASTEXITCODE -ne 0) { throw "Download failed for $assetName." }
    if ((Get-OrbemHash $download) -ne $expected) {
        throw 'Download failed SHA-256 verification. Update cancelled.'
    }
    $info = (Get-Item -LiteralPath $download).VersionInfo
    if ($info.ProductName -ne 'Orbem' -or "v$($info.ProductVersion)" -ne $tag) {
        throw 'The downloaded executable does not match the Orbem release version.'
    }
    if ($installed) {
        $backup = "$target.bak"
        [IO.File]::Replace($download, $target, $backup)
        Write-Host "Previous executable saved to $backup"
    } else {
        [IO.File]::Move($download, $target)
    }
    Write-Host "Installed Orbem $tag at $target"
} finally {
    if (Test-Path -LiteralPath $download) { Remove-Item -LiteralPath $download -Force }
}
