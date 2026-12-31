//! Explicit links stay in the native playback session. Every redirect goes
//! through the same destination policy as the initial request.
use super::{
    MAX_BYTES, Network, Shared, Torrent, bad,
    http::Client,
    magnet,
    ranges::{Continuous, LIMIT, allowed, fetch},
};
use hyper::header::HeaderValue;
use sha2::{Digest, Sha256};
use std::{
    io,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tokio::{
    runtime::Builder,
    time::{sleep, timeout},
};
use url::Url;

pub const MAX_LINK: usize = 16 * 1024;
const CHUNK: usize = 1024 * 1024;
const INVALID: &str = "Use a direct video, .torrent or magnet link.";
const UNAVAILABLE: &str = super::proxy::UNAVAILABLE;
static NEXT: AtomicU64 = AtomicU64::new(1);
static CURRENT: AtomicU64 = AtomicU64::new(0);

pub fn new_lookup() -> u64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    CURRENT.store(id, Ordering::Release);
    id
}
pub(super) fn invalidate_lookup() {
    CURRENT.store(0, Ordering::Release);
}
pub fn cancel_lookup(key: u64) {
    let _ = CURRENT.compare_exchange(key, 0, Ordering::AcqRel, Ordering::Relaxed);
}
pub fn lookup_current(key: u64) -> bool {
    key != 0 && CURRENT.load(Ordering::Acquire) == key
}

pub fn resolve_link(raw: &str, key: u64) -> Result<Torrent, &'static str> {
    if !lookup_current(key) {
        return Err("Link cancelled.");
    }
    lookup(raw, key, super::proxy::current()?)
}
pub fn resolve_magnet_once(raw: &str, key: u64) -> Result<Torrent, &'static str> {
    if !lookup_current(key)
        || !raw
            .trim()
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("magnet:?"))
    {
        return Err(INVALID);
    }
    let _grant = super::access::begin_direct_lookup()?;
    if !lookup_current(key) {
        return Err("Link cancelled.");
    }
    let mut info = lookup(raw, key, Network::TorrentOnce)?;
    if !lookup_current(key) || !info.allow_once(info.token()) {
        return Err(INVALID);
    }
    Ok(info)
}
fn lookup(raw: &str, key: u64, net: Network) -> Result<Torrent, &'static str> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| UNAVAILABLE)?;
    let magnet = raw
        .trim()
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("magnet:?"));
    let deadline_message = if magnet {
        "Magnet metadata timed out. Try again or open the .torrent file."
    } else {
        "Opening timed out. Check the link or try another source."
    };
    let outcome=runtime.block_on(async {
        tokio::select! {
            biased;
            _=async{while lookup_current(key){sleep(Duration::from_millis(75)).await}}=>Err("Link cancelled."),
            result=timeout(Duration::from_secs(if magnet {55}else{27}),inspect(raw,net))=>
                result.unwrap_or(Err(deadline_message))
        }
    });
    runtime.shutdown_timeout(Duration::from_millis(100));
    outcome
}

