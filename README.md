# OPEN PLAYER

A video player for movies and shows on Windows, Android and Android TV.

[Downloads](#downloads) · [First steps](#first-steps) · [Audio](#audio-enhancement) · [Stream](#stream) · [Cast](#cast) · [Local Server](#local-server) · [Watch Party](#watch-party) · [Privacy](#privacy-and-permissions) · [Playback controls](#playback-controls) · [Build](#build) · [Contribute](docs/CONTRIBUTING.md)

## Downloads

[Website and screenshots](https://open-player-wd.vercel.app/) · [Build from source](#build) · [Device support](docs/scope.md) · [Playback measurements](docs/validation.md)

| Platform | Download |
| --- | --- |
| Windows x64 | [Standalone EXE](https://github.com/PraveenWD/OpenPlayer-Public/releases/download/1.0.0/OpenPlayer-Windows-x64.exe) |
| Android 7+ phones and tablets | [Mobile APK](https://github.com/PraveenWD/OpenPlayer-Public/releases/download/1.0.0/OpenPlayer-Android-Mobile.apk) |
| Android TV 7+ | [TV APK](https://github.com/PraveenWD/OpenPlayer-Public/releases/download/1.0.0/OpenPlayer-Android-TV.apk) |

[SHA-256 checksums](https://github.com/PraveenWD/OpenPlayer-Public/releases/download/1.0.0/SHA256SUMS.txt) · [Release notes](https://github.com/PraveenWD/OpenPlayer-Public/releases/tag/1.0.0)

The first public release is tagged 1.0.0. The application retains its existing internal version 2.0.1 (Android version code 51).

**Installing on Android.** Look for **Open Player** in the launcher. The app uses its own application ID (`org.openplayer.next`) and signing certificate. It installs alongside earlier releases. The earlier app keeps its library, settings and history. Grant access and add your media in the new app. You can keep both installed.

The full interface uses WebView2 on Windows and Android System WebView on Android. The app bundles the interface and plays video through the device’s native video surface. Basic playback remains available if the interface cannot start.

<details>
<summary>Verify your download</summary>

Compare the SHA-256 hash of Windows Setup with its `.exe.sha256` file. For the player EXE, portable ZIP or any APK, use the matching entry in `SHA256SUMS.txt`. Run this command in the download folder, replacing the filename for other packages.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\OpenPlayer-Windows-x64-Setup.exe
```

Both Android packages use the same signing certificate. With Android SDK Build Tools installed, run `apksigner verify --print-certs OpenPlayer-Android-Mobile.apk` and compare the signer certificate SHA-256 digest with this fingerprint.

```text
bb419bdd1466d120fbf52ba8120f07055e345e7205ad452314a2167f37371c38
```

</details>

## First steps

An empty Home screen shows **No video**. Choose **Find videos** to scan the device, **Search videos** to browse files, or **Stream** to open a link or torrent. Available actions depend on the device. Titles without artwork get an orange card with the player logo and the title. A matching poster replaces the card when it becomes available. Refreshing the library keeps covers that are already visible.

1. **Add a file.** Select **+** beside **Cast**, then **Open video or audio** or **Add folder**. Available choices depend on the device’s file picker. For a link or torrent, select **Stream** in the navigation bar.
2. **Find a show.** Files named `Sample.S01E01.mkv` and `Sample.S01E02.mkv` appear together in episode order. Search matches titles in your library. Pick up from **Continue Watching** or build a custom playlist.
3. **Choose a track.** Open **More Info** and select **Audio languages** or **Subtitles**. Both controls sit near Play or Resume, above the episode list for shows. Each control opens its own list. The app saves your choice for that file without starting playback. **Automatic** uses your language preferences. **Off** hides subtitles.
4. **Play or resume.** Hold the picture for 2× speed and release to restore the previous speed and play state. The Cinema controls show both track lists side by side under **Audio & Subtitles** during landscape playback. If a file contains multiple video tracks, use **Playback info → Controls → Video track** to change the picture.

On Android, choose **Find videos** at the first prompt to scan the device or **Not now** to pick files yourself. On a phone you can also swipe down to dismiss the prompt. To scan later, use **Settings → Find movies & series**. If a scan misses a title, open the file directly.

On phones, **Search** and **Settings** open from the bottom bar. With a featured title on Home, look for **Share** above Play. Scroll past the title to bring Share back to the top bar.

On Android phones and tablets, full playback uses landscape. Closing the player restores the library orientation. If the system keeps the app in a portrait window, the controls and video share a centred landscape area.

### Refresh your library

Choose **+ → Refresh library**, or search for **Refresh library** in Settings. On Windows you can also press **F5** while browsing. This checks the existing catalogue for videos removed outside the app and updates the shelves, history and playlists. It never deletes a media file. To add new videos, use **Add folder** or **Find movies & series**.

The check keeps uncertain entries, including disconnected drives, unavailable folders and files with expired permission. On Android, a complete scan needs the original folder grant or full video access on a mounted volume. Older entries without a known storage volume can be checked after the app has seen them on that volume. To remove a single unavailable title, choose **More options → Remove from library**.

**Home → Continue Watching** keeps your place. Choose **×** on a card to hide it. Your file and resume point stay on the device. Watching it again brings the card back. Movies and episode details show their own progress. Stream history keeps saved sources so you can reopen them.

If a title has no artwork or credits to display, **Recommend** appears below its controls. Use **Info** to open a title or **Watch** to play it. On a populated title page, select **More** to replace the credits with an episode-style strip of **Movies** and **Series**. Select **Details** to return. Each series appears once. The current title and empty rows stay hidden.

**Settings → Manage files → Clear library** removes titles, saved streams, playback progress and playlist entries from OPEN PLAYER on this device. Confirm **Clear library** to continue. Your media files stay on the device. Automatic scanning at launch turns off so the library stays empty until you add media or start a scan.

### Audio and playlists

- Open individual audio files to add them to the **Audio** shelf. Folder and device scans look for videos.
- On an audio receiver, open **Audio quality** to choose **Bloom**, **Silk**, **Orbit** or **Still**. You can also set **Settings → Audio → Audio visual**. The animation follows playback. It uses no microphone and leaves the audio unchanged.
- After adding a file, open **+ → Playlists** or **Browse → Playlists**. Build the **Play queue** or save a named list. You can move items, shuffle the remaining order or repeat a list. Select **Play all** to start. If the current file belongs to a list, open **Playback info → Controls → Playlists**, select that list and choose **Play from here**.
- On Windows, open or drop a local `.m3u`, `.m3u8` or `.pls` file. Use UTF-8 and paths relative to the playlist folder, such as `Season 1/Sample.S01E01.mkv`. The list appears under **Playlists**. [Import limits](docs/scope.md#local-playlists)

### Episodes and credits

With **Play next episode** enabled, a countdown appears during the last ten seconds of an episode or the last fifth of a shorter clip. **Next Episode** and automatic advance start the next file at the beginning. Choose **Watch Credits** to cancel automatic advance for that episode.

**Settings → Home → Group by genre** places each title in its first known genre. Details still lists all genres. Matched streams appear in the same rows with a small **Stream** badge. Unmatched titles go in **Local**. Turn grouping off to browse one Local row.

**Settings → Playback → Play next movie** starts the next release in the same film series when the names match, then a newer movie with a shared genre. Dates come from available title details or the year in the filename. If there is no clear next release, the player stops. Use **Watch Credits** to stay on the current movie.

At the end of a film or series, replay the title, restart a series or choose another local title. **More to watch** keeps the credits playing in a smaller window. Select the video to restore it. A recognised closing chapter can open this view automatically.

### Previews and artwork

- Pause on a featured title or open **More Info** for a short preview. Use the speaker to mute previews independently of playback. **Settings → Library** contains **Autoplay previews** and **Preview sound**. Low memory mode and reduced motion can prevent autoplay.
- The library cleans recognised release filenames for display. For example, `Coast_2026_Tamil_TRUE_WEB-DL_1080p_AVC.mkv` appears as **Coast 2026**. The original filename stays unchanged.
- Posters work offline without an account or API key. For a movie named `Coast.mkv`, place `Coast-poster.jpg` or `Coast.cover.png` beside it. On Android, add the containing folder through the local storage picker so the app can read the matching image. Windows can also read `Coast-fanart.jpg` and `Coast-logo.png`.
- Without a matching file, OPEN PLAYER looks for embedded artwork in supported containers, then chooses a local video frame. If no image can be decoded, a title cover keeps the video identifiable. **Clear thumbnail cache** removes generated thumbnails.
- **Online title details** is optional. It can add posters, stories, cast, directors, writers and ratings. Adding the year to a filename helps distinguish remakes. Availability varies by title. OPEN PLAYER keeps the matched genre and a limited cache of artwork on this device. You can still see saved covers when offline. Turn off **Online title details** to clear saved matches and their artwork.

### Correct a missing or incorrect poster

Open **More options → Fix title match**. Enable **Online title details** if needed. Enter an IMDb ID such as `tt0816692`, paste the digits or paste an IMDb title link. Choose **Use this ID**. For a series, choose the show's title ID. The correction applies to all its episodes.

Only the title ID is extracted from a pasted link. Its artwork can load independently of the synopsis. Use **Retry this ID** to try again after a network interruption, or **Use automatic matching** to remove a correction. The original video and watch position stay intact.

## Audio enhancement

In **Settings → Audio → Audio enhancement**, choose a preset and reopen the video. Start with the volume low. **Quiet recordings** can raise very soft passages considerably. **Clear dialogue** brings speech forward, **Night listening** reduces the difference between soft and loud scenes, and **Studio surround** adds bass, detail and stereo depth.

Noise reduction, the 50 or 60 Hz hum filter, click repair and stereo width also have individual controls. Leave them at their defaults with the preset **Off** to keep the original sound. Processing runs on the device and leaves the source file intact. HDMI passthrough bypasses these effects. Enhancing a recording cannot recreate missing speech or add original object-based audio metadata.

## Stream

To use a proxy, open **Settings → Stream → HTTPS proxy** and enter an HTTPS proxy you trust. Sign-in is optional. The proxy must support CONNECT to the destination. OPEN PLAYER does not provide or choose a proxy.

- Open **Stream** from the navigation bar. Paste a magnet link or choose a local **.torrent** file.
- **Torrents** support v1, v2 and hybrid files and public magnets. Opening a local .torrent file lists its videos offline. A magnet needs a reachable peer to provide its file list.
- **Proxy only** blocks direct torrent connections and hides **Allow once**. Turn it on in **Settings → Stream** to require your saved proxy, including when reopening a saved stream. Without a proxy you can still view the file list of a local .torrent.
- **Allow once** lets the selected torrent contact trackers and peers directly for this session. Public torrents can also use DHT and peer exchange. Other participants can see your public IP and the torrent ID. **Cancel** keeps direct access blocked. The app never switches automatically or saves the permission. Video links and web seeds still require a proxy. Playback needs a source with the requested pieces.

Use media you have permission to access. **Stream history → Continue** resumes a saved title. If the saved route cannot reach a torrent, review the selected video again. Direct access always requires a new confirmation. The **Stream** badge identifies it alongside local movies and shows. Swipe left to remove an entry and use **Undo** to restore it. Swipe right to select, or use **Select** for multiple entries. **× → Remove** also works with a remote. [Supported links and limits](docs/scope.md#stream)

The **Stream** row on Home lists videos you have played. **Settings → Stream** lets you choose how to buffer the next stream.

- **RAM cache** keeps upcoming chunks in memory. Switching it off reduces read-ahead. Playback still needs a small working buffer.
- **Disk cache** is off by default. Turn it on to reuse up to 128 MiB of recent encrypted chunks when seeking back in the same session. Closing the stream clears this temporary file.
- Seeking prioritizes the requested position. Playback retries short interruptions on the same route. It can still pause if the connection or available peers cannot supply video fast enough.

Stream cards can show a small still from playback after the app restarts. It stays protected on this device. **Clear thumbnail cache** also clears saved stills. The Home banner uses only matched streams with a poster and title details. Browsing a stream never starts a preview.

## Sharing over Wi-Fi

| Choose | What guests see | Who controls playback |
| --- | --- | --- |
| [Cast](#cast) | A local title or the active stream | Guests control their playback. The sender can follow one screen. |
| [Local Server](#local-server) | One file or a selection from approved folders | Each guest chooses a file, playback position, speed and available tracks. |
| [Watch Party](#watch-party) | The file or active stream the host is watching | The host can give individual guests control of play, pause and seeking. |

On Home, open **Share** to choose **Local Share** or **Watch Party**. On a movie page, the same share icon opens **Share this movie** with a preview and the movie name, alongside **Watch Party**. Review the title before starting. **Cast** has its own screen icon. Use one mode at a time on a trusted private network. Each device needs its own one-use pairing code.

On TV, enter all eight digits with the remote or the on-screen number pad. Include any leading zeros. A code expires after five minutes. Devices that already joined stay connected when a code expires or you request another code.

On Android, an active Cast, Local Share or Watch Party session can continue in the background. Use **Stop sharing** or **Disconnect** in the app or its sharing notification to end the connection. Keep both devices on the same Wi-Fi. Force-closing the app or losing the network can end the session.

## Cast

1. Open **Cast → Cast a title** on Home, choose **Cast** beside **More options** on a title, or select **Cast** during playback. Check the artwork and title, then choose **Start casting** on the right. The sender pauses when sharing starts. On Windows, for a supported local video, choose **Audio only** then **Share audio** to send the first audio track on demand without sending the original video. Movie audio-only sending is not available from Android or for torrent streams; an audio file can still be cast directly.
2. On the receiving device, open **Cast → Receive Cast**, choose a playback mode, select the room and enter the one-time code. The receiving device’s mode controls playback only. If the sender chose **Video & audio**, the paired device can still read the full media file even if it chooses **Audio only**.
3. Open **Casting** on the sender. Choose **Sync with Device** to follow one screen. With both devices updated, you can pause, skip forward or back, and seek from either side. If either side chose **Audio only**, the synced title plays sound on the receiver and stays muted on the sender. Leaving sync restores the sender’s previous volume. A pause made on the receiver stays in effect until you resume there. Choose **Watch independently** to use separate controls. Opening another local title on the sender leaves the receiver on the original title.
4. Select **Connect another screen** to pair an additional device. Keep the sender running until you select **Stop casting**.

**Device Cast** opens the system’s wireless display controls where available. Mirroring can share everything visible on the screen and needs a compatible display.

For audio-only playback, open **Audio quality** on the receiver. Choose **Bloom**, **Silk**, **Orbit** or **Still** for the visual. **More options** opens the other sound controls supported by that device. Sound settings apply on that receiver from the next playback.

For a stream, start playback on the sender and choose **Cast** or **Watch Party**. A saved stream asks you to open it first. The receiver reads the selected media over Wi-Fi. Keep the sender connected to the source. You can play a different local movie during independent casting. End the sharing session before starting another stream.

## Local Server

1. On a movie’s details page, select **Share → Share this movie**. Check the title and thumbnail in the single-file preview, then select **Start sharing**. To choose other files from Home, open **Share → Local Share** and select **Share a movie** or **Share a folder**.
2. Review the thumbnails. Choose **Only this file** to keep one title, or swipe up or select **×** to exclude a file. Check the remaining list before selecting **Start sharing**.
3. On the other device, choose **Share → Local Share → Find a server**. Select the matching room, enter the eight-digit code and choose **Connect**.
4. Search the shared titles or choose a folder. During playback, open **Shared files** to switch titles. Closing playback returns to the catalogue.
5. On the host, use **Add folder** to review another selection, or **Remove** to withdraw a folder. Under **Connected devices**, choose **Disconnect** to remove one guest. **Stop sharing** ends the session for everyone.

Review up to 128 files before sharing. Each guest can read the entire contents of every listed file. Sharing ends when the host stops the session. A guest may retain bytes already received. See [file selection and access limits](docs/watch-party.md#local-server).

A code expiring does not disconnect paired guests. While sharing, keep the app running and both devices connected. The display can turn off. Manual sleep, hibernation, network changes or Android power restrictions can interrupt a session.

## Watch Party

Share one local video, audio file or active stream with up to six guests on the same trusted Wi-Fi network. The host streams directly to guests on the same private IPv4 subnet. Each guest can read the full media file.

1. On the host, select a title and open **Share → Watch Party**, or choose **Watch Party** during stream playback. Select **Watch only** or **Group chat**, then choose **Host this video**, **Host this audio** or **Host this stream**.
2. On the guest, open **Share → Watch Party**. If you see several rooms, match the room name shown by the host.
3. Enter the host’s eight-digit code and select **Join**. Each code works once and expires after five minutes. Select **New pairing code** for another guest.
4. The host can choose **Connected devices → Share controls** for an individual device. That guest can play, pause and seek for the room until the host selects **Stop sharing controls**. Speed stays with the host. Volume, audio, captions and picture size are individual. To end the room, select **Stop sharing** or close the player.

**Group chat** runs on the same Wi-Fi without an internet connection. Everyone in the room can see messages, emoji and the built-in GIF reactions. The app keeps them in memory for the session.

To start at a specific point, open **Moments → Share with room**. The host pauses at the time captured when Moments opened. This also works in an existing room. Select **Play** when everyone is ready.

> **Share only with trusted guests.** Pairing grants access to the entire selected file, even when you start at a later time. Guests can keep data they have received. See [pairing, privacy and troubleshooting](docs/watch-party.md).

## Privacy and permissions

| Feature | What it uses |
| --- | --- |
| Local library | File locations, history, bookmarks, playlists and track choices stay on the device. Windows stores the catalogue in `%LOCALAPPDATA%\OpenPlayer\library.sqlite`. Android stores it in the app’s private storage. |
| Android scanning | Depending on the Android version, you can grant access to all videos or a selection. Granting access at the first **Find videos** prompt enables **Settings → Files → Scan at launch**. You can turn it off there. File picker access is separate. |
| Online title details | Off by default. For local videos, these services can see your IP. For saved streams, online title searches, artwork and credits require the saved HTTPS proxy, including after **Allow once**. Without a proxy, stream cards can still use cached covers and frames from playback. When enabled, Cinemeta receives cleaned titles and media types for visible cards. Wikidata can verify a limited set of same-year candidate IDs for local-script titles. Matched or manually entered identifiers can be used for details, MetaHub artwork and [Wikidata](https://www.wikidata.org/wiki/Wikidata:Licensing) cast and crew lookup. Wikimedia Commons supplies portraits and their credits. |
| Stream | Your proxy can see your IP and the destination host. Use HTTPS to protect link contents. Direct torrent access reveals your IP to the peers, trackers and DHT nodes you contact. Proxy settings and replay sources are encrypted with device protection. Titles and watch progress stay in the local catalogue. |
| Watch Party | Local discovery advertises a temporary room and network endpoint. The host shares the selected file with paired guests over encrypted connections. |
| Local Server | After pairing, guests receive titles, folder labels, media types and file sizes. Only the media shown in the host’s review list can be requested. |

Online descriptions, cast and IMDb ratings appear when available and the device is online. Find portrait credits under **Settings → Open-source licences → Cast images**. See [how to report a security issue privately](docs/SECURITY.md).

## Playback controls

Open **Playback info → Picture size** to choose **Fit**, **Fill** or **Stretch** for the current video on this device. **Fit** preserves the whole picture, **Fill** crops the edges, and **Stretch** changes the proportions. For a show, open **Episodes** and move across the thumbnail row to change episodes.

On Windows, click the timeline to seek. Start on the progress handle to drag continuously. A swipe across the picture leaves the position unchanged. Phones support dragging directly on the timeline.

Open **Playback info → Controls → Playback tools** to save a local bookmark or repeat a section. Mark a start, seek at least half a second ahead and mark the end. Use **Adjust** for fine steps. Seeking outside the section ends the repeat. **Sleep timer** keeps counting across episodes.

After a manual pause, the controls give way to the title and episode. Use **Hide controls after** to choose 1 to 10 seconds, or **Never**. When controls are hidden, pressing left or right skips ten seconds without opening them. **Moments**, **Playback speed** and the playback language menu open at the bottom. **Next Episode** appears only when another episode is available.

On a phone or tablet, tap the video to show or hide controls. Use the centre button to pause or resume. In **Settings → Auto pause**, choose which menus should pause playback. Moving the pointer only reveals controls. Closing a menu resumes only playback the app paused. A manual pause stays paused. Watch Party follows its shared clock.

**Picture-in-picture** is available only while a real video is playing or while
video or audio is being received from another device. It stays hidden on Home,
Settings, previews, and local audio. Returning from a floating player restores
the normal player without changing the library.

<details>
<summary>Windows keyboard shortcuts</summary>

| Keys | Action |
| --- | --- |
| `Ctrl+O`, `Ctrl+L`, `Ctrl+F` | Open a file, add a folder or search from the library |
| `Ctrl+P`, `Ctrl+B` | Open playlists or the current file’s playback tools |
| `,` | Open Settings from the library |
| `Space`, `Enter` on the picture | Play or pause |
| `F`, `F11` | Toggle full screen |
| `Esc` | Close an open panel, unlock the controls, leave full screen or stop playback in a window |
| `←`, `→` | Seek by the configured interval |
| `Shift+←`, `Shift+→` | Seek by three seconds |
| `Ctrl+←`, `Ctrl+→`, `Home` | Seek by a minute or return to the beginning |
| `Page Up`, `Page Down` | Jump back or forward by chapter |
| `N`, `P` | Play the next or previous item |
| `↑`, `↓`, `M` | Adjust volume or mute |
| `Ctrl+↑`, `Ctrl+↓` | Raise or lower volume by five points |
| `T` | Show elapsed time and duration |
| `Shift+B`, `V`, `Shift+V` | Cycle soundtracks, cycle subtitles or turn subtitles off |
| `Ctrl+T` | Go to a time in seconds or in a format such as `1:02:03` |
| `J`, `K` | Shift audio earlier or later by 50 ms |
| `G`, `H` | Shift subtitles earlier or later by 50 ms |
| `[`, `]`, `−`, `+` | Change playback speed by 0.1× or 0.25× |
| `=`, `Backspace` | Return to 1× |
| `E`, `.` | Advance one frame |
| `I`, `A`, `R` | Open playback info, audio or speed |
| `B` | Open Moments for a seekable file |
| `S` | Skip a marked intro or recap when prompted, otherwise open subtitles |

</details>

### Picture, sound and performance

- **Frame timing** starts on **Keep every frame**. If the picture falls behind the audio, choose **Auto sync** to let the player skip late frames. **Device default** restores the engine’s timing policy.
- **Low memory mode** limits buffering and artwork work and turns off automatic previews and seek thumbnails. It keeps the source resolution and playback speed.
- **Settings → Picture** contains **Video noise reduction** and **Video enhancement**. Both are off by default and share one extra GPU pass when enabled. Changes apply to the next video.
- **Settings → Picture → Advanced brightness** adds a sun button to the next video. Use the slider to adjust the current video from 0% to 200%. **Reset** returns to 100%. Extra controls for shadows, highlights, contrast and HDR stay in Settings.
- **Settings → Audio → Boost sound** lets the speaker slider reach 200% for quiet decoded tracks. Start at 100%. Strong peaks may clip above 100%. Encoded passthrough stays unchanged.
- **Settings → Audio → Equalizer** offers presets plus a preamp and ten bands from 31 Hz to 16 kHz. Changes apply to the next file. Passthrough skips audio processing.
- **Spatial audio** on Android phones and Windows laptops offers **Fixed** and **Head tracking** for headphones. Without a pose signal, tracking falls back to Fixed. On Android TV, **Surround sound** offers stereo, up to 5.1, up to 7.1 or compatible HDMI passthrough.
- **Appearance** includes Dark, Light, OLED Black, Monochrome and System. Adjust the accent colour, text size and corners. Choose **Animation speed** and **Smooth animations** separately from video speed. Display themes leave the video colours unchanged.

**Playback info → More details** shows available decoder, timing and output readings. A 60 Hz display can present at most 60 distinct pictures per second. High frame rates, 4K and 8K video, HDR and multichannel audio depend on the file, decoder and output hardware. See [supported features and limits](docs/scope.md) and [measured results](docs/validation.md).

## Build

Install stable Rust with Cargo, a C toolchain, Node.js 22 or newer and npm. On Windows, install the [Windows build tools](#windows-x64) first. Run the following commands from the repository root.

```sh
npm --prefix Ui ci
npm --prefix Ui run build
cargo test --locked --lib
```

### Windows x64

Use PowerShell 7, the MSVC Rust target, Visual Studio C++ build tools and the Windows SDK.

```powershell
.\scripts\Package-Windows.ps1
```

The script verifies pinned media libraries and writes `dist/OpenPlayer-Windows-x64.zip`. Use `-Offline` with previously cached dependencies and archives.

For the installer, install [Inno Setup 7](https://jrsoftware.org/inno-setup/downloads) and put `ISCC.exe` on your PATH. Add `-WithSetup` to the Windows build command to produce both downloads. If you already built the ZIP, package it separately with the command below. Use `-Compiler` to specify a compiler outside your PATH.

```powershell
.\scripts\Package-Setup.ps1
```

The installer and its SHA-256 file appear in `dist`. The installer uses the same executable, licences and notices as the portable package.

### Android and Android TV

Install JDK 17, Android SDK Platform 36, SDK Build Tools 36.0.0 and NDK 28.2.13676358. Set `ANDROID_HOME` to the Android SDK directory. Gradle builds the Rust core for all three supported architectures.

```powershell
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --locked
.\android\gradlew.bat --project-dir android assembleDebug lintDebug
```

The debug APK is in `android/app/build/outputs/apk/debug/`. Add `-Ptv` for the TV launcher. Both variants support Android 7.0 and newer. On macOS or Linux, use `./android/gradlew` in place of the Windows wrapper.

See [Contributing](docs/CONTRIBUTING.md) for the source layout, test commands, development runtime and package checks.

## Licence

The project source uses the [MIT licence](LICENSE). Third-party components and artwork have separate [notices and source links](NOTICE.md).
