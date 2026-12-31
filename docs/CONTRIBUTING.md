# Contributing to OPEN PLAYER

Start with the [build instructions](../README.md#build) for the platform you are changing. The app bundles a shared interface and uses native playback on each platform. A local video and a development build are enough for most changes.

## Report a problem

A short, reproducible example helps distinguish a library issue from a decoder or display issue. Include the following when relevant.

- App version, operating system and device type. Identify emulator runs separately.
- The action you took, the expected result and what actually happened.
- For playback problems, include the container, codec, resolution, source frame rate and audio channel count. **Playback info** shows the readings available on that device.
- For timing problems, say whether playback started from the beginning, resumed or followed a seek. Include the selected frame timing mode and display refresh rate.

Use a synthetic example such as `Coast.S01E02.mkv`. Omit real filenames, library databases, account names, full paths, IP addresses, pairing codes and raw device logs. Keep personal media, screenshots and recordings out of the repository.

For a suspected security problem, follow the [private reporting instructions](SECURITY.md).

## Source layout

| Location | Responsibility |
| --- | --- |
| [src/lib.rs](../src/lib.rs) | Rust catalogue, local SQLite schema and episode grouping |
| [src/desktop](../src/desktop) | Windows host, libmpv playback, track inspection and runtime loading |
| [android/app](../android/app) | Android and TV hosts, Media3 playback, platform decoders and FFmpeg audio extension |
| [Ui/src](../Ui/src) | Shared React, TypeScript and CSS interface |
| [src/party](../src/party) | Local pairing, file streaming and playback synchronisation |
| [scripts](../scripts) | Packaging, verification and playback measurements |

For Windows development, set `OPEN_PLAYER_RUNTIME_DIR` to an absolute directory containing compatible copies of `libmpv-2.dll` and `MediaInfo.dll`. This setting also overrides the packaged libraries. With the variable unset, the packaged app extracts its own copies into `%LOCALAPPDATA%\OpenPlayer\Runtime` and verifies their SHA-256 digests. See the [dependency notices](../NOTICE.md) for the matching sources.

## Test a change

Run the checks for the code you touched from the repository root. Use a current stable Rust toolchain with rustfmt and Clippy. On a fresh checkout, run `npm --prefix Ui ci` before building or testing on Windows.

```sh
cargo fmt --all -- --check
cargo test --locked --all-features
cargo clippy --locked --all-targets --all-features -- -D warnings
```

The licence check reads the Cargo cache offline for Windows and all three Android targets. Fetch the locked dependencies first, even if you build for only one platform.

```sh
cargo fetch --locked
node scripts/rust-notices.mjs --check
```

Build the interface before running its tests. The tests launch a local Chromium browser with Playwright. Set `CHROMIUM` to the browser executable if the test runner cannot find it.

```sh
npm --prefix Ui run build
npm --prefix Ui test
```

Use PowerShell 7.4 or newer for the frame trace tests. These use generated timestamps and require no video decoder.

```powershell
.\scripts\Test-FramePacing.ps1
```

For Android changes, build and lint both variants. Test playback with the relevant input method, including a directional remote for TV changes.

```powershell
.\android\gradlew.bat --project-dir android assembleDebug lintDebug
```

For a performance change, describe the workload, decoder, display and measurement method. Separate renderer submissions, visible refreshes and audio timing. See the [validation guide](validation.md) for repeatable checks.

## Prepare a pull request

Explain the user-visible change, give reproduction steps and list the checks you ran. Identify devices or output modes you could not test. Review the staged diff and filenames before committing.

```sh
git diff --cached --check
git diff --cached --stat
git diff --cached
```

Keep generated binaries, signing material, local configuration and capture files outside version control. Update [feature coverage](scope.md) for changes to platform support and [third-party notices](../NOTICE.md) for dependency or artwork changes.

## Check distribution packages

Build each unsigned package with the matching Gradle flags. Save each APK under its release filename before starting the next build. Sign packages outside the repository.

| Release package | Gradle arguments |
| --- | --- |
| OpenPlayer-Android-Mobile.apk | assembleRelease |
| OpenPlayer-Android-TV.apk | -Ptv assembleRelease |

The project verification script checks the official signing certificate. A locally signed development package has a different fingerprint.

For an official package check, place Windows Setup and its `.exe.sha256` file, the player EXE, the portable ZIP, two signed APKs, both decoder source archives and `SHA256SUMS.txt` in `dist`. Set `ANDROID_HOME` to the SDK with Build Tools 36.0.0 or supply the tools directory with `-AndroidBuildTools`. Use PowerShell 7.4 or newer.

```powershell
.\scripts\Check-Release.ps1 -RequireSetup
```

The script checks the Setup digest, the player EXE against its copy in the portable ZIP, Windows archive entries, Android IDs and SDK levels, package signatures, native libraries, alignment, source archive digests and checksums. Use `-WriteManifest` only when generating a new checksum file. Include the licence files and matching third-party sources when distributing a build.

For installer changes, use a clean Windows test account. Install without administrator rights, launch from Start, and rerun Setup to test an update. Check the optional desktop shortcut, compare the installed files with the portable ZIP and uninstall from Windows Settings. Confirm the app and shortcuts are gone and the test library is intact.
