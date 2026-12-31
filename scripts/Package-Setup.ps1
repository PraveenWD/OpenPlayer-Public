#requires -Version 7.4
# Build the installer from the same local ZIP used for portable distribution.
[CmdletBinding()]
param(
    [string]$Compiler = 'ISCC.exe',
    [string]$Directory = (Join-Path $PSScriptRoot '../dist'),
    [string]$Icon
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows) { throw 'Build the Windows installer on Windows.' }
$compilerPath = (Get-Command -Name $Compiler -CommandType Application -ErrorAction Stop).Source
$root = Split-Path -Parent $PSScriptRoot
$dist = (Resolve-Path -LiteralPath $Directory).Path
$base = 'OpenPlayer-Windows-x64'
$installer = "$base-Setup.exe"
if (!$Icon) {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $paths = @((Join-Path $target 'release/build/open-player-*/out/open.ico'),
               (Join-Path $target 'release/build/open-player/*/out/open.ico'))
    $Icon = Get-ChildItem -Path $paths -File -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (!$Icon) { throw 'Build the Windows player first or specify its open.ico with -Icon.' }
$iconPath = (Resolve-Path -LiteralPath $Icon).Path
$staging = Join-Path $dist ('.setup-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $staging
try {
    $zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $dist "$base.zip"))
    try {
        $expected = & (Join-Path $PSScriptRoot 'Windows-Payload.ps1')
        if (Compare-Object $expected @($zip.Entries.FullName) -CaseSensitive) {
            throw 'Unexpected portable archive contents.'
        }
        $null = New-Item -ItemType Directory -Path (Join-Path $staging 'licenses')
        foreach ($name in $expected) {
            [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry($name), (Join-Path $staging $name))
        }
    } finally { $zip.Dispose() }
    $metadata = (Get-Item -LiteralPath (Join-Path $staging "$base.exe")).VersionInfo
    $version = $metadata.ProductVersion
    if ($metadata.ProductName -cne 'Open Player' -or $metadata.OriginalFilename -cne "$base.exe" -or
        $version -notmatch '^\d+\.\d+\.\d+$') { throw 'Unexpected player version information.' }
    # ISCC uses its own slash-prefixed command-line syntax.  The GNU-style
    # switches accepted by older local wrappers are rejected by current Inno
    # Setup releases, which left the previously built installer in dist.
    $options = @('/Q',"/O$staging","/DPayload=$staging",
        "/DPlayerIcon=$iconPath","/DReleaseVersion=$version")
    & $compilerPath @options (Join-Path $PSScriptRoot 'OpenPlayer.iss')
    if ($LASTEXITCODE) { throw "Inno Setup failed ($LASTEXITCODE)." }
    $output = Get-Item -LiteralPath (Join-Path $staging $installer)
    # Inno reserves fixed-width space for its Windows version strings.
    if ($output.VersionInfo.ProductVersion.Trim() -cne $version -or
        $output.VersionInfo.OriginalFilename.Trim() -cne $installer) { throw 'Installer version mismatch.' }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $output.FullName).Hash.ToLowerInvariant()
    $checksum = Join-Path $staging "$installer.sha256"
    [IO.File]::WriteAllText($checksum, "$hash  $installer" + [char]10, [Text.UTF8Encoding]::new($false))
    foreach ($name in @($installer,"$installer.sha256")) {
        $dest = Join-Path $dist $name
        $prior = Get-Item -LiteralPath $dest -Force -ErrorAction SilentlyContinue
        if ($prior -and ($prior.LinkType -or $prior.PSIsContainer)) { throw "Unsafe output $name" }
        Copy-Item -LiteralPath (Join-Path $staging $name) -Destination $dest -Force
    }
    Write-Output "Built $installer ($version) SHA-256 $hash"
} finally {
    $temp = Get-Item -LiteralPath $staging -Force
    if (!$temp.LinkType -and $temp.Parent.FullName -eq $dist -and $temp.Name -match '^\.setup-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $temp.FullName -Recurse -Force
    }
}
