# Supported features

## Library and details

- Windows x64, Android phones and tablets, and Android TV share the bundled React interface. A native fallback handles basic playback when the WebView cannot start.
- Files and folders are selected locally. Optional device scans look for movie or episode names and ignore common camera, recording and messaging folders. Filenames and durations can be ambiguous.
- The library groups episodes into seasons, stores resume progress and custom playlists in SQLite. A local still is chosen for each title. Windows and TV can choose a crop around a face in a scene. To choose the lead or a different frame, use **Playback info → Controls → Use this scene as series artwork**. **More options** restores automatic framing.
- Home and the title page offer short previews with independent sound control. Preview activity does not replace a saved playback position. Opening a language menu pauses the preview. Closing it can resume an earlier preview while the artwork is in view. Selecting a track before a preview starts leaves playback stopped. Returning to a visible title after scrolling can restart its sample. Cached artwork and a bounded set of title details stay available across navigation.
- By default, artwork comes from local frames and supported Windows image files beside a video. The optional online setting requests metadata from Cinemeta, artwork from MetaHub, and cast credits and portraits from Wikidata and Wikimedia Commons for a matched title. Missing fields are omitted. The local library and playback work offline.
- **Fix title match** accepts 7 to 12 digits, with or without an initial `tt`. The app saves the ID locally for a single movie or for all current and future episodes grouped as the same series. The data provider must return the requested ID and the correct media type before the app uses its details. Coverage varies by title and language.

## Home and autoplay

Home uses genres from matched title details when online lookup is enabled. Each title appears in a single genre row, using the first available catalogue genre. Its details retain all genres. Missing categories stay under Local. Saved streams also appear in a separate Stream row, including titles that have no genre or artwork. The device keeps a separate index of verified title IDs, genres and dates and up to 48 MiB of poster, backdrop and title artwork. Disabling online details clears this index and its images. A manual title correction or removal invalidates the affected entry. The genre switch controls presentation separately from the Play next movie switch.

Playback compares film titles, including part numbers, before looking for a shared genre. It uses release dates when known and the filename year as a fallback. It does not guess the order of unrelated films released in the same year. A candidate starts from the beginning at the end of the current movie. Playlists, repeat modes, shared streams, previews and episode order take precedence.

## Local playlists

Pick individual music or spoken audio files, such as MP3, WAV, FLAC, M4A or Opus, for the Audio shelf. The player uses the same local playback controls and library as video. Support for a particular audio stream depends on the decoder. Audio files are excluded from movie lookups and automatic video scans.

The play queue and up to 48 named lists are stored on the device. Each can contain up to 256 distinct library items. Selecting **Play all** or **Play from here** activates list order. Starting a title directly restores normal episode order. **Play next episode** also controls automatic advance through a playlist. Removing an item from a list leaves the local file intact.

Windows accepts up to 16 UTF-8 M3U, M3U8 or PLS files at a time through the file picker. Dropping an individual list into the app also works. Each list must be on a local drive and fit within 512 KiB, 2,048 lines and 256 entries. Each line can use up to 4,096 bytes.

Use relative paths to files in the playlist folder or its subfolders. Each path can have up to 16 parts including the filename. The importer skips duplicate and unsupported entries. Remote URLs, absolute paths, parent traversal, linked folders, nested lists and streaming manifests are excluded. Automatic scans never follow a playlist.

## Native playback

| Area | Windows | Android and Android TV |
| --- | --- | --- |
| Video | libmpv and FFmpeg with D3D11VA preference, automatic fallbacks or software decoding | Media3 with MediaCodec, SurfaceView, decoder fallback and a software-first option |
| Audio | Automatic output, stereo, mono, surround limits and compatible HDMI passthrough | Platform audio plus FFmpeg extension, channel limits and device-dependent spatial playback |
| Captions | Embedded tracks and attached files, sync, language, size, style and text encoding controls | Embedded tracks and supported local subtitle files, sync, language, size and styling |
| Controls | Keyboard, mouse, seeking and thumbnails, sharing from the current time, frame step and snapshots | Touch or remote navigation, sharing from the current time, thumbnails and snapshots on compatible devices |
| Power and memory | Low memory mode, bounded artwork work and reduced updates while controls are hidden | Low memory mode, bounded artwork cache, hardware surfaces and refresh-rate matching on compatible displays |

