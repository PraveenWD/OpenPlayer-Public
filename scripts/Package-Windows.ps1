# Requires PowerShell 7, Windows x64, the MSVC Rust toolchain, npm and Node.
# Both native runtime archives and DLLs are pinned. Pass -Offline to
# require cached archives and locked dependencies.
[CmdletBinding()]
param([switch]$Offline, [ValidateRange(1,32)][int]$Jobs=2, [switch]$WithSetup)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$oldFlags=$env:CARGO_ENCODED_RUSTFLAGS
$oldBundle=$env:OPEN_PLAYER_BUNDLE_DIR

# Store raw DEFLATE streams in the executable, with a separately pinned
# checksum for the original DLL. Extraction needs no network or helper app.
function Write-BundledLibrary([string]$Path, [string]$Digest) {
    $inputFile=[IO.File]::OpenRead($Path)
    try {
        $outputFile=[IO.File]::Create($Path+'.deflate')
        try {
            $compressed=[IO.Compression.DeflateStream]::new($outputFile,[IO.Compression.CompressionLevel]::Optimal)
            try { $inputFile.CopyTo($compressed) } finally { $compressed.Dispose() }
        } finally { $outputFile.Dispose() }
    } finally { $inputFile.Dispose() }
    $source=[IO.File]::OpenRead($Path+'.deflate')
    try {
        $check=[IO.Compression.DeflateStream]::new($source,[IO.Compression.CompressionMode]::Decompress)
        try {
            if ((Get-FileHash -InputStream $check -Algorithm SHA256).Hash -ne $Digest) {
                throw 'Could not verify embedded playback components.'
            }
        } finally { $check.Dispose() }
    } finally { $source.Dispose() }
    [IO.File]::WriteAllText($Path+'.sha256', $Digest.ToLowerInvariant(), [Text.Encoding]::ASCII)
}
Push-Location -LiteralPath $root
try {
    if (!$IsWindows -or ![Environment]::Is64BitOperatingSystem) {
        throw 'Use a 64-bit Windows build host.'
    }
    $archive=Join-Path $root 'local/deps/winplayer.7z'
    $cache=Join-Path $root 'local/deps/mpv'
    $library=Join-Path $cache 'libmpv-2.dll'
    $archiveHash='75E04F585DF219ABA663F00121834955E4E838EB9A419F60AF2ED27E1865C6D9'
    $libraryHash='B29179C942106965C572AB41F8745F280CE41FD8F2BCED8D3DEBE697B99C45BF'
    $url='https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-13-55de5f1627/mpv-dev-lgpl-x86_64-20261213-git-55de5f1627.7z'
    New-Item -ItemType Directory -Force -Path $cache,'dist' | Out-Null
    if (!(Test-Path -LiteralPath $archive)) {
        if ($Offline) {throw 'Missing local/deps/winplayer.7z in offline mode.'}
        $temp=$archive+'.part'
        Invoke-WebRequest -Uri $url -OutFile $temp -MaximumRetryCount 2
        if ((Get-FileHash -LiteralPath $temp).Hash -ne $archiveHash) {throw 'Invalid runtime download.'}
        Move-Item -LiteralPath $temp -Destination $archive
    }
    if ((Get-FileHash -LiteralPath $archive).Hash -ne $archiveHash) {throw 'Invalid runtime archive.'}
    if (!(Test-Path -LiteralPath $library) -or (Get-FileHash -LiteralPath $library).Hash -ne $libraryHash) {
        & tar.exe -xf $archive -C $cache libmpv-2.dll
        if ($LASTEXITCODE) {throw 'Failed to extract the runtime.'}
    }
    if ((Get-FileHash -LiteralPath $library).Hash -ne $libraryHash) {throw 'Invalid runtime library.'}

    $infoArchive=Join-Path $root 'local/deps/mediainfo.zip'
    $infoLibrary=Join-Path $cache 'MediaInfo.dll'
    $infoArchiveHash='4EFE172DF014693732E8B64A004CF382B8599EAF86BE26A9B38C0D2993E60E1D'
    $infoHash='8AA4687977E8624DC78504D83C51BEC9FC6CA6A1DF01444FB51D0B61F4C8B29C'
    $infoUrl='https://mediaarea.net/download/binary/libmediainfo0/26.10/MediaInfo_DLL_26.10_Windows_x64_WithoutInstaller.zip'
    if (!(Test-Path -LiteralPath $infoArchive)) {
        if ($Offline) {throw 'Missing local/deps/mediainfo.zip in offline mode.'}
        $temp=$infoArchive+'.part'
        Invoke-WebRequest -Uri $infoUrl -OutFile $temp -MaximumRetryCount 2
        if ((Get-FileHash -LiteralPath $temp).Hash -ne $infoArchiveHash) {throw 'Invalid MediaInfo download.'}
        Move-Item -LiteralPath $temp -Destination $infoArchive
    }
    if ((Get-FileHash -LiteralPath $infoArchive).Hash -ne $infoArchiveHash) {throw 'Invalid MediaInfo archive.'}
    if (!(Test-Path -LiteralPath $infoLibrary) -or (Get-FileHash -LiteralPath $infoLibrary).Hash -ne $infoHash) {
        & tar.exe -xf $infoArchive -C $cache MediaInfo.dll
        if ($LASTEXITCODE) {throw 'Failed to extract the media inspector.'}
    }
    if ((Get-FileHash -LiteralPath $infoLibrary).Hash -ne $infoHash) {throw 'Invalid MediaInfo library.'}

    if (!(Test-Path -LiteralPath Ui/node_modules/esbuild)) {
        $flags=if($Offline){@('--offline')}else{@()}
        & npm.cmd --prefix Ui ci --no-audit --no-fund @flags
        if ($LASTEXITCODE) {throw 'Unable to install interface dependencies.'}
    }
    & npm.cmd --prefix Ui run build
    if ($LASTEXITCODE) {throw 'Interface build failed.'}
    # Keep local profile paths out of the distributed application.
    Write-BundledLibrary $library $libraryHash
    Write-BundledLibrary $infoLibrary $infoHash
    $env:OPEN_PLAYER_BUNDLE_DIR=$cache
    $env:CARGO_ENCODED_RUSTFLAGS=& (Join-Path $PSScriptRoot 'Get-RustBuildFlags.ps1')
    $cargoArgs=@('build','--release','--locked','--bin','open-player','-j',[string]$Jobs)
    if($Offline){$cargoArgs+='--offline'}
    & cargo @cargoArgs
    if ($LASTEXITCODE) {throw 'Native build failed.'}
    $target=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{'target'}
    $binary=Join-Path $target 'release/open-player.exe'
    $standalone='dist/OpenPlayer-Windows-x64.exe'
    try {
        Copy-Item -LiteralPath $binary -Destination $standalone -Force
    } catch [System.IO.IOException] {
        # Keep a running player and its unsaved progress intact during a build.
        if (($_.Exception.HResult -band 0xffff) -ne 32) {throw}
        $null=New-Item -ItemType Directory -Path 'dist/current' -Force
        $standalone='dist/current/OpenPlayer-Windows-x64.exe'
        Copy-Item -LiteralPath $binary -Destination $standalone -Force
        Write-Warning "The previous build is running. The new executable is at $standalone."
    }
    if ((Get-FileHash -LiteralPath $binary).Hash -ne (Get-FileHash -LiteralPath $standalone).Hash) {
        throw 'Standalone executable verification failed.'
    }

    # Only explicitly listed files can enter the package. Do not include
    # anything else from dist, build directories, or the local cache.
    $files=[ordered]@{}
    foreach ($name in (& (Join-Path $PSScriptRoot 'Windows-Payload.ps1'))) {
        $files[$name] = switch -CaseSensitive ($name) {
            'OpenPlayer-Windows-x64.exe' { $standalone }
            'LICENSES.txt' { 'dist/LICENSES.txt' }
            default { $name }
        }
    }
    $out=Join-Path $root 'dist/OpenPlayer-Windows-x64.zip'
    $temp=$out+'.part'
    $stream=[IO.File]::Open($temp,[IO.FileMode]::Create)
    try {
        $zip=[IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach($name in $files.Keys) {
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                    $zip,(Join-Path $root $files[$name]),$name,[IO.Compression.CompressionLevel]::Optimal
                ) | Out-Null
            }
        } finally { $zip.Dispose() }
    } finally { $stream.Dispose() }
    $test=[IO.Compression.ZipFile]::OpenRead($temp)
    try {
        if($test.Entries.Count -ne $files.Count){throw 'Unexpected archive contents.'}
        foreach($entry in $test.Entries){
            $source=$files[$entry.FullName]
            $content=$entry.Open()
            try {
                if(!$source -or (Get-FileHash -InputStream $content).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
                    throw 'Archive integrity verification failed.'
                }
            } finally { $content.Dispose() }
        }
    } finally { $test.Dispose() }
    Move-Item -LiteralPath $temp -Destination $out -Force
    Get-Item -LiteralPath $out | Select-Object Name,Length
    (Get-FileHash -LiteralPath $out).Hash
    if ($WithSetup) { & (Join-Path $PSScriptRoot 'Package-Setup.ps1') }
} finally {
    $env:OPEN_PLAYER_BUNDLE_DIR=$oldBundle
    $env:CARGO_ENCODED_RUSTFLAGS=$oldFlags
    Pop-Location
}
