# OPEN PLAYER validation

## Package checks for 0.2.8

| Check | Result |
| --- | --- |
| Share entry point | Local Share and Watch Party open from the Share icon. Add, Browse and Settings do not contain either sharing entry. |
| Windows | The 0.2.8 Setup installed into the existing per-user location and the installed player hash matched the release player hash. |
| Android | Four signed APKs were built and installed on isolated API 24 and API 34/36 emulators. Each installed package hash matched its build record. |
| Legacy WebView focus | Android 7 TV and Mobile use the rounded orange focus treatment. The square WebView outline is suppressed only in the compatibility stylesheet. |
| Local playback and sharing | A generated H.264 clip passed local audio/video playback checks. Local Share and Watch Party passed on the Android 7 TV guest. |

Proof captures and machine-readable records live under `local/verify-028/`. Emulator checks use generated fixtures and isolated loopback connections. They do not measure physical-device performance or public torrent availability.
| Check | Result |
| --- | --- |
| Rust unit and integration tests | 221 passed, 25 environment-dependent tests excluded |
| Embedded interface in the browser test harness | 138 passed |
| Windows x64 | Setup installed the player, the installed EXE matched its package hash, and the portable ZIP was checked against the same payload. |
| Android 7 Mobile and TV | Separate signed APKs, version code 36, minimum API 24 |
| Android 8+ Mobile and TV | Separate signed APKs, version code 37, minimum API 26 |

All four APKs passed signature, alignment and launcher checks. The installed APKs matched the original files. Each played a synthetic H.264 clip on an emulator. The Android 7 builds ran on API 24, Mobile on API 34 and TV on API 36. Both mobile builds continued playback after single taps. The Windows player and installer are unsigned.

The installed Windows settings run changed and restored 80 controls, adjusted 11 equalizer sliders, invoked six keyboard actions and inspected two privacy choices while leaving them off. Android settings inventory reported 101 controls on mobile and 97 on TV for API 24 and API 36. Android 8+ mobile adds the supported picture-in-picture control. Desktop keyboard shortcuts are intentionally omitted from Android.

### Streaming and saved artwork

A local libtorrent seeder supplied synthetic media. The Windows reader passed 58 byte comparison cases. A separate decoder test passed 13 playback, pause, seek and resume cases, including three saved magnets with an explicit peer address and no tracker. The tests checked that a poster could be collected during playback.

The Android reader on each of API 24, 34 and 36 passed six file and magnet cases across v1, v2 and hybrid torrents. All 36 byte ranges and 84 reopen and recovery operations on each emulator matched the expected data.

Interface checks covered delayed artwork, rapid navigation, returning to a saved stream, and browsing without launching a stream preview. A saved entry still requires fresh consent before using a direct connection. These tests use local fixtures. Public peer availability, proxy speed and physical device performance vary.

## Historical stream checks

| Check | Result |
| --- | --- |
| Rust unit and integration suite | 200 passed, 25 environment-dependent tests excluded |
| Packaged interface in the browser test harness | 119 passed |
| Android 7 Mobile and TV | Separate signed APKs, version code 28, minimum API 24 |
| Android 8+ Mobile and TV | Separate signed APKs, version code 29, minimum API 26 |
| Windows x64 | Matching player EXE and portable ZIP payload, successful startup, both icon sizes and clean shutdown |

All four APKs passed signature, package identity, launcher and alignment checks. Each processor architecture had the same native library across all four variants. The bundled interface files matched on Windows and Android. The Windows installer and player are unsigned.

### Stream tests on Windows

A local libtorrent seeder supplied synthetic media to a test build of the reader. All 58 test cases matched the original bytes across single and multi-file torrents, v1, v2, hybrid, file and magnet inputs, TCP and µTP. Checks included selecting a middle episode, seeking and using a second swarm when the first had no available peers.

