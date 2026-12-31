//! Optional title details and matched artwork. Local playback is independent.
use super::Event;
use open_player_core::facts::{Details, LIMIT, Lookup, portraits};
use std::{
    collections::{HashSet, VecDeque},
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use windows::{
    Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};
use windows_sys::Win32::Networking::WinHttp::*;

struct Web(*mut c_void);
impl Web {
    fn new(handle: *mut c_void) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }
    fn option(&self, setting: u32, value: u32) -> bool {
        unsafe { WinHttpSetOption(self.0, setting, (&value as *const u32).cast(), 4) != 0 }
    }
}
impl Drop for Web {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}
fn connected() -> bool {
    NetworkInformation::GetInternetConnectionProfile()
        .and_then(|profile| profile.GetNetworkConnectivityLevel())
        .is_ok_and(|level| level == NetworkConnectivityLevel::InternetAccess)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum TitleRoute {
    Local,
    Stream,
}

impl TitleRoute {
    pub(super) fn for_item(item: &open_player_core::Item) -> Self {
        if item.is_stream() {
            Self::Stream
        } else {
            Self::Local
        }
    }
}

fn fetch(route: TitleRoute, url: &str, current: &impl Fn() -> bool) -> Option<String> {
    let path = url.strip_prefix("https://v3-cinemeta.strem.io")?;
    String::from_utf8(request(route, path, Server::Titles, current)?).ok()
}
pub(super) fn artwork(
    route: TitleRoute,
    id: &str,
    role: &str,
    current: &impl Fn() -> bool,
) -> Option<(&'static str, Vec<u8>)> {
    let path = open_player_core::facts::artwork_path(id, role)?;
    let body = request(route, &path, Server::Artwork, current)?;
    Some((open_player_core::facts::complete_artwork_type(&body)?, body))
}
#[derive(Copy, Clone)]
enum Server {
    Titles,
    Artwork,
    Data,
    Commons,
    Thumbnail,
}

fn portraits_for(
    route: TitleRoute,
    details: &mut Details,
    current: &impl Fn() -> bool,
    photos: bool,
    publish_names: impl FnOnce(&Details),
) -> Option<Vec<portraits::Portrait>> {
    let url = portraits::lookup(&details.id)?;
    let data = request(
        route,
        url.strip_prefix(portraits::DATA)?,
        Server::Data,
        current,
    )?;
    let people = std::str::from_utf8(&data).ok()?;
    let names = portraits::billing(&details.id, people)?;
    let mut changed = false;
    for (value, fallback) in [
        (&mut details.cast, names.cast),
        (&mut details.directors, names.directors),
        (&mut details.writers, names.writers),
    ] {
        if value.is_empty() && !fallback.is_empty() {
            *value = fallback;
            changed = true;
        }
    }
    if changed && current() {
        publish_names(details)
    }
    if !photos || !current() {
        return None;
    }
    let names = portraits::credits(&details.cast, people)?;
    let url = portraits::attribution_query(&names)?;
    let media = request(
        route,
        url.strip_prefix(portraits::COMMONS)?,
        Server::Commons,
        current,
    )?;
    portraits::photos(&names, std::str::from_utf8(&media).ok()?)
}

pub(super) fn face(
    route: TitleRoute,
    url: &str,
    current: &impl Fn() -> bool,
) -> Option<(&'static str, Vec<u8>)> {
    let path = url.strip_prefix(portraits::IMAGES)?;
    if !path.starts_with("/wikipedia/commons/thumb/")
        || path.contains(['?', '#', '\\'])
        || path.contains("..")
    {
        return None;
    }
    let bytes = request(route, path, Server::Thumbnail, current)?;
    Some((open_player_core::facts::artwork_type(&bytes)?, bytes))
}

fn transient_transport_error() -> bool {
    matches!(
        std::io::Error::last_os_error()
            .raw_os_error()
            .map(|n| n as u32),
        Some(
            ERROR_WINHTTP_TIMEOUT
                | ERROR_WINHTTP_CANNOT_CONNECT
                | ERROR_WINHTTP_CONNECTION_ERROR
                | ERROR_WINHTTP_NAME_NOT_RESOLVED
                | ERROR_WINHTTP_RESEND_REQUEST
        )
    )
}

fn retryable_status(status: u32) -> bool {
    matches!(status, 408 | 500 | 502 | 503 | 504)
}

// Retry an interrupted GET at most once while its title is still wanted.
// Never retry redirects, denied requests, throttling or invalid content.
fn request(
    route: TitleRoute,
    path: &str,
    server: Server,
    current: &impl Fn() -> bool,
) -> Option<Vec<u8>> {
    if !path.starts_with('/') || path.starts_with("//") || path.contains(['\\', '\0', '\r', '\n']) {
        return None;
    }
    // Never send a stream title, cast query or poster request via the
    // local title client, including when the proxy is missing or offline.
    if route == TitleRoute::Stream {
        let host = match server {
            Server::Artwork => "images.metahub.space",
            Server::Titles => "v3-cinemeta.strem.io",
            Server::Data => "query.wikidata.org",
            Server::Commons => "commons.wikimedia.org",
            Server::Thumbnail => "thumb.wikimedia.org",
        };
        return open_player_core::torrent::stream_artwork(
            &format!("https://{host}{path}"),
            current,
        );
    }
    let until = Instant::now() + Duration::from_secs(10);
    let wanted = || current() && Instant::now() < until;
    let mut retry = false;
    let mut missing = false;
    let result = request_once(path, server, &wanted, &mut retry, &mut missing);
    if matches!(server, Server::Artwork)
        && (missing
            || result
                .as_deref()
                .is_some_and(|b| open_player_core::facts::complete_artwork_type(b).is_none()))
        && let Some(other) = open_player_core::facts::alternate_poster(path)
        && wanted()
    {
        return request_once(&other, server, &wanted, &mut false, &mut false);
    }
    if result.is_some() || !retry || !wanted() {
        return result;
    }
    thread::sleep(Duration::from_millis(300));
    request_once(path, server, &wanted, &mut retry, &mut missing)
}

fn request_once(
    path: &str,
    server: Server,
    current: &impl Fn() -> bool,
    retry: &mut bool,
    missing: &mut bool,
) -> Option<Vec<u8>> {
    if !current() {
        return None;
    }
    let limit = if matches!(server, Server::Thumbnail) {
        192 * 1024
    } else {
        LIMIT
    };
    let wide = path.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    // SAFETY: requests use WinHTTP's synchronous mode. All inputs outlive
    // their calls, read lengths match the buffers and each handle is owned.
    unsafe {
        let client = Web::new(WinHttpOpen(
            windows_sys::w!("OpenPlayer/0.2"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(client.0, 3000, 3500, 3500, 4500) == 0 {
            return None;
        }
        let conn = Web::new(WinHttpConnect(
            client.0,
            match server {
                Server::Artwork => windows_sys::w!("images.metahub.space"),
                Server::Titles => windows_sys::w!("v3-cinemeta.strem.io"),
                Server::Data => windows_sys::w!("query.wikidata.org"),
                Server::Commons => windows_sys::w!("commons.wikimedia.org"),
                Server::Thumbnail => windows_sys::w!("thumb.wikimedia.org"),
            },
            443,
            0,
        ))?;
        let request = Web::new(WinHttpOpenRequest(
            conn.0,
            windows_sys::w!("GET"),
            wide.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if !request.option(
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        ) || !request.option(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES)
            || !current()
        {
            return None;
        }
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 {
            *retry = transient_transport_error();
            return None;
        }
        if !current() {
            return None;
        }
        if WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            *retry = transient_transport_error();
            return None;
        }
        let mut status = 0u32;
        let mut len = 4;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut len,
            null_mut(),
        ) == 0
            || status != 200
        {
            *retry = retryable_status(status);
            *missing = matches!(status, 404 | 410);
            return None;
        }
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let mut got = 0;
            if !current() {
                return None;
            }
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut got,
            ) == 0
            {
                *retry = transient_transport_error();
                return None;
            }
            if got as usize > buf.len() || data.len() + got as usize > limit {
                return None;
            }
            if got == 0 {
                break;
            }
            data.extend_from_slice(&buf[..got as usize]);
        }
        current().then_some(data)
    }
}
// Shelf lookups never occupy the foreground details worker. Only cleaned
// titles and the media kind can be queued. Results are rechecked against the
// current catalog and generation before the WebView is told about an image.
const CACHE_TIME: Duration = Duration::from_secs(600);
const PARTIAL_TIME: Duration = Duration::from_secs(20);
const POSTER_LIMIT: usize = 64;
const CACHED_EPISODES: usize = 160;
type Summary = Arc<Details>;
#[derive(Default, Clone)]
struct IdCache(Arc<Mutex<VecDeque<(Lookup, Summary, Instant)>>>);

impl IdCache {
    fn resolve(
        &self,
        route: TitleRoute,
        query: &Lookup,
        current: &impl Fn() -> bool,
    ) -> Option<Summary> {
        if !current() {
            return None;
        }
        if let Ok(cache) = self.0.lock()
            && let Some((_, summary, _)) = cache
                .iter()
                .find(|(entry, _, expires)| entry == query && Instant::now() < *expires)
        {
            return Some(summary.clone());
        }
        let results = fetch(route, &query.search()?, current)?;
        let matched = Arc::new(identify(query, &results, |url| {
            let data = request(
                route,
                url.strip_prefix(portraits::DATA)?,
                Server::Data,
                current,
            )?;
            String::from_utf8(data).ok()
        })?);
        if matched.episodes.len() <= CACHED_EPISODES
            && let Ok(mut cache) = self.0.lock()
            && current()
        {
            cache.retain(|(entry, _, _)| entry != query);
            if cache.len() >= POSTER_LIMIT {
                cache.pop_front();
            }
            // Keep only bounded, displayable fields. Discard raw search rows,
            // unrelated candidates and any third-party artwork URLs.
            let ttl = if query.direct_id().is_some() {
                lifetime(&matched, true)
            } else {
                CACHE_TIME
            };
            cache.push_back((query.clone(), matched.clone(), Instant::now() + ttl));
        }
        current().then_some(matched)
    }
    fn clear(&self) {
        if let Ok(mut cache) = self.0.lock() {
            cache.clear();
        }
    }
}

fn identify(
    query: &Lookup,
    results: &str,
    aliases: impl FnOnce(&str) -> Option<String>,
) -> Option<Details> {
    // A correction goes straight to the metadata endpoint. Require the
    // returned ID and media kind to match before granting any artwork.
    if let Some(id) = query.direct_id() {
        return query.details(id, results);
    }
    let id = query.select(results).or_else(|| {
        let url = query.alias_query(results)?;
        query.select_alias(results, &aliases(&url)?)
    })?;
    // A candidate row alone never authorizes artwork. Require either a unique
    // exact match or a unique verified alias before accepting its summary.
    query.catalog_details(&id, results)
}

fn combine(query: &Lookup, summary: &Details, response: Option<&str>) -> (Details, bool) {
    let Some(mut full) = response
        .and_then(|raw| query.details(&summary.id, raw))
        .filter(|d| d.year.is_empty() || summary.year.is_empty() || d.year == summary.year)
    else {
        return (summary.clone(), false);
    };
    full.fill_missing(summary);
    (full, true)
}

fn load_cached(
    route: TitleRoute,
    query: &Lookup,
    current: &impl Fn() -> bool,
    cache: &IdCache,
    preview: impl FnOnce(&Details),
) -> Option<(Details, bool)> {
    let summary = cache.resolve(route, query, current)?;
    if !current() {
        return None;
    }
    if query.direct_id().is_some() {
        // The lookup above already fetched and verified full metadata.
        return Some(((*summary).clone(), true));
    }
    // The verified ID can already load artwork even when the richer metadata
    // endpoint is slow, incomplete or unavailable.
    preview(&summary);
    let response = fetch(route, &query.metadata(&summary.id)?, current);
    current().then(|| combine(query, &summary, response.as_deref()))
}

#[cfg(test)]
fn load(query: &Lookup, current: &impl Fn() -> bool) -> Option<Details> {
    load_cached(
        TitleRoute::Local,
        query,
        current,
        &IdCache::default(),
        |_| {},
    )
    .map(|(details, _)| details)
}

pub(super) struct PosterResult {
    epoch: u64,
    item: i64,
    lookup: Lookup,
    summary: Option<Summary>,
}
type PosterTask = (u64, i64, Lookup, TitleRoute);
#[derive(Default)]
struct PosterWorker {
    wake: Option<mpsc::SyncSender<()>>,
    queued: Arc<Mutex<VecDeque<PosterTask>>>,
    epoch: Arc<AtomicU64>,
    waiting: Vec<i64>,
    cache: IdCache,
}

fn shelf_lookup(item: &open_player_core::Item) -> Option<Lookup> {
    if item.id <= 0 || item.id == open_player_core::party::GUEST_ID || item.audio_only {
        return None;
    }
    let q = Lookup {
        title: item.lookup_title().to_owned(),
        series: item.episode.is_some(),
    };
    q.search()?;
    Some(q)
}
impl PosterWorker {
    fn cancel(&mut self, clear: bool) {
        if !self.waiting.is_empty() || clear {
            self.epoch.fetch_add(1, Ordering::Relaxed);
            self.waiting.clear();
            if let Ok(mut queued) = self.queued.lock() {
                queued.clear();
            }
        }
        if clear {
            self.cache.clear()
        }
    }
    fn enqueue(&mut self, id: i64, lookup: Lookup, route: TitleRoute) -> bool {
        if self.waiting.contains(&id) {
            return false;
        }
        let Ok(mut queued) = self.queued.lock() else {
            return false;
        };
        // A quick scroll can submit more than two batches before the first
        // lookup finishes. Prefer new visible cards to old, unstarted work.
        if self.waiting.len() >= POSTER_LIMIT {
            let Some((_, previous, _, _)) = queued.pop_front() else {
                return false;
            };
            self.waiting.retain(|item| *item != previous);
        }
        queued.push_back((self.epoch.load(Ordering::Relaxed), id, lookup, route));
        self.waiting.push(id);
        true
    }
    fn push(&mut self, item: &open_player_core::Item, events: &EventLoopProxy<Event>) {
        let Some(query) = shelf_lookup(item) else {
            return;
        };
        if !self.enqueue(item.id, query, TitleRoute::for_item(item)) {
            return;
        }
        let wake = self.wake.get_or_insert_with(|| {
            // A single wake covers all pending tasks. The queue itself can be
            // emptied immediately on cancellation, even during a network read.
            let (tx, rx) = mpsc::sync_channel::<()>(1);
            let events = events.clone();
            let generation = self.epoch.clone();
            let cache = self.cache.clone();
            let queued = self.queued.clone();
            thread::spawn(move || {
                let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
                let mut due = Instant::now();
                loop {
                    let task = queued.lock().ok().and_then(|mut q| q.pop_front());
                    let Some((epoch, id, lookup, route)) = task else {
                        if rx.recv().is_err() {
                            break;
                        }
                        continue;
                    };
                    let current = || generation.load(Ordering::Relaxed) == epoch;
                    if !current() {
                        continue;
                    }
                    if let Some(rest) = due.checked_duration_since(Instant::now()) {
                        thread::sleep(rest);
                    }
                    if !current() {
                        continue;
                    }
                    due = Instant::now() + Duration::from_millis(250);
                    let summary = if initialized && connected() {
                        cache
                            .resolve(route, &lookup, &current)
                            .map(|summary| {
                                if summary.genres.is_empty()
                                    && lookup.direct_id().is_none()
                                    && current()
                                {
                                    let details = lookup
                                        .metadata(&summary.id)
                                        .and_then(|url| fetch(route, &url, &current));
                                    Arc::new(combine(&lookup, &summary, details.as_deref()).0)
                                } else {
                                    summary
                                }
                            })
                            .filter(|_| current() && connected())
                    } else {
                        None
                    };
                    if current()
                        && events
                            .send_event(Event::PosterMatch(PosterResult {
                                epoch,
                                item: id,
                                lookup,
                                summary,
                            }))
                            .is_err()
                    {
                        break;
                    }
                }
                if initialized {
                    unsafe {
                        RoUninitialize();
                    }
                }
            });
            tx
        });
        if let Err(mpsc::TrySendError::Disconnected(_)) = wake.try_send(()) {
            self.wake = None;
            self.cancel(false);
        }
    }
    fn finish(
        &mut self,
        result: PosterResult,
        items: &[open_player_core::Item],
    ) -> Option<(i64, Summary)> {
        if self.epoch.load(Ordering::Relaxed) != result.epoch {
            return None;
        }
        let i = self.waiting.iter().position(|id| *id == result.item)?;
        self.waiting.swap_remove(i);
        let summary = result.summary?;
        let now = items
            .iter()
            .find(|item| item.id == result.item)
            .and_then(shelf_lookup)?;
        (now == result.lookup && now.metadata(&summary.id).is_some())
            .then_some((result.item, summary))
    }
}

type Request = Option<(u64, Lookup, bool, TitleRoute)>;

struct Recent {
    lookup: Lookup,
    details: Details,
    expires: Instant,
    expanded: bool,
}

fn lifetime(details: &Details, full: bool) -> Duration {
    if full && !details.description.is_empty() && !details.cast.is_empty() {
        CACHE_TIME
    } else {
        PARTIAL_TIME
    }
}

#[derive(Default)]
pub struct LookupWorker {
    posters: PosterWorker,
    tx: Option<mpsc::SyncSender<()>>,
    latest: Arc<Mutex<Request>>,
    version: Arc<AtomicU64>,
    item: Option<(i64, Lookup)>,
    pub include_cast: bool,
    expanded: bool,
    pub offline: bool,
    pub pending: bool,
    pub details: Option<Details>,
}
impl LookupWorker {
    pub(super) fn queue_poster(
        &mut self,
        item: &open_player_core::Item,
        events: &EventLoopProxy<Event>,
    ) {
        self.posters.push(item, events);
    }
    pub(super) fn poster_result(
        &mut self,
        result: PosterResult,
        items: &[open_player_core::Item],
    ) -> Option<(i64, Summary)> {
        self.posters.finish(result, items)
    }
    fn retire_focus(&mut self) {
        self.version.fetch_add(1, Ordering::Relaxed);
        self.tx = None;
        self.latest = Arc::default();
        self.item = None;
        self.expanded = false;
        self.pending = false;
        self.offline = false;
        self.details = None;
    }
    pub(super) fn matches_changed(
        &mut self,
        changed: &HashSet<i64>,
        items: &[open_player_core::Item],
        events: &EventLoopProxy<Event>,
    ) {
        if self
            .item
            .as_ref()
            .is_some_and(|(id, _)| changed.contains(id))
        {
            self.retire_focus();
        }
        // A user can retry a previously saved ID after a partial response.
        if let Ok(mut cache) = self.posters.cache.0.lock() {
            cache.retain(|(lookup, _, _)| {
                !items
                    .iter()
                    .any(|v| changed.contains(&v.id) && v.lookup_title() == lookup.title)
            });
        }
        // Every queued result carries the generation. Rotate it if a changed
        // title is pending, then restore just the unaffected requests in order.
        if self.posters.waiting.iter().any(|id| changed.contains(id)) {
            let waiting = self.posters.waiting.clone();
            self.posters.cancel(false);
            for id in waiting {
                if !changed.contains(&id)
                    && let Some(item) = items.iter().find(|item| item.id == id)
                {
                    self.posters.push(item, events);
                }
            }
        }
    }
    pub(super) fn cancel_posters(&mut self, clear: bool) {
        if clear {
            // Revoking consent or forgetting a title also retires the focused
            // request and its thread-local cache. Never repopulate either
            // cache with a result that survived the generation change.
            self.retire_focus();
        }
        self.posters.cancel(clear);
    }
    pub fn result(&mut self, seq: u64, details: Option<Details>, offline: bool) {
        if self.version.load(Ordering::Relaxed) == seq {
            self.pending = false;
            self.offline = offline;
            self.details = details.filter(|_| !offline).map(|mut next| {
                // Opening credits can request the same film again while a
                // previous response already supplied richer display fields.
                if let Some(previous) = &self.details {
                    next.fill_missing(previous);
                }
                next
            });
        }
    }
    pub fn show(&mut self, item: Option<&open_player_core::Item>, events: &EventLoopProxy<Event>) {
        let item =
            item.filter(|v| v.id > 0 && v.id != open_player_core::party::GUEST_ID && !v.audio_only);
        let with_cast = item.is_some() && self.include_cast;
        let same = match (&self.item, item) {
            (Some((id, query)), Some(v)) => {
                v.id == *id
                    && v.lookup_title() == query.title
                    && v.episode.is_some() == query.series
            }
            (None, None) => true,
            _ => false,
        };
        if same && self.expanded == with_cast {
            return;
        }
        if !same {
            self.details = None;
        }
        self.item = item.map(|v| {
            (
                v.id,
                Lookup {
                    title: v.lookup_title().to_owned(),
                    series: v.episode.is_some(),
                },
            )
        });
        self.expanded = with_cast;
        self.pending = item.is_some();
        self.offline = false;
        let seq = self.version.fetch_add(1, Ordering::Relaxed) + 1;
        let job = self
            .item
            .as_ref()
            .zip(item)
            .map(|((_, query), v)| (seq, query.clone(), with_cast, TitleRoute::for_item(v)));
        if let Ok(mut latest) = self.latest.lock() {
            *latest = job;
        }
        let tx = self.tx.get_or_insert_with(|| {
            // A slow request may outlast many focus changes. Keep only the
            // latest title while waiting, without blocking the UI thread.
            let (tx, rx) = mpsc::sync_channel::<()>(1);
            let latest = self.latest.clone();
            let version = self.version.clone();
            let cache = self.posters.cache.clone();
            let events = events.clone();
            thread::spawn(move || {
                // The worker is created only after an explicit opt-in.
                let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
                // Session-only, bounded and keyed by cleaned title + media kind.
                let mut recent = VecDeque::<Recent>::new();
                let mut pending: Request = None;
                let mut previous = None;
                loop {
                    let wait = if pending.is_none() {
                        Duration::from_secs(86400)
                    } else if previous.is_none() {
                        Duration::from_millis(130)
                    } else {
                        Duration::from_secs(3)
                    };
                    match rx.recv_timeout(wait) {
                        Ok(()) => {
                            // A second wake can race the first read. Reading
                            // the same title twice is safe, consuming it here
                            // would make the second wake cancel real work.
                            pending = latest.lock().ok().and_then(|slot| slot.clone());
                            previous = None;
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    let Some((seq, query, cast, route)) = &pending else {
                        continue;
                    };
                    let current = || version.load(Ordering::Relaxed) == *seq;
                    if !current() {
                        continue;
                    }
                    let online = initialized && connected();
                    if previous == Some(online) {
                        continue;
                    }
                    recent.retain(|entry| online && Instant::now() < entry.expires);
                    let cached = recent
                        .iter()
                        .position(|entry| entry.lookup == *query)
                        .and_then(|n| recent.remove(n));
                    let fresh = cached.is_none();
                    let publish = |details: &Details| {
                        if current() && connected() {
                            let _ =
                                events.send_event(Event::Facts(*seq, Some(details.clone()), false));
                        }
                    };
                    let (data, expiry, checked) = match cached {
                        Some(entry) => (Some(entry.details), Some(entry.expires), entry.expanded),
                        None if online => {
                            let loaded = load_cached(*route, query, &current, &cache, publish);
                            let expiry = loaded
                                .as_ref()
                                .map(|(details, full)| Instant::now() + lifetime(details, *full));
                            (loaded.map(|(details, _)| details), expiry, false)
                        }
                        None => (None, None, false),
                    };
                    if !current() {
                        continue;
                    }
                    let available = online && connected();
                    previous = Some(available);
                    let data = data.filter(|_| available);
                    if current()
                        && events
                            .send_event(Event::Facts(*seq, data.clone(), !available))
                            .is_err()
                    {
                        break;
                    }
                    let (mut details, expires) = match (data, expiry, query.direct_id()) {
                        (Some(details), Some(expires), _) => (details, expires),
                        // A user-specified title can have free credits even when
                        // its catalogue entry is unavailable. Do not repeat
                        // searches using the private filename.
                        (None, _, Some(id)) if available && *cast => (
                            Details {
                                id: id.to_owned(),
                                ..Default::default()
                            },
                            Instant::now() + PARTIAL_TIME,
                        ),
                        _ => continue,
                    };
                    // Check for missing cast names once per fresh lookup. A
                    // quick return to a cached title must not repeat misses.
                    // Portraits and attribution require expanded details.
                    if !checked
                        && (*cast || fresh && details.cast.is_empty())
                        && current()
                        && let Some(photos) =
                            portraits_for(*route, &mut details, &current, *cast, publish)
                    {
                        details.portraits = photos;
                        if current()
                            && connected()
                            && events
                                .send_event(Event::Facts(*seq, Some(details.clone()), false))
                                .is_err()
                        {
                            break;
                        }
                    }
                    if current() && expiry.is_some() && details.episodes.len() <= CACHED_EPISODES {
                        if recent.len() >= 12 {
                            recent.pop_front();
                        }
                        recent.push_back(Recent {
                            lookup: query.clone(),
                            details,
                            expires,
                            expanded: checked || *cast,
                        });
                    }
                }
                if initialized {
                    unsafe {
                        RoUninitialize();
                    }
                }
            });
            tx
        });
        if let Err(mpsc::TrySendError::Disconnected(_)) = tx.try_send(()) {
            self.tx = None;
            self.pending = false;
        }
    }
}
impl Drop for LookupWorker {
    fn drop(&mut self) {
        self.version.fetch_add(1, Ordering::Relaxed);
        self.posters.cancel(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn coast() -> Lookup {
        Lookup {
            title: "Coast 2020".into(),
            series: false,
        }
    }

    #[test]
    fn direct_match_uses_verified_full_metadata_once_and_rejects_stale_posters() {
        let mut db = open_player_core::Catalog::open(std::path::Path::new(":memory:")).unwrap();
        let id = db
            .import(&[open_player_core::Source {
                name: "Coast.S02E04.mp4".into(),
                location: "private/source.mp4".into(),
            }])
            .unwrap()[0];
        let mut items = db.items().unwrap();
        let original = shelf_lookup(&items[0]).unwrap();
        items[0].metadata_id = Some("tt1234567".into());
        let query = shelf_lookup(&items[0]).unwrap();
        assert_eq!(query.direct_id(), Some("tt1234567"));
        assert!(
            query
                .search()
                .unwrap()
                .ends_with("/meta/series/tt1234567.json")
        );
        let raw = json!({"meta":{"id":"tt1234567","type":"series",
            "description":"An ocean voyage.","cast":["A. Sailor"],
            "videos":[{"season":2,"episode":4,"name":"The lighthouse"}]}})
        .to_string();
        for bad in [
            raw.replace("tt1234567", "tt7654321"),
            raw.replace("series", "movie"),
            "{}".to_owned(),
        ] {
            assert!(identify(&query, &bad, |_| panic!("no alias lookup")).is_none());
        }
        let summary = identify(&query, &raw, |_| panic!("no alias lookup")).unwrap();
        let mut worker = PosterWorker::default();
        worker.cache.0.lock().unwrap().push_back((
            query.clone(),
            Arc::new(summary),
            Instant::now() + CACHE_TIME,
        ));
        let (details, full) =
            load_cached(TitleRoute::Local, &query, &|| true, &worker.cache, |_| {
                panic!("the verified direct response already contains full metadata")
            })
            .unwrap();
        assert!(full);
        assert_eq!(details.description, "An ocean voyage.");
        assert_eq!(details.cast, "A. Sailor");
        assert_eq!(details.episodes[0].title, "The lighthouse");
        for (lookup, imdb) in [(original, "tt1234567"), (query, "tt7654321")] {
            worker.waiting.push(id);
            let stale = PosterResult {
                epoch: 0,
                item: id,
                lookup,
                summary: Some(Arc::new(Details {
                    id: imdb.into(),
                    ..Details::default()
                })),
            };
            assert!(worker.finish(stale, &items).is_none());
        }
    }

    #[test]
    fn confirmed_catalog_entry_keeps_artwork_and_fills_partial_metadata() {
        let query = coast();
        let raw = json!({"metas":[
            {"id":"tt2222222","name":"Coast","year":1996,"type":"movie","cast":["Wrong Actor"]},
            {"id":"tt1234567","name":"Coast","year":2020,"type":"movie",
                "description":"A day at sea.","cast":["First Actor","Second Actor"],
                "poster":"https://example.invalid/untrusted.png"}
        ]})
        .to_string();
        let summary = identify(&query, &raw, |_| panic!("No aliases for exact titles")).unwrap();
        assert_eq!(summary.id, "tt1234567");
        assert!(
            !serde_json::to_string(&summary)
                .unwrap()
                .contains("untrusted")
        );
        assert!(open_player_core::facts::artwork_path(&summary.id, "poster").is_some());
        for response in [
            None,
            Some("{"),
            Some(r#"{"meta":{"id":"tt2222222","type":"movie","cast":["Wrong Actor"]}}"#),
            Some(r#"{"meta":{"id":"tt1234567","type":"series","description":"Wrong kind"}}"#),
            Some(
                r#"{"meta":{"id":"tt1234567","type":"movie","year":1996,"description":"Wrong year"}}"#,
            ),
        ] {
            let (details, full) = combine(&query, &summary, response);
            assert!(!full);
            assert_eq!(details.id, "tt1234567");
            assert_eq!(details.description, "A day at sea.");
            assert_eq!(details.cast, "First Actor, Second Actor");
            assert_eq!(lifetime(&details, full), PARTIAL_TIME);
        }
        let primary = json!({"meta":{"type":"movie","id":"tt1234567",
            "description":"A longer synopsis.","imdbRating":"8.1"}})
        .to_string();
        let (details, full) = combine(&query, &summary, Some(&primary));
        assert!(full);
        assert_eq!(details.description, "A longer synopsis.");
        assert_eq!(details.cast, "First Actor, Second Actor");
        assert_eq!(details.year, "2020");
        assert_eq!(details.rating, "8.1");
        assert_eq!(lifetime(&details, full), CACHE_TIME);
    }

    #[test]
    fn ambiguous_rows_do_not_grant_posters_and_aliases_require_confirmation() {
        let mut query = coast();
        let rows = json!({"metas":[
            {"id":"tt1234567","type":"movie","year":2020,"name":"Coast","cast":["Right Actor"]},
            {"id":"tt2345678","type":"movie","year":2020,"name":"Coast","cast":["Other Actor"]}
        ]})
        .to_string();
        assert!(identify(&query, &rows, |_| panic!("Ambiguous title")).is_none());
        query.title = "கரை 2020".into();
        assert!(identify(&query, &rows, |_| None).is_none());
        let summary = identify(&query, &rows, |url| {
            assert!(url.starts_with(portraits::DATA));
            assert!(url.contains("tt1234567") && url.contains("tt2345678"));
            assert!(!url.contains("%E0%AE") && !url.contains("2020"));
            Some(
                json!({"results":{"bindings":[
                    {"id":{"value":"tt1234567"},"alias":{"value":"கரை"}}
                ]}})
                .to_string(),
            )
        })
        .unwrap();
        assert_eq!(summary.cast, "Right Actor");
        assert_eq!(summary.id, "tt1234567");
    }

    #[test]
    fn canceled_posters_release_capacity_and_survive_a_burst_of_batches() {
        let mut worker = PosterWorker::default();
        for id in 1..=POSTER_LIMIT as i64 + 16 {
            assert!(worker.enqueue(id, coast(), TitleRoute::Local));
            assert!(!worker.enqueue(id, coast(), TitleRoute::Local));
        }
        assert_eq!(worker.waiting.len(), POSTER_LIMIT);
        assert_eq!(worker.waiting.first(), Some(&17));
        assert_eq!(worker.queued.lock().unwrap().len(), POSTER_LIMIT);
        worker.cancel(false);
        assert!(worker.queued.lock().unwrap().is_empty());
        assert!(worker.waiting.is_empty());
        assert!(worker.enqueue(2, coast(), TitleRoute::Local));
        assert_eq!(worker.queued.lock().unwrap()[0].0, 1);
    }

    #[test]
    fn cached_shelf_summary_and_focus_are_revoked_with_consent() {
        let mut worker = LookupWorker::default();
        let summary = Details {
            id: "tt1234567".into(),
            cast: "First Actor".into(),
            ..Details::default()
        };
        let cache = worker.posters.cache.clone();
        cache.0.lock().unwrap().push_back((
            coast(),
            Arc::new(summary.clone()),
            Instant::now() + CACHE_TIME,
        ));
        assert!(
            cache
                .resolve(TitleRoute::Local, &coast(), &|| false)
                .is_none()
        );
        assert_eq!(
            cache
                .resolve(TitleRoute::Local, &coast(), &|| true)
                .unwrap()
                .cast,
            "First Actor"
        );
        worker.result(0, Some(summary.clone()), false);
        worker.result(
            0,
            Some(Details {
                id: summary.id.clone(),
                ..Details::default()
            }),
            false,
        );
        assert_eq!(worker.details.as_ref().unwrap().cast, "First Actor");
        worker.result(0, Some(summary.clone()), true);
        assert!(worker.offline && worker.details.is_none());
        worker.cancel_posters(true);
        worker.result(0, Some(summary), false);
        assert!(worker.details.is_none() && cache.0.lock().unwrap().is_empty());
    }

    #[test]
    fn only_transient_service_failures_allow_a_retry() {
        for status in [408, 500, 502, 503, 504] {
            assert!(retryable_status(status));
        }
        for status in [200, 301, 403, 404, 429] {
            assert!(!retryable_status(status));
        }
    }
    #[test]
    fn shelf_results_are_bound_to_current_video_and_consent_epoch() {
        let mut db = open_player_core::Catalog::open(std::path::Path::new(":memory:")).unwrap();
        db.import(&[open_player_core::Source {
            name: "Coast.2020.mp4".into(),
            location: "local".into(),
        }])
        .unwrap();
        let mut items = db.items().unwrap();
        let id = items[0].id;
        let lookup = shelf_lookup(&items[0]).unwrap();
        let mut worker = PosterWorker::default();
        let result = |epoch| PosterResult {
            epoch,
            item: id,
            lookup: lookup.clone(),
            summary: Some(Arc::new(Details {
                id: "tt1234567".into(),
                genres: "Drama".into(),
                ..Details::default()
            })),
        };
        worker.waiting.push(id);
        worker.cancel(true);
        worker.waiting.push(id);
        assert!(worker.finish(result(0), &items).is_none());
        assert_eq!(
            worker.finish(result(1), &items).map(|(key, data)| (
                key,
                data.id.clone(),
                data.genres.clone()
            )),
            Some((id, "tt1234567".into(), "Drama".into()))
        );
        assert!(worker.finish(result(1), &items).is_none());
        worker.waiting.push(id);
        items[0].title = "Other Movie".into();
        assert!(worker.finish(result(1), &items).is_none());
        items[0].audio_only = true;
        assert!(shelf_lookup(&items[0]).is_none());
        items[0].audio_only = false;
        items[0].id = open_player_core::party::GUEST_ID;
        assert!(shelf_lookup(&items[0]).is_none());
    }
    #[test]
    fn never_fetch_unknown_locations() {
        assert!(fetch(TitleRoute::Local, "https://example.org/", &|| true).is_none());
        assert!(
            fetch(
                TitleRoute::Local,
                "https://v3-cinemeta.strem.io.example.org/",
                &|| true
            )
            .is_none()
        );
        assert!(
            fetch(TitleRoute::Local, "https://v3-cinemeta.strem.io/", &|| {
                false
            })
            .is_none()
        );
        for path in ["//unknown.invalid/", "/\\bad", "/\0cut", "/bad\r\nheader"] {
            assert!(
                request(TitleRoute::Local, path, Server::Titles, &|| panic!(
                    "invalid path accepted"
                ))
                .is_none()
            );
        }
    }
    #[test]
    #[ignore = "requires HTTPS to the title metadata service"]
    fn known_title() {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
        }
        assert!(connected());
        let query = Lookup {
            title: "Interstellar 2014".into(),
            series: false,
        };
        let details = load(&query, &|| true).expect("title details");
        assert_eq!(details.id, "tt0816692");
        assert!(
            !details.cast.is_empty()
                && !details.rating.is_empty()
                && !details.description.is_empty()
        );
        unsafe {
            RoUninitialize();
        }
    }
    #[test]
    #[ignore = "requires public cast data and a credited thumbnail"]
    fn known_cast_photos() {
        let mut details = load(
            &Lookup {
                title: "Interstellar 2014".into(),
                series: false,
            },
            &|| true,
        )
        .expect("title");
        let people =
            portraits_for(TitleRoute::Local, &mut details, &|| true, true, |_| {}).expect("cast");
        assert!(!people.is_empty());
        for person in &people {
            assert_eq!(
                details.cast.split(", ").nth(person.index),
                Some(person.name.as_str())
            );
            let (_, bytes) =
                face(TitleRoute::Local, &person.thumbnail, &|| true).expect("credited thumbnail");
            assert!(bytes.len() > 100);
        }
        println!("Verified {} credited images", people.len());
    }
    #[test]
    #[ignore = "requires HTTPS to the catalogue, credits and poster services"]
    fn public_film_and_series_matrix() {
        // Fixed public titles exercise the production selection and image
        // validation paths. Never open a user catalogue or use a file name.
        let mut missing = Vec::new();
        for (name, series, expected) in [
            ("The Dark Knight 2008", false, "tt0468569"),
            ("Vikram 2022", false, "tt9179430"),
            ("Dune Part 2 2024", false, "tt15239678"),
            ("Ponniyin Selvan Part 1 2022", false, "tt10701074"),
            ("The Mentalist 2008", true, "tt1196946"),
            ("tt0816692", false, "tt0816692"),
            ("tt1196946", true, "tt1196946"),
        ] {
            let query = Lookup {
                title: name.into(),
                series,
            };
            let Some(mut details) = load(&query, &|| true) else {
                println!("{name} unresolved");
                missing.push(name);
                continue;
            };
            assert_eq!(details.id, expected, "incorrect match for {name}");
            if details.cast.is_empty() {
                let _ = portraits_for(TitleRoute::Local, &mut details, &|| true, false, |_| {});
            }
            let poster = artwork(TitleRoute::Local, &details.id, "poster", &|| true).is_some();
            let cast = !details.cast.is_empty();
            let story = !details.description.is_empty();
            println!(
                "{name} {} poster={poster} cast={cast} story={story} episodes={}",
                details.id,
                details.episodes.len()
            );
            if !(poster && cast && story) || (series && details.episodes.is_empty()) {
                missing.push(name);
            }
        }
        assert!(missing.is_empty(), "Missing catalogue data for {missing:?}");
    }
    #[test]
    #[ignore = "requires HTTPS to the title artwork service"]
    fn known_title_artwork() {
        for role in ["poster", "logo", "backdrop"] {
            let (kind, bytes) = artwork(TitleRoute::Local, "tt0816692", role, &|| true)
                .expect("matched title image");
            assert!(kind.starts_with("image/") && bytes.len() < LIMIT);
        }
    }
}