pub(super) async fn inspect(raw: &str, net: Network) -> Result<Torrent, &'static str> {
    let text = raw.trim();
    if text.is_empty()
        || text.len() > MAX_LINK
        || text.contains('\\')
        || text.chars().any(char::is_control)
    {
        return Err(INVALID);
    }
    let url = Url::parse(text).map_err(|_| INVALID)?;
    if url.scheme() == "magnet" {
        return magnet::resolve(url, net).await;
    }
    if net == Network::TorrentOnce || !allowed(&url) {
        return Err(INVALID);
    }
    let original = url.clone();
    let mut client = Client::default();
    let mut part = fetch(&mut client, url, net, 0, CHUNK, None)
        .await
        .map_err(|_| UNAVAILABLE)?;
    if part.bytes.starts_with(b"d") && part.bytes.get(1).is_some_and(u8::is_ascii_digit) {
        if part.total > MAX_BYTES as u64 {
            return Err("Choose a torrent up to 4 MB.");
        }
        if part.bytes.len() as u64 != part.total {
            let offset = part.bytes.len() as u64;
            let tail = fetch(
                &mut client,
                part.url,
                net,
                offset,
                (part.total - offset) as usize,
                part.tag.as_ref(),
            )
            .await
            .map_err(|_| UNAVAILABLE)?;
            if tail.total != part.total {
                return Err(UNAVAILABLE);
            }
            part.bytes.extend(tail.bytes)
        }
        return Torrent::parse(&part.bytes);
    }
    if !crate::party::media_signature(&part.bytes) {
        return Err("Use a direct video file link. Web pages and playlists cannot play here.");
    }
    let size = CHUNK.max(part.bytes.len());
    Ok(Torrent::linked(
        Direct {
            initial: original,
            continuous: part.rest.is_some(),
            fingerprint: Sha256::digest(&part.bytes).into(),
            url: part.url,
            first: part.bytes,
            tag: part.tag,
        },
        part.total,
        size,
    ))
}

pub(super) struct Direct {
    initial: Url,
    continuous: bool,
    fingerprint: [u8; 32],
    url: Url,
    pub first: Vec<u8>,
    tag: Option<HeaderValue>,
}
impl Direct {
    pub(super) fn name(&self) -> String {
        fn clean(url: &Url) -> Option<String> {
            let leaf = url.path_segments()?.next_back()?;
            if leaf.len() > 540 || leaf.contains(['&', '=']) {
                return None;
            }
            let field = format!("v={leaf}");
            let (_, name) = url::form_urlencoded::parse(field.as_bytes()).next()?;
            if !crate::is_video(std::path::Path::new(name.as_ref()))
                || name.chars().count() > 160
                || name.contains(['/', '\\', ':', '?', '#', '@', '%', '&', '='])
                || name.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
            {
                return None;
            }
            let (title, _, _) = crate::parse_name(&name);
            if !title.chars().any(char::is_alphabetic)
                || title
                    .split_whitespace()
                    .any(|v| v.len() > 24 && v.is_ascii() && v.bytes().any(|b| b.is_ascii_digit()))
                || matches!(
                    title.to_ascii_lowercase().as_str(),
                    "download" | "video" | "watch" | "play" | "file" | "stream" | "media"
                )
            {
                return None;
            }
            Some(name.into_owned())
        }
        clean(&self.initial).unwrap_or_else(|| "Linked video.mp4".into())
    }
    pub(super) fn identity(&self) -> Vec<u8> {
        let mut id = self.initial.clone();
        id.set_query(None);
        id.set_fragment(None);
        let mut bytes = id.as_str().as_bytes().to_vec();
        bytes.extend(self.fingerprint);
        bytes
    }
    pub(super) fn saved(&self, total: u64, size: usize) -> Option<Vec<u8>> {
        serde_json::to_vec(&(self.initial.as_str(), total, size, self.fingerprint)).ok()
    }
    pub(super) fn restore(raw: &[u8]) -> Option<Torrent> {
        let (address, total, size, fingerprint): (String, u64, usize, [u8; 32]) =
            serde_json::from_slice(raw).ok()?;
        let url = Url::parse(&address).ok()?;
        if !allowed(&url)
            || total == 0
            || total > LIMIT
            || !(CHUNK..=MAX_BYTES).contains(&size)
            || (size != CHUNK && size as u64 != total)
        {
            return None;
        }
        Some(Torrent::linked(
            Direct {
                initial: url.clone(),
                continuous: false,
                url,
                fingerprint,
                first: Vec::new(),
                tag: None,
            },
            total,
            size,
        ))
    }
    pub async fn pump(&self, shared: &Shared, net: Network, resuming: bool) {
        let mut client = Client::default();
        let fresh;
        let source = if resuming
            || self.continuous
            || shared.cache.lock().is_ok_and(|c| c.pieces.is_empty())
        {
            let Some(mut part) = self.reopen(&mut client, shared, net).await else {
                return;
            };
            if shared.cache.lock().is_ok_and(|c| c.pieces.is_empty()) {
                shared.complete(0, Some(std::mem::take(&mut part.bytes)));
            }
            if let Some(rest) = part.rest {
                let _ = self.linear(&mut client, rest, shared, net).await;
                return;
            }
            fresh = Direct {
                initial: self.initial.clone(),
                url: part.url,
                tag: part.tag,
                fingerprint: self.fingerprint,
                first: Vec::new(),
                continuous: false,
            };
            &fresh
        } else {
            self
        };
        // Start with two outstanding ranges. Extra workers sleep until delivery
        // measurements justify a larger window. They hold no idle task threads.
        let _ =
            futures_util::future::try_join_all((0..6).map(|_| source.worker(shared, net))).await;
    }