A separate Windows decoder run passed 10 of 10 cases, including pause, seek, resume and a poster collected during playback. Earlier concurrent compilation runs missed the 11-second playback observation window in some cases. On the isolated test machine the first playing status with a reported picture size arrived in 0.87 to 2.06 seconds for the 854 × 480 fixture. Public streams depend on the available peers and network conditions.

### Stream privacy

The tests cover one-time consent, invalidation of old consent after changing **Proxy only**, missing proxy settings, certificate rejection, protected artwork destinations and browsing a stream without opening it. The proxy tests use local fixtures. A real proxy provider's policies and availability can differ.

## Package checks for 0.2.2

| Package | Version code | Test device |
| --- | ---: | --- |
| Android 7 Mobile | 26 | Android 7.0 emulator, API 24 |
| Android 7 TV | 26 | Android 7.0 emulator, API 24, TV launcher |
| Android Mobile | 27 | Android 14 emulator, API 34 |
| Android TV | 27 | Android TV 16 emulator, API 36 |

Each signed APK reported version 0.2.2. Its installed SHA-256 matched the distribution file. All four shipped the same interface assets and the same Rust library for each processor architecture. The Windows portable executable contained the same interface assets and passed a launch, window icon and close check. Windows Setup and the player are unsigned.

Each Android package played an H.264 test clip with alternating red and blue frames. On both mobile packages, frames kept changing after single taps outside the controls. The interface tests also covered a saved auto-pause preference, explicit pause, double-tap seeking, holding for double speed, menu pauses and the welcome screen. These tests used emulators and a browser harness. They do not measure physical display or speaker performance.

| Test run | Result |
| --- | --- |
| Rust unit and integration tests | 184 passed, 25 environment-dependent tests skipped |
| Embedded interface | 115 passed |

### Stream checks

A separate debug reader used synthetic local peers on Windows and Android API 24, 34 and 36. It retrieved magnet metadata, recovered from a stalled peer and reopened a torrent 12 times. All 70 seek reads per environment matched the fixture. A Windows test also retrieved metadata that took nearly six seconds to arrive.

The Windows decoder test played a synthetic MKV through TCP, µTP, an HTTP web seed and two HTTP links with and without byte ranges. Playback resumed after pausing and seeking on every route. Both peer tests verified all 21 pieces. Public torrents still depend on reachable peers offering the requested pieces.

## Library and interface checks for 0.2.1

| Environment | Checks | Outcome |
| --- | --- | --- |
| Windows, Rust test suite | Catalogue updates, saved progress, artwork parsing, playback and sharing logic | 171 passed. The default run skipped 25 environment-dependent tests. |
| Embedded interface, browser test harness | Desktop, phone and TV layouts, keyboard and touch navigation, card spacing, history, player controls and title matching | 113 passed |
| Android 14 emulator, debug build | Selected tests for saved artwork and genres, library refresh, audio, streaming, local sharing, title details and controls | 49 passed |

### Package checks

All four signed APKs installed and launched in isolated emulators. The mobile and TV builds registered the appropriate launcher entries. Each app remained in the foreground through the launch check, with no crash reported.

| Package | Emulator |
| --- | --- |
| Android Mobile | Android 14, API 34 |
| Android TV | Android TV 16, API 36 |
| Android 7 Mobile and Android 7 TV | Android 7.0, API 24 |

The checks covered signatures, APK alignment, native libraries and the embedded interface. A synthetic 640 × 360 H.264 clip alternated red and blue panels every two seconds. Each package displayed the expected sequence of decoded colours. This test checks image output only. Sound quality and playback performance on physical phones and TVs require separate testing. The Windows check covered the packaged application, icon resources, archive and Setup checksum. Windows Setup and the player are unsigned.

### Library checks

Additional checks used isolated libraries and fixed test titles.

- The interface test moved between neighbouring posters in both directions and checked painted edges and click targets during expansion. Expanded desktop and TV cards had no outline in the default colour mode. High-contrast mode retains a system focus indicator.

