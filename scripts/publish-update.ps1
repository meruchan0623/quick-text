#requires -Version 7.0
# Builds, signs and uploads the Windows x64 release (per-user MSI) to your update server
# (docs/auto-update.md, 「更新服务器」). Runs on the packaging PC only; no GitHub involved. The MSI is both the installer and the update package.
#
#   1. version from the manifests (scripts/version.mjs check), update notes from -Notes, -NotesFile or
#      release-notes\<version>.txt (plain text, 1-4000 characters)
#   2. build through scripts/build-windows.ps1 -Bundle msi -DependencySourcesZip <...>: the same gate as every
#      distributable build (generated third-party notices, verified dependency source archive), stable update
#      channel and QT_UPDATE_SERVERS, optional code signing (-CertificateThumbprint). -SkipBuild reuses the MSI already in
#      target\release\bundle\msi (which only that gated build produces).
#   3. `tauri signer sign --app-version` on the MSI, verified against src-tauri\update-keys\current.pub
#   4. multipart upload to POST <server>/client-updates/v1/publish (draft, or published with -Publish)
#
# Usage:
#   pwsh -NoProfile -File scripts/publish-update.ps1 `
#        -DependencySourcesZip <dir>\Quicktext-<version>-Source-deps.zip [-Publish] [-SkipBuild] [-DryRun] `
#        [-Notes <text> | -NotesFile <file>] [-CertificateThumbprint <thumbprint>]
#   -DryRun   build, sign and verify only; nothing is uploaded and no publish URL or key is needed
#
# Environment (never committed, never printed). Dot-sourced first from $env:QT_RELEASE_ENV, default
# %USERPROFILE%\.quicktext-release.env.ps1, when that file exists ($env:NAME = '...' lines):
#   QT_UPDATE_SERVERS   update servers compiled into the app: comma-separated https:// base URLs, production first,
#     then an optional test server (src-tauri/src/update.rs)
#   QT_PUBLISH_URL      base URL of the server the release is uploaded to
#   QT_PUBLISH_KEY      its publish key, sent as X-Client-Publish-Key
#   TAURI_SIGNING_PRIVATE_KEY (content) or TAURI_SIGNING_PRIVATE_KEY_PATH (file; default
#     %USERPROFILE%\.config\quicktext-signing\updater.key when it exists), TAURI_SIGNING_PRIVATE_KEY_PASSWORD
# Distribute the Source.zip / Source-deps.zip of this version alongside (docs/release-checklist.md).
param(
    [switch]$Publish,
    [switch]$DryRun,
    [switch]$SkipBuild,
    [string]$Notes = '',
    [string]$NotesFile = '',
    [string]$DependencySourcesZip = '',
    [string]$CertificateThumbprint = ''
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$product = 'quicktext'
$releaseEnv = if ($env:QT_RELEASE_ENV) { $env:QT_RELEASE_ENV } else { Join-Path $HOME '.quicktext-release.env.ps1' }
if (Test-Path -LiteralPath $releaseEnv -PathType Leaf) { . $releaseEnv }
if (-not $CertificateThumbprint -and $env:QT_WIN_CERT_THUMBPRINT) { $CertificateThumbprint = $env:QT_WIN_CERT_THUMBPRINT }

Push-Location $projectRoot
try {
    # 1. Version, notes and keys: everything checked before the long build.
    $check = & node scripts/version.mjs check
    if ($LASTEXITCODE -ne 0 -or "$check" -notmatch '^version (\S+) ') { throw 'version manifests disagree (node scripts/version.mjs check)' }
    $version = $Matches[1]
    if (-not $Notes) {
        if (-not $NotesFile) { $NotesFile = Join-Path 'release-notes' "$version.txt" }
        if (-not (Test-Path -LiteralPath $NotesFile -PathType Leaf)) { throw "no update notes: pass -Notes, -NotesFile or create $NotesFile" }
        $Notes = Get-Content -LiteralPath $NotesFile -Raw -Encoding UTF8
    }
    $Notes = $Notes.Trim()
    $length = [Globalization.StringInfo]::new($Notes).LengthInTextElements
    if ($length -lt 1 -or $length -gt 4000) { throw "update notes must be 1-4000 characters (got $length)" }
    if (-not $env:QT_UPDATE_SERVERS) { throw 'QT_UPDATE_SERVERS is not set: a release without update servers can never update' }
    $updateServers = @($env:QT_UPDATE_SERVERS -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
    if ($updateServers.Count -lt 1 -or $updateServers.Count -gt 2) { throw 'QT_UPDATE_SERVERS: one or two servers' }
    foreach ($s in $updateServers) { if ($s -notmatch '^https://[^?#@\s]+$') { throw "QT_UPDATE_SERVERS: not an https:// base URL: $s" } }
    if (-not $DryRun) {
        if ($env:QT_PUBLISH_URL -notmatch '^https://[^?#@\s]+$') { throw 'QT_PUBLISH_URL is not set (or not an https:// base URL)' }
        if (-not $env:QT_PUBLISH_KEY) { throw 'QT_PUBLISH_KEY is not set' }
        $base = $env:QT_PUBLISH_URL.TrimEnd('/')
    }
    if (-not $env:TAURI_SIGNING_PRIVATE_KEY -and -not $env:TAURI_SIGNING_PRIVATE_KEY_PATH) {
        $defaultKey = Join-Path $HOME '.config\quicktext-signing\updater.key'
        if (-not (Test-Path -LiteralPath $defaultKey -PathType Leaf)) {
            throw "set TAURI_SIGNING_PRIVATE_KEY or TAURI_SIGNING_PRIVATE_KEY_PATH (or put the key at $defaultKey)"
        }
        $env:TAURI_SIGNING_PRIVATE_KEY_PATH = $defaultKey
    }

    # 2. Build (gated, see scripts/build-windows.ps1).
    $built = Join-Path $projectRoot "target\release\bundle\msi\Quicktext_${version}_x64_zh-CN.msi"
    if (-not $SkipBuild) {
        if (-not $DependencySourcesZip) { throw '-DependencySourcesZip is required to build (scripts/package-dependency-sources.ps1); -SkipBuild reuses an MSI already built' }
        $buildArgs = @{ Bundle = 'msi'; DependencySourcesZip = $DependencySourcesZip }
        if ($CertificateThumbprint) { $buildArgs.CertificateThumbprint = $CertificateThumbprint }
        else { Write-Warning 'no -CertificateThumbprint: exe and MSI are not code-signed (SmartScreen warns on first install)' }
        # build-windows.ps1 keeps a QT_UPDATE_CHANNEL that is already set (e.g. a leftover `beta`); a published build
        # must read the stable feed, or it can never update again.
        $previousChannel = $env:QT_UPDATE_CHANNEL
        $env:QT_UPDATE_CHANNEL = 'stable'
        try {
            & (Join-Path $PSScriptRoot 'build-windows.ps1') @buildArgs
        } finally {
            if ($null -eq $previousChannel) { Remove-Item Env:\QT_UPDATE_CHANNEL -ErrorAction SilentlyContinue } else { $env:QT_UPDATE_CHANNEL = $previousChannel }
        }
    }
    if (-not (Test-Path -LiteralPath $built -PathType Leaf)) { throw "MSI not found: $built" }

    # 3. Sign the update package and verify it the way the client will.
    $out = Join-Path $projectRoot "target\update-publish\$version\windows"
    if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out -Recurse -Force }
    New-Item -ItemType Directory -Path $out | Out-Null
    $msi = Join-Path $out (Split-Path -Leaf $built)
    Copy-Item -LiteralPath $built -Destination $msi
    & npx.cmd tauri signer sign --app-version $version $msi | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'tauri signer sign failed' }
    & node scripts/update-manifest.mjs --version $version --pubkey src-tauri/update-keys/current.pub `
        --base-url https://example.invalid/check --out (Join-Path $out 'check.json') "windows-x86_64=$msi" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'the update signature does not verify against src-tauri/update-keys/current.pub' }
    Remove-Item -LiteralPath (Join-Path $out 'check.json')
    $signature = (Get-Content -LiteralPath "$msi.sig" -Raw).Trim()
    Write-Host "packaged and verified: $msi"
    if ($DryRun) { Write-Host 'dry run: nothing uploaded'; return }

    # 4. Upload.
    $form = @{
        product      = $product
        platform     = 'windows'
        version      = $version
        notes        = $Notes
        signature    = $signature
        updater_file = Get-Item -LiteralPath $msi
    }
    if ($Publish) { $form.publish = 'true' }
    $headers = @{ 'X-Client-Publish-Key' = $env:QT_PUBLISH_KEY }
    Write-Host "uploading $version to $base..."
    $response = Invoke-WebRequest -Method Post -Uri "$base/client-updates/v1/publish" -Headers $headers `
        -Form $form -SkipHttpErrorCheck -TimeoutSec 600
    if ($response.StatusCode -lt 200 -or $response.StatusCode -ge 300) {
        throw "upload FAILED (HTTP $($response.StatusCode)) $($response.Content)"
    }
    Write-Host "HTTP $($response.StatusCode) $($response.Content)"
    Write-Host ("done: $version " + $(if ($Publish) { 'published' } else { 'uploaded as draft (publish it in the admin page)' }))
} finally {
    Pop-Location
}