For a file containing several embedded video streams, **Playback info → Video track** changes the active picture for this session. A track switch can require the decoder to reconfigure. Cover images are excluded. This menu is separate from audio and subtitle selection.

Pre-play inspection reads local track metadata. The compact menu lists only detected tracks and supported preferences. Channel counts, bitrate and accessibility labels depend on the container. Extra tracks found by the decoder can appear after playback starts. Choosing tracks on a title page saves a setting for the displayed file. A different episode may have a different set of tracks.

The timeline can show seek thumbnails for local videos up to 1,920 pixels wide and 1,080 pixels high. Low memory mode and guest playback disable these thumbnails.

4K, 8K, high frame rates, Dolby Vision, HDR10+, Atmos and channel routing depend on file profile, decoder, graphics path, operating system and physical output. **Playback info** reports available source and output information. A source tag cannot establish what a display or audio receiver actually presents.

### Chapters, timing and bookmarks

- On Android, the player reads supported local MP4 and Matroska chapter tables after playback starts. It checks bounded metadata, including referenced QuickTime chapter tracks. Complex edits, ordered or linked chapters and sources that cannot seek may have no chapter controls. A labelled intro, recap or closing chapter can trigger a skip or credits prompt.
- **Playback tools** keeps up to 256 positions per file. A–B repeat starts at A, retains the pause state and requires a gap of at least 500 ms. The active range ends on an outside seek, a file change or a room share. Exact loop boundaries depend on timestamps, seek precision and decoder buffering.
- Audio and subtitle sync controls offer 50 ms steps. Where available, mark a pair of corresponding cues during playback to estimate the offset. The estimate follows the media clock and includes the viewer’s reaction time.

## Frame timing

**Keep every frame** is the default for full playback. The Windows engine uses source timestamps and disables late-frame discards. Android disables late input rejection, late output drops and skips for consecutive frames scheduled at the same refresh. Both keep the chosen speed, original resolution and timestamps. A seek may still discard data before the chosen position. A missing output surface, a damaged stream, decoder limitations and the OS compositor can all affect what reaches a screen.

**Auto sync** allows late pictures to be skipped. On Windows it enables renderer recovery when the picture is more than 45 ms behind the sound. Normal timing resumes after the clocks stay within 16 ms for 600 ms. For a struggling UHD stream, the renderer can reduce scaling work for that file. **Device default** uses the engine's normal frame policy. Android requests a matching refresh rate at the current display resolution if a compatible mode exists.

Windows checks the rate reported by the media tracks before starting the decoder. On an SDR desktop, a high frame rate or the 2× gesture can exceed the refresh rate. For these files, **Keep every frame** and **Auto sync** can use a Direct3D presentation path that avoids waiting for desktop refresh on every submission. Ordinary films on a 60 Hz screen, unknown outputs and HDR desktops retain the default presentation path. The [Windows output description](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_6/ns-dxgi1_6-dxgi_output_desc1) gives the active colour space independently of bit depth. Moving the window between displays during playback does not rerun this startup check.

For Windows, the **Direct GPU** decoder option asks Direct3D 11 to sample decoder surfaces without an extra GPU copy. The default is **Auto** for driver compatibility. Neither mode changes the physical refresh rate. [Playback measurements](validation.md) distinguish renderer submissions, clock alignment and physical display limits.

## Picture and presentation

The interface supports five appearance modes and a local accent colour, text size, corner and motion preference. During playback controls retain contrast over the picture. The preview speaker controls only sample audio. Movie and finale suggestions come from the local library and require an explicit selection. A labelled closing chapter can move the video into a smaller viewing area. Without a label, the picture stays full size unless the viewer asks for suggestions.

Crop, flip and rotation options are applied by the native renderer. A video effect can require extra GPU memory. Test a single change at a time on devices near their decoding limit.