- A Windows WebView2 test imported two sample files, removed one from disk and refreshed with F5. It then pasted an IMDb link into **Fix title match** and checked that the saved ID, poster, synopsis and cast appeared while the player stayed idle.
- An offline test read embedded artwork from generated MP4 and Matroska samples and compared the extracted JPEG bytes with the original. The same cover had to be available from cache during playback, with its original image type.
- Seven online queries using names or title IDs returned the expected IDs, posters, cast and stories. The sample includes two ways of matching the same series. Results depend on the catalogue and network.

## Streaming checks for 0.2.1

An isolated Windows test played a synthetic 854 × 480, 24 fps MKV with two audio tracks through the native decoder. The test paused, sought to 12 seconds and resumed on each route. All five runs reported zero dropped frames.

| Local source | First playing status | Data check |
| --- | ---: | --- |
| Multi-file torrent over TCP | 1.17 s | 21 of 21 pieces verified |
| Multi-file torrent over µTP, TCP unresponsive | 3.37 s | 21 of 21 pieces verified |
| HTTP file with byte ranges | 1.18 s | Playback resumed after seeking |
| Torrent with an HTTP web seed | 1.00 s | Playback resumed after seeking |
| HTTP file without byte ranges | 1.01 s | Playback resumed after seeking |

Both peer tests used the ninth tracker and had no web seeds. A separate read test compared 63,770,385 bytes with the source. With the local HTTP server capped at 300 Mbit/s, the Rust reader averaged 290.19 Mbit/s for a direct file and 288.83 Mbit/s for a torrent web seed. Both comparisons matched byte for byte.

These loopback measurements exclude public peers, real proxy latency and mobile network conditions. A live torrent still needs at least one reachable peer or web seed that can supply valid data.

## Playback measurements for 0.2.0

> The playback measurements below use development builds of 0.2.0. They apply to the test files and devices described here. The final downloads have separate package and signature checks.

## What was measured

A complete frame count can coexist with uneven playback. This report separates the number of submitted pictures, the time between submissions and the audio and video clock difference. The tests used local media. Tests covered instrumented Windows builds, Android test packages and an extracted Windows ZIP.

Windows testing used an Intel Core Ultra 7 155H with 22 logical processors, integrated Intel graphics, a GeForce RTX 3050 Laptop GPU and a 1920 × 1080 SDR display running at 59.997 Hz. The visible native tests used the bundled interface over a 1400 × 850 surface. The test-only trace counted queued pictures, completed draws, renderer submissions and drops. For the progressive fixtures each coded picture occupies one video packet, so the independent packet count gives the expected total. The compositor can show fewer pictures. This panel can show at most 60 distinct pictures per second.

- Steady fps and frame intervals exclude the first second of submissions. The script also reports the biggest gap with startup included.
- A/V measures the absolute difference between the running playback clocks, sampled after 1.5 seconds of media time. The 95th percentile (p95) covers 95% of samples. A long stall can occur between samples. Speaker latency and physical display timing were outside the test.
- CPU is the native process share of total processor capacity. RAM is its average resident working set. Decode GPU averages the busiest video decode engine counter at each reading. Compositing, scaling and 3D work use other engines. WebView2 subprocesses are included separately in the ZIP test.

## Visible Windows playback

Before the presentation change, a 120 fps clip advanced at about half speed in the visible application despite zero reported decoder drops. A hidden decoder probe had run at 120 fps. The app now checks the source rate and the current monitor before starting the decoder. On SDR outputs a file or the 2× gesture can exceed the refresh rate. In that case the player can use a Direct3D mode that avoids waiting for the next refresh on every submission. HDR and unrecognized outputs keep the standard flip model.

The following tests used 1× playback and **Keep every frame**. These HEVC Main 10 files carry HDR10 with PQ transfer and 5.1 E-AC-3. D3D11VA decoded to P010 and the renderer mapped the picture to SDR. **Default** uses automatic hardware decoding. **Direct + low** combines Direct GPU and Low memory mode.

### Longer playback

