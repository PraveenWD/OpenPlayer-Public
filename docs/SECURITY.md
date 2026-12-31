# Security and privacy

## Report a security problem

Contact a repository maintainer privately before posting details in a public issue, pull request or discussion. Use GitHub’s **Report a vulnerability** option if it is available on the repository.

Include the affected version and platform, the steps to reproduce the issue with a synthetic file and what data or access could be affected. For a sharing issue, say which device hosted the session and whether the guest had already paired.

Leave out real media, screenshots, raw logs, file paths, device identifiers, network addresses, pairing codes, credentials and signing material. If a code was disclosed, cancel it. If an unknown device may have joined, stop sharing and start a fresh session with trusted devices.

## Sharing boundaries

- **Watch Party** grants access to the entire selected file, including embedded tracks. The start time only sets the playback position.
- **Local Server** grants access to every approved file and its display information. Review folder labels and titles before sharing. A new folder becomes available to everyone connected when the host approves it.
- Ending a session stops future reads. A guest can retain bytes it has already received.

Read the [pairing and access model](watch-party.md) and [privacy and permissions](../README.md#privacy-and-permissions) before sharing sensitive media.

## Stream privacy

Video URLs and web seeds require a user-selected HTTPS proxy. The client validates the proxy certificate, passes the destination hostname over CONNECT and checks HTTPS origin certificates independently. The proxy can see your IP, the destination and traffic over unencrypted protocols. Only use a trusted provider. It must enforce public destinations for names it resolves. OPEN PLAYER never supplies a public proxy or automatically falls back to a direct connection.

Turn on **Stream → Proxy only** to block direct torrent connections. The setting stays on after a restart or removal of a proxy. It invalidates earlier one-time permissions. The native reader rechecks the permission before opening a session. Stop any active stream or cancel a pending magnet lookup before changing this setting. Online title details are optional. For saved streams all online titles, posters, logos, backdrops and cast requests require a configured proxy. They use a fixed list of HTTPS services. Missing credentials, rejected tunnels, redirects and certificate failures never switch to the local title client. This restriction also applies during **Allow once**. Local files use the separate online title setting and may contact these services directly.

Opening a local .torrent file reads its metadata offline. A magnet requires a peer to supply its file list. **Allow once** gives the selected torrent direct access for a single session, including UDP trackers and µTP peers. For public torrents, direct mode can also look up peers through DHT and receive peer exchange messages. The app does not register as a DHT source or send peer lists. Contacted trackers, peers and DHT nodes can observe your public IP and the torrent identifier. Peer and node IDs are temporary. HTTP, UDP and peer traffic can be observed in transit. LAN pairing keys are separate.

In proxy mode, peer connections go through CONNECT. UDP and DHT are disabled. Hints from peer exchange are subject to the same address filters and proxy requirement. Private .torrent files only use their designated tracker for discovery. Use the original .torrent file for private trackers, since a magnet cannot identify the private flag until it obtains metadata. Browsing a stream never plays a preview or renews direct access. The player can save a reduced still from playback in the protected device cache. It keeps at most 48 of these stills, each no larger than 600 KiB before protection. Removing a stream removes its still. **Clear thumbnail cache** removes all saved stills. A saved magnet can retain the peer hints explicitly included in that link inside its protected source. Discovered addresses and one-time permissions are not stored.

The device protects proxy settings and saved sources using Windows DPAPI or an Android Keystore key. A device administrator, a compromised account or a hostile proxy is outside this protection. Online poster and cast requests are separate from Stream. Leave **Online title details** off to avoid those requests. When enabled, public title IDs, genre labels, release dates and selected images are stored in the local catalogue. Turning that option off clears these matches and images.

## Distribution

Download packages from the [official releases](https://github.com/PraveenWD/OpenPlayer-Public/releases) and compare their SHA-256 hashes with the published checksums. Build from a reviewed revision and keep signing keys outside the checkout.

After you select a title, the app saves its source on this device for replay. Windows uses the current account’s Data Protection API. Android uses AES-GCM with a key held by Android Keystore. Display names, language labels and viewing history use the normal local catalogue. Optional artwork searches use the title or selected IMDb ID. Removing the last saved video from a source removes the replay record from the catalogue.