Windows and Android share the same four-neighbour spatial filter for optional grain reduction and edge enhancement. The app combines both in one pass through the active renderer. This adds GPU work and can affect battery life, thermal limits or HDR processing. Both settings default to off. They do not change resolution, generate frames or remove audio noise. The Android player can retry without the pass after an effect failure. The Windows runtime needs GLSL hook support.

**Advanced brightness** adds a sun button for video. The compact control changes the picture for the current playback session. At 100% the brightness adjustment leaves the picture unchanged. Reset returns to that level. The optional shadow, highlight, contrast and HDR settings stay in Picture. Changing picture brightness does not change the screen’s hardware limits or rewrite the file.

## Listening on headphones and speakers

**Boost sound** raises the upper limit for decoded audio to 200%. At 100% this control leaves the samples unchanged. Above 100% it applies gain without adding a compressor. Peaks that exceed the available range can distort. Encoded passthrough uses the original signal. Choose a lower volume if the sound breaks up.

The graphic equalizer has ten bands and a preamp adjustable from −12 to +12 dB. Windows offers channel selection, compression and volume normalization. The custom Android equalizer processes decoded 16-bit PCM. Encoded passthrough bypasses effects. Boosting several bands can cause clipping, so reduce the preamp if the sound distorts.

On mobile Android and Windows laptops, **Fixed** creates a stereo headphone mix from the decoded channels using per-speaker timing and gain. **Head tracking** adjusts the mix for horizontal head rotation. Android tries an accessible headset tracking sensor. Both platforms can take yaw from a local [OpenTrack UDP sender](https://github.com/opentrack/opentrack/wiki/UDP-Protocol) on the same device at `127.0.0.1:4242`. The player never opens the camera. If updates stop for 400 ms, the sound returns to the fixed position. The app cannot infer head movement without a sensor or a local sender.

Android TV uses speaker routing and offers stereo, up to 5.1, up to 7.1 and compatible HDMI passthrough. Supported encoded audio can reach an external receiver. Available channels depend on the original track and output route. The headphone mix does not reconstruct object metadata from decoded channels.

## Local sessions

Choose **Share → Watch Party** on a title to share a single seekable video or audio file. During playback, **Moments** lets you start a room or pause the current room at the captured time. Guests can change the room clock only after the host grants that device permission for the current session. The guest discovers rooms on the same private IPv4 subnet and enters a one-use code. A room accepts up to six guests. Discovery advertises an ephemeral identifier and a local service endpoint. The host sends the title, file size and audio-only flag after pairing. Private storage paths remain on the host.

The host runs an on-demand local server for encrypted file ranges and playback timing. A guest can read the complete selected file during the session.

## Cast

Select **Cast** beside **More options** on a local title or in the player and pair another OPEN PLAYER on the same Wi-Fi. Cast shares one original file and its starting position. Each viewer can change tracks, seek, pause or resume independently. The sender can watch a different video while keeping the app open. Use **Watch here** to return to the shared file or **Sync with Device** to follow one receiver without moving its playhead. The receiver can listen to audio only, which still transfers the original file. The **Mirror this screen** shortcut uses the operating system’s display controls where available. Cast uses the same guest permissions as Local Server. The receiving device needs to support the source format.

## Local Server

Open **Share → Local Share** on Home. The three connected circles open sharing options. The plus button opens the file menu.

Choose one file or review up to 128 readable files from selected folders before sharing. Paired guests can browse, search and play these files independently. During a session the host can review and share another folder, remove a folder, cancel an unused code or disconnect a single device. Removing the last folder ends the session. Each guest receives the displayed media titles, relative folder labels, file sizes and media types. File paths and the host’s library database remain on the host.

Cast, Local Server and Watch Party use the same pairing and encrypted transport. Only one mode can be active at a time. See [local sharing](watch-party.md) for requirements and limits.

## Stream

Open a local .torrent file or a public magnet in Stream. The reader supports BitTorrent v1, v2 and hybrid metadata. For a private tracker, open its original .torrent file. Web pages, sign-in flows and adaptive playlists are outside the supported formats.

**Settings → Stream → Proxy only** is off by default. Turn it on to block direct access on this device for new and saved torrents. The choice persists when you restart the app. If you turn it off, direct playback still requires fresh consent for each session.

A trusted HTTPS CONNECT proxy is required for URL playback. The app verifies its certificate and sends the destination hostname through the tunnel. A proxy can refuse ports other than 443. Local .torrent files and magnets offer **Allow once** for trackers and peers. This exception permits direct TCP and µTP peers and HTTP, HTTPS or UDP trackers for that torrent only. Public torrents can also discover peers through read-only DHT lookups, peer exchange and address hints in magnets. Trackers, peers and DHT nodes can see your public IP and torrent identifier. The protected route disables UDP and DHT. Peer addresses received through a protected connection still require the same proxy. Web seeds always require the proxy. **Cancel** does not grant access.

Opening a local .torrent file reads its video list without a network request. Magnets request up to four metadata blocks at a time and verify the complete result against the info hash. Each block has its own timeout within the overall opening limit. The peer that supplied the metadata can be tried first for playback on the same network route. Its address is never stored in history.

The reader considers up to 40 trackers and queries up to six concurrently per swarm. Hybrid torrents can use either swarm. A slow or unresponsive tracker does not block responses from the others. At startup it can try up to 12 peers while limiting active piece transfers to eight. Up to three peers can wait 32 seconds for an upload slot while other connections rotate after six seconds. With the BitTorrent Fast Extension, a peer can offer individual pieces before opening a full slot. HTTP trackers can also supply IPv6 peers for TCP connections. During direct playback a slow TCP handshake can race a [µTP connection](https://github.com/ikatson/librqbit-utp). On the protected route UDP is disabled. If a piece needed for playback is late, one spare peer can request it within the memory budget.

Repeated requests for the same torrent and video within a playback session share the verified cache. Switching videos stops the previous network worker before opening a new one. A seek takes priority over sequential read-ahead. The reader can cancel obsolete requests and keep the peer connection open.

The reader measures data delivery while requests are active. It adjusts the number of outstanding ranges and the amount of data read ahead. The RAM cache targets 24 MiB, or 8 MiB in low memory mode. With RAM cache off, the reader still needs one working piece. Decoder and transport buffers are separate. The optional disk cache keeps up to 128 MiB of encrypted chunks in a temporary file for the current session. It is off by default. Short interruptions retry the same route. A retry never grants direct access. Playback keeps the original file quality. Sources serving a whole file without ranges require a stable length for large videos. Seeking may require a new transfer and a long wait.

The picker accepts metadata up to 4 MiB, pieces from 16 KiB to 16 MiB and up to 512 videos. Nested files and HTTP or HTTPS web seeds are supported. The client checks complete pieces against v1 hashes or the v2 file tree before returning bytes for the chosen file. A boundary piece can include part of a neighbouring file. A matching hash does not establish the publisher's identity. The app does not seed files or announce itself as a DHT source.

Playback depends on peers providing the video pieces and, when needed, the v2 hashes. Progress messages distinguish peer discovery, waiting for data and verification. Reopening a title requires its network route to be authorised again. The online title setting and a saved HTTPS proxy are both required for new stream metadata and artwork. During playback the app can save a small protected still for that title, even without a proxy. Movies, Shows and Stream history can reuse it after a restart without connecting to any peer. Low memory mode skips capture. The Home banner requires a matched poster and title details for streams. Stream titles do not autoplay previews.

Selecting Play stores a protected source reference. Reopening a URL checks its length and first block. Expired links and unavailable peers can prevent playback. After initial playback, the details page can show available languages. Online title details use the same optional providers as local items. For an ambiguous title, use **More options → Fix title match**.

## Current limits

The C header in the Rust source directory exposes the Rust catalog interface for future integration. Native macOS, iOS, tvOS and Linux applications are not packaged. Files protected by external DRM, every possible codec or container, and guaranteed zero-drop playback are outside the tested coverage. The player does not include movies or provide a streaming service.