The fixtures repeat a short moving pattern for approximately 48 seconds with a silent audio track. The 4K file contains 5,759 coded pictures after trimming.

| Mode | Source | Sent / source | Drops | Steady fps | p95 gap | Max steady gap | p95 A/V | CPU | RAM | Decode GPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Default | 3840 × 2160 at 120 fps | 5,759 / 5,759 | 0 | 120.23 | 9.24 ms | 183.09 ms | 39.90 ms | 2.36% | 318.9 MiB | 44.6% |
| Default | 7680 × 4320 at 60 fps | 2,880 / 2,880 | 0 | 59.99 | 21.50 ms | 346.59 ms | 203.36 ms | 3.30% | 769.9 MiB | 68.0% |
| Direct + low | 3840 × 2160 at 120 fps | 5,759 / 5,759 | 0 | 120.13 | 11.06 ms | 132.22 ms | 63.75 ms | 1.82% | 323.2 MiB | 44.8% |
| Direct + low | 7680 × 4320 at 60 fps | 2,880 / 2,880 | 0 | 60.00 | 19.21 ms | 633.65 ms | 0.76 ms | 3.27% | 788.9 MiB | 71.2% |

At 4K 120 fps the default run met a 45 ms p95 A/V budget. Four of 92 samples exceeded it, with one reaching 259.85 ms. At 8K 60 fps the default run exceeded that budget with seven of 92 samples above it. Direct + low at 8K 60 met the percentile budget while recording a 633.65 ms gap and a peak A/V difference of 462.87 ms. An earlier 8K pass interrupted by a pause was discarded. The measurement script rejects interrupted runs.

### Shorter playback

The 12-second clips below use the same signaling. The two 8K 120 fps runs submitted all 1,440 pictures but ran below real time on this laptop.

| Mode | Source | Sent / source | Drops | Steady fps | p95 gap | Max steady gap | p95 A/V | CPU | RAM | Decode GPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Direct + low | 3840 × 2160 at 60 fps | 720 / 720 | 0 | 60.01 | 19.36 ms | 76.52 ms | 0.18 ms | 0.99% | 302.3 MiB | 22.7% |
| Direct + low | 3840 × 2160 at 120 fps | 1,440 / 1,440 | 0 | 119.99 | 9.10 ms | 11.59 ms | 0.04 ms | 1.83% | 288.4 MiB | 44.8% |
| Direct + low | 7680 × 4320 at 60 fps | 720 / 720 | 0 | 60.01 | 18.21 ms | 66.60 ms | 0.03 ms | 1.27% | 673.2 MiB | 71.8% |
| Direct + low | 7680 × 4320 at 120 fps | 1,440 / 1,440 | 0 | 95.79 | 18.72 ms | 188.16 ms | 866.80 ms | 3.40% | 734.0 MiB | 81.9% |
| Default | 7680 × 4320 at 120 fps | 1,440 / 1,440 | 0 | 91.60 | 19.16 ms | 70.82 ms | 1801.18 ms | 2.00% | 761.6 MiB | 88.4% |

Timing varied between runs. Early short default passes at 4K 120 and 8K 60 had p95 A/V differences of 133.18 and 197.93 ms. Repetitions gave 0.91 and 74.45 ms. A single passing run is insufficient to qualify a device.

### Sampling overhead

The next runs skipped GPU performance counters. The first two use the longer fixtures and the last uses the shorter clip.

| Mode | Source | Sent / source | Drops | Steady fps | p95 gap | Max steady gap | p95 A/V | CPU | RAM | Decode GPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Default | 3840 × 2160 at 120 fps | 5,759 / 5,759 | 0 | 119.98 | 9.54 ms | 275.60 ms | 0.26 ms | 2.33% | 317.6 MiB | n/a |
| Default | 7680 × 4320 at 60 fps | 2,880 / 2,880 | 0 | 60.01 | 19.04 ms | 110.03 ms | 0.37 ms | 1.56% | 756.4 MiB | n/a |
| Direct + low | 7680 × 4320 at 120 fps | 1,440 / 1,440 | 0 | 101.32 | 18.36 ms | 139.37 ms | 863.64 ms | 1.62% | 761.5 MiB | n/a |

