# Local sharing

Choose **Watch Party** to watch one file together or **Local Server** to let guests browse a selection and control their own playback. Either mode accepts up to six guests. Keep all devices on the same trusted private IPv4 subnet. An internet connection, account and hosted relay are unnecessary. Each guest consumes bandwidth on the local network as it reads the file. Every guest needs a decoder capable of playing the chosen file.

## Watch Party

On the host, select a title and open **Share → Watch Party**. Choose **Watch only** or **Group chat**, then **Host this video** or **Host this audio**. On a guest, open **Share → Watch Party**. Match the room name if more than one appears, then enter the eight-digit code shown on the host and select **Join**. No camera, QR scan, IP address or copied invitation is needed.

Each code can pair one guest. It expires in five minutes or after five failed pairing attempts. **New pairing code** immediately replaces the previous code. Devices that already joined remain connected. To disconnect everyone, choose **Stop sharing** or close the player.

The host starts with sole control of playback. To share play, pause and seeking, match a temporary number in **Connected devices** to **This device** on the guest screen. Choose **Share controls** on that row. **Stop sharing controls** takes effect at the host immediately and cancels queued requests. Disconnecting clears the grant. Guests keep their own picture size, volume, audio tracks and embedded subtitles. The host retains control of speed and room membership. The session shares the selected file only. Other files in the host’s folder, including attached subtitle files, are outside the shared stream.

## Local Server

Open **Share → Local Share**. Choose **Share a movie** for a single file or **Share a folder** to select from a media folder. Windows uses a local folder picker. Android uses the system document tree picker and needs a provider that exposes readable, seekable files. A device or TV without a compatible picker may only be able to join.

Review the thumbnails, titles and folder labels. To narrow the selection, choose **Only this file** or remove individual tiles with **×** or an upward swipe. Then choose **Start sharing**. Choose a smaller folder if the selection exceeds 128 files. The host opens the approved files for reading. Files copied into a folder later are never added automatically.

### Manage a running server

- **Add folder** shows the proposed files before anyone else can see them. Choose **Share folder** to make those files available to every paired guest, or **Cancel** to discard the selection.
- **Remove** withdraws a folder without deleting the originals. Removing the last folder stops the server.
- In **Connected devices**, match the temporary device number with the number shown on the guest. Use **Disconnect → Disconnect now** to revoke that guest’s access. Other guests remain connected.
- **Cancel code** invalidates an unused code. **New pairing code** creates a fresh invitation. Neither action removes a paired device.
- **Stop sharing** ends all connections and releases the shared files.

### Watch independently

On the guest, open **Share → Local Share → Find a server**. Choose the matching room, enter the host’s eight-digit pairing code and select **Connect**. Search by title or folder, then choose a file. Each guest can pause, skip ten seconds in either direction, seek, change speed and select available audio and subtitle tracks independently. Open **Shared files** to browse during playback, or use **Previous file** and **Next file** in **Playback info**. Closing a video returns to the shared catalogue. **Disconnect** leaves the session.

A paired guest can request any portion of every listed file. The catalogue includes display titles, relative folder labels, sizes and the audio-only flag. Labels may identify people or projects. Review them before sharing. The guest receives no absolute paths, file browser, write endpoint or access to other library entries.

## If a room is missing

- Confirm the host is still sharing and both devices are on the same Wi-Fi. Wait for **Refresh** to become available, then scan again.
- The network must allow local multicast and direct peer connections. Guest Wi-Fi, isolated access points, VPN routing and host firewalls can prevent discovery or playback. Use a trusted network that permits communication between devices. No port forwarding is needed.
- Review local network permissions for OPEN PLAYER. On Android the app holds a Wi-Fi multicast lock while scanning or advertising, then releases it.
- If the code has expired or was used by another guest, request a new one. A disconnected guest must pair again. If playback repeatedly buffers, check the available Wi-Fi throughput and local decoder support.

## Start at a specific time

During playback, **Moments** captures the current timestamp without starting a room or interrupting playback. Select **Share with room** to pause at that point and open Watch Party. Once guests have joined, press **Play**. The same action in an existing room pauses the group at a new point using the current connections. The time sets the room clock. It does not limit access to a clip.

## What runs on the network

The host listens on one selected private interface and an ephemeral port. Watch Party uses `_openplayer._tcp.local.` and Local Server uses `_op-library._tcp.local.`. An mDNS record contains a random room identifier, service version and local endpoint. A Cast sender may also advertise a generic audio-only or video mode for a nearby icon, not for pairing or playback decisions. It excludes the title, file path and pairing code. Guest discovery runs on demand for about 2.4 seconds. Room names are public to peers on the network and serve only as a selection aid.

The eight-digit code is used for an OPAQUE exchange with Argon2id. The host creates a transient registration record locally. A successful exchange supplies a fresh key to a Noise handshake that transfers the two ephemeral Ed25519 certificates. Rustls then requires client and server certificates for both application connections. Both ends check the paired leaf certificate. This build selects TLS 1.3, X25519 and ChaCha20-Poly1305. It uses classical key exchange.

The Tokio and Axum server exposes two routes per mode inside mutual TLS. Each mode rejects the other mode’s routes.

| Route | Purpose | Bounds |
| --- | --- | --- |
| `/sync` | A secure WebSocket sends the title, file size and `audioOnly` flag after pairing, then reports the host playback clock. | One active clock per paired guest. Each guest requests updates about every 400 ms. |
| `/video` | HTTPS GET and HEAD for the selected audio or video file. A GET with one valid byte range returns 206. Invalid ranges on GET return 416. | Only peers with an active clock can read. The host reads up to 120 KiB at a time. Each guest reader caches up to 480 KiB per request. |
| `/session` | A Local Server WebSocket supplies the reviewed catalogue and checks that the guest remains connected. | One session per paired guest. Up to 128 entries. |
| `/media/{id}` | HTTPS GET and HEAD for a listed file with the same byte-range rules. | Requires an active Local Server session and a valid numeric ID from its catalogue. |

The host reads the original file in bounded chunks and sends them through rustls. The host sends original media bytes. No endpoint accepts a guest-supplied path. Watch Party checks each transport request against the active grant for the authenticated control socket. Local Server guests control separate decoders and never send transport commands to the host.

## Trust and lifetime

- A successful pairing authorizes access to the **entire selected file** in Watch Party or **every reviewed file** in Local Server, including embedded tracks. A guest can retain data already received. Ending the session prevents future reads.
- Room keys and pairing codes are ephemeral. The app uses zeroizing storage for its code and key buffers. The interface, operating system and cryptographic libraries can create additional transient copies. The code is displayed on the host and should be kept private.
- Pairing authenticates the holder of the code for this room. There is no permanent device identity, account recovery or public directory.
- This implementation has local integration tests. It has not undergone an independent security audit.