    async fn reopen(
        &self,
        client: &mut Client,
        shared: &Shared,
        net: Network,
    ) -> Option<super::ranges::Part> {
        let part = timeout(
            Duration::from_secs(18),
            fetch(client, self.initial.clone(), net, 0, CHUNK, None),
        )
        .await
        .ok()?
        .ok()?;
        if part.total != shared.meta.total
            || part.bytes.len() != shared.meta.length(0)
            || !crate::party::media_signature(&part.bytes)
            || Sha256::digest(&part.bytes).as_slice() != self.fingerprint
        {
            return None;
        }
        Some(part)
    }

    // A server that ignores Range must send every intervening byte. Reopen
    // from zero for an uncached backward seek and re-check the file identity.
    async fn linear(
        &self,
        client: &mut Client,
        mut rest: Continuous,
        shared: &Shared,
        net: Network,
    ) -> io::Result<()> {
        let mut next = 1;
        loop {
            let ready = shared.work.notified();
            let Some(i) = shared.claim(|_| true)? else {
                ready.await;
                continue;
            };
            if i < next {
                let part = self.reopen(client, shared, net).await.ok_or_else(bad)?;
                rest = part.rest.ok_or_else(bad)?;
                next = 1;
                if i == 0 {
                    shared.complete(0, Some(part.bytes));
                    continue;
                }
            }
            while next <= i {
                let data = timeout(Duration::from_secs(18), rest.read(shared.meta.length(next)))
                    .await
                    .map_err(|_| bad())??;
                if next == i {
                    shared.complete(i, Some(data));
                }
                next += 1;
                if next <= i && !shared.needed(i) {
                    shared.complete(i, None);
                    break;
                }
            }
        }
    }
    async fn worker(&self, shared: &Shared, net: Network) -> io::Result<()> {
        let mut client = Client::default();
        loop {
            let ready = shared.work.notified();
            let Some(i) = shared.claim(|_| true)? else {
                ready.await;
                continue;
            };
            let pos = i as u64 * shared.meta.size as u64;
            let len = shared.meta.length(i);
            let mut data = None;
            for attempt in 0..3 {
                if attempt != 0 {
                    sleep(Duration::from_millis(150 * attempt)).await
                }
                let read = fetch(
                    &mut client,
                    self.url.clone(),
                    net,
                    pos,
                    len,
                    self.tag.as_ref(),
                );
                let result = tokio::select! {
                    biased;
                    response=timeout(Duration::from_secs(10),read)=>response,
                    _=shared.obsolete(i)=>break,
                };
                if let Ok(Ok(part)) = result
                    && part.total == shared.meta.total
                    && part.bytes.len() == len
                    && part.rest.is_none()
                {
                    data = Some(part.bytes);
                    break;
                }
                client = Client::default();
            }
            if data.is_none() {
                shared.defer(i)?
            }
            shared.complete(i, data)
        }
    }
}