Peak A/V differences were 125.50 ms, 65.39 ms, 886.00 ms respectively. Performance counters, memory pressure, driver activity and foreground work can affect scheduling. This comparison does not isolate a single cause.

### Limited CPU test

For four more runs the native playback process was restricted to two logical processors and Low memory mode was enabled. The affinity mask was verified before scoring. The interface subprocesses and graphics hardware were unrestricted. CPU is still normalized to the whole 22-thread machine.

| Mode | Source | Sent / source | Drops | Steady fps | p95 gap | Max steady gap | p95 A/V | CPU | RAM | Decode GPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Software | 960 × 540 at 23.98 fps | 216 / 216 | 0 | 23.98 | 46.01 ms | 138.80 ms | 0.06 ms | 0.87% | 167.5 MiB | n/a |
| Software | 1280 × 720 at 60 fps | 540 / 540 | 0 | 60.10 | 22.35 ms | 152.83 ms | 0.10 ms | 1.33% | 165.1 MiB | n/a |
| D3D11VA | 1920 × 1080 at 60 fps | 600 / 600 | 0 | 60.00 | 19.67 ms | 164.44 ms | 0.15 ms | 1.15% | 185.3 MiB | n/a |
| D3D11VA | 3840 × 2160 at 24 fps | 864 / 864 | 0 | 24.00 | 45.17 ms | 80.23 ms | 0.08 ms | 0.56% | 273.1 MiB | n/a |

This tests a constraint on the same laptop. A separate budget device can have different decoders, memory bandwidth and thermal limits. In each run the maximum gap exceeded the original frame interval.

### Extracted Windows ZIP

For this check, a fresh local application profile opened a file from the command line. The normal interface stayed in the background and its controls faded out. The samples begin after launch. The test followed the application and its WebView2 processes.

| Source | Processes | Interval | CPU | Private RAM | Summed RAM | Decode | 3D | Copy |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4K 24 fps | 7 | 18.68 s | 1.73% | 292.3 MiB | 653.7 MiB | 9.2% | 8.2% | 1.2% |
| 4K 120 fps | 7 | 18.40 s | 4.42% | 342.0 MiB | 692.9 MiB | 43.3% | 36.5% | 5.3% |
| 8K 60 fps | 7 | 18.77 s | 3.86% | 833.9 MiB | 1184.7 MiB | 57.6% | 33.8% | 2.0% |

Private RAM is the sum of private working sets. Summed RAM adds entire working sets and can count shared pages multiple times. The three GPU numbers are averages of the busiest engine readings in their respective categories. They cannot be added into one percentage. This test measures the cost of running the package during playback. It does not measure screen output or independently count physical frames.

In a separate earlier package test, the Playback info panel stayed open. The 4K 120 file progressed at 0.958× on average over the sample with a low reading of 0.61× and a peak A/V clock difference of 754.47 ms. The drop counter stayed at zero. Active controls, workload and driver scheduling all vary.

## Local file coverage

The Windows native decoder ran 40 full-file checks on 37 local fixtures with a hidden output surface. The total was 20,109 submitted pictures for 20,109 expected, with zero reported decoder or renderer drops. These results measure compatibility and counts. See the visible tests above for cadence.

