#requires -Version 7.4
# An offline packaging gate. A clean staging folder may still contain unrelated
# files, so only the named outputs below can enter the checksum manifest.
[CmdletBinding()]
param(
    [string]$Directory = (Join-Path $PSScriptRoot '../dist'),
    [string]$AndroidBuildTools = (Join-Path $env:ANDROID_HOME 'build-tools/36.0.0'),
    [switch]$WriteManifest,
    [switch]$RequireSetup
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$directoryPath = (Resolve-Path -LiteralPath $Directory).Path
# Keep the checks tied to the source that produced these packages.
$manifestText = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../Cargo.toml') -Raw
$androidText = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../android/app/build.gradle') -Raw
$ui = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../Ui/package.json') -Raw | ConvertFrom-Json
if ($manifestText -cnotmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$') { throw 'Missing package version.' }
$version = $Matches[1]
$pattern = [regex]::Escape($version)
if ($ui.version -cne $version -or $androidText -cnotmatch "(?m)^\s*versionName\s+'$pattern'\s*$") {
    throw 'The desktop, UI and Android source versions must match.'
}
if ($androidText -cnotmatch '(?m)^\s*versionCode\s*=\s*(\d+)\s*$') {
    throw 'Missing Android version code.'
}
$code = $Matches[1]
$sdk = 24
$windows = 'OpenPlayer-Windows-x64.zip'
$player = 'OpenPlayer-Windows-x64.exe'
$packages = @('OpenPlayer-Android-Mobile.apk','OpenPlayer-Android-TV.apk')
$sources = [ordered]@{
    'OpenPlayer-Android-decoder-sources.jar' = '9cbb286842a6bcc772b8782989131bea1f9ebf0b2a27ab012f1dd73143654656'
    'OpenPlayer-FFmpeg-source.tar.xz' = '335aa0da3a59bb53a0f36d0a68af56d3637757ea60290a584dac52b45de59dcb'
}
$names = $packages + @($windows) + @($sources.Keys)
$entries = [Collections.Generic.List[string]]::new()
$tools = if ($IsWindows) { @('apksigner.bat','aapt.exe','zipalign.exe') } else { @('apksigner','aapt','zipalign') }
$signer,$aapt,$align = $tools | ForEach-Object { (Get-Item -LiteralPath (Join-Path $AndroidBuildTools $_)).FullName }
$required = & (Join-Path $PSScriptRoot 'Windows-Payload.ps1')
foreach ($name in $names) {
    $file = Get-Item -LiteralPath (Join-Path $directoryPath $name)
    if ($file.PSIsContainer -or $file.LinkType -or !$file.Length) { throw "Invalid package $name" }
    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName).Hash.ToLowerInvariant()
    $entries.Add("$digest  $name")
    if ($sources.Contains($name)) {
        if ($digest -cne $sources[$name]) { throw "Wrong third-party source package $name" }
        continue
    }
    $archive = [IO.Compression.ZipFile]::OpenRead($file.FullName)
    try {
        $paths = @($archive.Entries.FullName)
        if ($archive.Entries.Count -ne @($paths | Sort-Object -CaseSensitive -Unique).Count) { throw "Duplicate names in $name" }
        $forbidden = '(^[\\/]|:|\\|(^|/)(\.\.|\.env[^/]*|screens|captures|local\.properties|credentials|\.git)(/|$)|\.(keystore|jks|pem|p12|pfx|key|log|db|sqlite3?|dmp|pdb|mp4|mkv|mov|webm|map)$)'
        if ($paths -match $forbidden) { throw "Unexpected or private file in $name" }
        if ($name -eq $windows) {
            if (Compare-Object $required $paths -CaseSensitive) { throw 'Unexpected portable archive contents.' }
            $standalone = Get-Item -LiteralPath (Join-Path $directoryPath $player)
            if ($standalone.LinkType -or $standalone.PSIsContainer -or !$standalone.Length) {
                throw 'Invalid Windows player.'
            }
            $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $standalone.FullName).Hash.ToLowerInvariant()
            $stream = $archive.GetEntry($player).Open()
            try {
                $packed = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)).ToLowerInvariant()
            } finally { $stream.Dispose() }
            if ($packed -cne $digest -or ($IsWindows -and $standalone.VersionInfo.ProductVersion.Trim() -cne $version)) {
                throw 'Windows player version or portable copy mismatch.'
            }
            $entries.Add("$digest  $player")
        } else {
            foreach ($abi in @('arm64-v8a','armeabi-v7a','x86_64')) {
                foreach ($lib in @('libopen_player_core.so','libffmpegJNI.so','libffmpegJNI26.so')) {
                    if ($paths -cnotcontains "lib/$abi/$lib") { throw "Missing $abi $lib in $name" }
                }
            }
            if ($paths -match '^lib/(?!(arm64-v8a|armeabi-v7a|x86_64)/)') { throw "Unexpected ABI in $name" }
        }
    } finally { $archive.Dispose() }
    if ($name -eq $windows) { continue }
    $identity = & $signer verify --verbose --print-certs $file.FullName
    if ($LASTEXITCODE -or !($identity -match 'Verified using v2 .*true') -or !($identity -match 'Verified using v3 .*true')) {
        throw "Invalid APK signature on $name"
    }
    # The public certificate fingerprint is safe to distribute. A private key
    # is never read by this script.
    $fingerprint = 'bb419bdd1466d120fbf52ba8120f07055e345e7205ad452314a2167f37371c38'
    $signatures = @($identity -match '^Signer #\d+ certificate SHA-256 digest:')
    if ($signatures.Count -ne 1 -or $signatures[0] -notmatch "digest: $fingerprint$") { throw "Unexpected APK identity on $name" }
    & $align -c -P 16 4 $file.FullName
    if ($LASTEXITCODE) { throw "Unaligned APK entries in $name" }
    $meta = & $aapt dump badging $file.FullName 2>$null
    $tv = $name.EndsWith('-TV.apk')
    $hasTvLauncher = [bool]($meta -match '^leanback-launchable-activity:')
    $hasPhoneLauncher = [bool]($meta -match '^launchable-activity:')
    if ($tv -ne $hasTvLauncher -or $tv -eq $hasPhoneLauncher) { throw "Wrong launcher in $name" }
    if ($LASTEXITCODE -or !($meta -match "^package: name='org\.openplayer\.next' versionCode='$code' versionName='$pattern'") -or
        !($meta -cmatch "^application-label:'Open Player'$") -or
        !($meta -match "^sdkVersion:'$sdk'") -or !($meta -match "^targetSdkVersion:'36'") -or ($meta -match 'application-debuggable')) {
        throw "Unexpected app identity, SDK or debug build in $name"
    }
}
# Setup is an additional download with its own digest. Keep existing manifests stable.
$setupName = 'OpenPlayer-Windows-x64-Setup.exe'
$setupPath = Join-Path $directoryPath $setupName
if ($RequireSetup -or (Test-Path -LiteralPath $setupPath) -or (Test-Path -LiteralPath "$setupPath.sha256")) {
    $installer = Get-Item -LiteralPath $setupPath
    $sidecar = Get-Item -LiteralPath "$setupPath.sha256"
    if ($installer.LinkType -or $sidecar.LinkType -or $installer.PSIsContainer -or $sidecar.PSIsContainer) {
        throw 'Unexpected Setup or checksum path.'
    }
    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $setupPath).Hash.ToLowerInvariant()
    if ([IO.File]::ReadAllText($sidecar.FullName) -cne ("$digest  $setupName" + [char]10)) {
        throw 'Installer checksum mismatch.'
    }
    if ($IsWindows -and ($installer.VersionInfo.OriginalFilename.Trim() -cne $setupName -or
        $installer.VersionInfo.ProductVersion.Trim() -cne $version)) {
        throw 'Installer identity mismatch.'
    }
    Write-Output 'Verified Windows Setup and its SHA-256 checksum.'
}
$manifest = Join-Path $directoryPath 'SHA256SUMS.txt'
$content = ($entries -join "`n") + "`n"
if ($WriteManifest) {
    $prior = Get-Item -LiteralPath $manifest -ErrorAction SilentlyContinue
    if ($prior -and ($prior.PSIsContainer -or $prior.LinkType)) { throw 'Unsafe checksum manifest target.' }
    [IO.File]::WriteAllText($manifest,$content,[Text.UTF8Encoding]::new($false))
}
if ([IO.File]::ReadAllText($manifest) -cne $content) { throw 'Checksum manifest mismatch.' }
Write-Output "Verified $($packages.Count) signed APKs, the Windows player and portable ZIP, $($sources.Count) matching source packages and SHA256SUMS.txt."