- Video coverage included AVC, HEVC, VP8, VP9, AV1, ProRes, MPEG-4 Part 2, MPEG-1/2, H.263, WMV and Theora. Fixture containers included MP4, M4V, MKV, WebM, MOV, AVI, TS, M2TS, MTS, MPG, MPEG, 3GP, FLV, WMV, OGV, VOB and MXF. The variable-rate MKV submitted 330/330 pictures.
- The interlaced M2TS comparison used deinterlacing off to count 225 coded pictures. Automatic deinterlacing produced 449 submissions in a separate run. Both reported zero dropped frames. Fields and pictures have different counts.
- Three runs in the total forced software decoding for 960 × 540 AVC, 1280 × 720 VP9 and 1920 × 1080 AVC. Audio initialized in each run. The renderer submitted the expected 216, 540 and 600 pictures.
- A 4K HLG 120 fps source with FLAC 7.1 had a p95 A/V difference of 824.23 ms in a hidden test despite 1,200/1,200 pictures. Visible repetitions gave 14.14 ms at default settings and 0.09 ms with Direct + low.
- The 4K 10-bit 60 fps HDR10, HDR10+ and Dolby Vision profile 8.1 fixtures each submitted 600/600 pictures to an SDR target. The last two used generated metadata. This checks signaling and decoder acceptance. Accurate color, brightness and dynamic metadata require separate testing on a compatible HDR display.
- Stereo samples with AAC, AC-3, E-AC-3, DTS, FLAC, Opus, TrueHD, MP3 and ALAC each submitted 722 video pictures with audio output initialized. The test requested zero volume. Further samples exercised AC-3 and E-AC-3 5.1, an E-AC-3 JOC source and FLAC 7.1. These tests do not establish acoustic quality, Atmos rendering, speaker placement or HDMI passthrough.
- The Windows headphone mix reported stereo in Fixed mode. The tracking test supplied 82 simulated yaw packets on loopback, observed tracking and confirmed a return to Fixed when updates stopped. No physical tracker was connected.

## Android timing and audio

Both six-second 640 × 360 AVC clips carried silent stereo AAC. The callbacks logged the presentation timestamp for every picture immediately before output to a SurfaceView. All rows below reported zero dropped or skipped output buffers. The source timestamp sequence was correct to within two microseconds. The observed fps divides the number of intervals by the time between the first and last callbacks. The interval statistics exclude the first second. Earlier suite runs only recorded the total elapsed time. Display and mode are the two refresh readings supplied by Android during playback.

| Emulator | Source fps | Display / mode Hz | Rendered / input | First to last | Observed fps | p95 gap | Max steady gap |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Android 14 phone suite | 60 | 60.00 / 60.00 | 360 / 360 | 6402 ms | 56.08 | n/a | n/a |
| Android 14 phone suite | 120 | 60.00 / 60.00 | 720 / 720 | 9041 ms | 79.53 | n/a | n/a |
| Android 14 phone repeat | 60 | 60.00 / 60.00 | 360 / 360 | 6294 ms | 57.04 | n/a | n/a |
| Android 14 phone repeat | 120 | 60.00 / 60.00 | 720 / 720 | 6528 ms | 110.14 | n/a | n/a |

A complete timestamp sequence did not guarantee real time. The 120 fps phone test was slower during the full suite than when tested alone. These emulated AVC results cannot qualify physical 4K, 8K, HDR, high refresh or low-end devices. Physical output, sample-accurate A/V sync and headphone motion tracking need tests on the target hardware.

The phone emulator decoded AAC, AC-3, E-AC-3, DTS, TrueHD, FLAC, Opus, MP3 and ALAC. The TV emulator took an eight-channel source and initialized 48 kHz, 16-bit PCM tracks with two, six and eight channels. Physical speaker output, surround localization and receiver decoding were outside this test.

## Application checks

- Rust tests passed for the core library and Windows client. The 35 ordinary tests were followed by the isolated discovery test, eight opt-in Windows tests and one host test with an Android guest. Clippy passed with warnings treated as errors. The dependency notice check covered 243 Rust packages.
- All 23 interface tests passed. They check pause, desktop seek gestures, phone swipes, TV navigation, offline presentation, track selection before playback, room sharing, a held 2× gesture, motion preferences and transitions at the end of an episode.
- The extracted Windows application opened a local video with a separate profile. The test paused playback, opened and dismissed Moments, shared the captured time, changed the time in the existing room and ended sharing. A separate test used Windows accessibility controls to seek 20 times while paused. At the final reading for each request, the maximum difference from the requested position was 33 ms. That difference measures timeline precision, independently of the A/V clocks.
- Android phone instrumentation ran 28 checks in the regular suite. The 29th requires an active host and passed in a separate run with the Windows host. The TV suite passed nine checks. The guest discovered a test service, paired, rendered encrypted media and followed the host to a paused 18-second position. The emulator routed the test service to the host's loopback interface. A physical network can introduce other discovery, firewall and latency constraints.

## Repeat the automated checks

Follow the [build instructions](../README.md#build). The interface tests use a locally installed Chromium browser as a test harness. Set the CHROMIUM environment variable to its executable if necessary. The installed application loads the bundled interface locally.

```powershell
npm.cmd --prefix Ui test
cargo test --locked --all-features
cargo clippy --locked --all-targets --all-features -- -D warnings
node scripts/rust-notices.mjs --check
./scripts/Test-FramePacing.ps1
```

### Windows playback

Use PowerShell 7.4 or newer with the extracted Windows runtime. This example assumes a progressive, constant-rate 12-second 120 fps source with exactly 1,440 pictures. Allow time for startup and the full file. A non-zero exit status means the measurement or one of the specified limits failed.

```powershell
.\scripts\Measure-Playback.ps1 -Runtime .\dist -Sample .\clip.mkv -Seconds 26 -WithInterface -ExpectedFrames 1440 -MinimumSubmissionFps 118 -MaximumP95FrameGapMs 16 -MaximumP95SyncMs 45
```

- For a clip of unknown length, omit `-ExpectedFrames` and use `-TraceFrames`. The result then covers only the observed interval. Extra redraws, deinterlacing and format changes can make simple count comparisons unsuitable.
- Compare the default `-Timing Keep` with `-Timing Auto` and `-Timing Device`. Try `-DirectGpu` and `-LowMemory` independently, or use `-Software` to disable hardware decoding. Use `-Rate 1` to test real-time playback.
- Use `-MaximumSteadyFrameGapMs` and `-MaximumSyncMs` to reject even one excessive steady gap or sampled clock error. The clock samples do not cover every frame. The trace stays under `local/measurements` and is excluded from version control.

### Android playback

Use a disposable emulator with the debug application and test APK installed. Select only the test emulator. This example uses PowerShell with FFmpeg and the Android platform tools on the path. It generates two six-second AVC clips with silent AAC and copies them into the app's private test directory.

```powershell
$device = 'emulator-5554'
adb -s $device shell run-as org.openplayer.next mkdir -p files/OPFrames
foreach ($fps in 60,120) {
    ffmpeg -f lavfi -i "testsrc2=size=640x360:rate=$fps" -f lavfi -i anullsrc=r=48000:cl=stereo -t 6 -c:v libx264 -threads 2 -preset veryfast -pix_fmt yuv420p -crf 24 -c:a aac -b:a 96k -movflags +faststart "$fps.mp4"
    adb -s $device push "$fps.mp4" "/data/local/tmp/op-$fps.mp4"
    adb -s $device shell run-as org.openplayer.next cp "/data/local/tmp/op-$fps.mp4" "files/OPFrames/$fps.mp4"
}
adb -s $device shell am instrument -w -e frames OPFrames -e class org.openplayer.app.DeviceTest#sourceFrameTiming org.openplayer.next.test/androidx.test.runner.AndroidJUnitRunner
adb -s $device logcat -d -s OpenPlayerTest:I '*:S'
```

The test checks every media timestamp against its expected presentation time with a tolerance of two microseconds for these constant-rate fixtures. It verifies decoder counters and audio output, then logs callback spacing and display mode. Pass `-e maxSteadyGapMs 50` before `-e class` to impose an example 50 ms maximum interval after the first second. Use a threshold appropriate to the fixture and device. The [other tests](../android/app/src/androidTest/java/org/openplayer/app/) cover local files, settings and room pairing. Some require separate fixtures.
