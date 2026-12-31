//! Checked byte ranges. A server can return less than requested. Assemble
//! adjacent fragments without accepting holes, mismatched validators or a
//! changed length. A large 200 response is read progressively, never as a blob.
use super::{
    MAX_BYTES, MAX_LINK, Network, bad,
    http::{self, Client},
    tracker::Tracker,
};
use bytes::{Buf, Bytes};
use http_body_util::{BodyExt, Empty};
use hyper::{
    Request, StatusCode,
    body::Incoming,
    header::{self, HeaderValue},
};
use std::io;
use url::Url;

pub(super) const LIMIT: u64 = 32 * 1024 * 1024 * 1024 * 1024;

pub(super) fn allowed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.as_str().len() <= MAX_LINK
}

pub(super) struct Part {
    pub url: Url,
    pub bytes: Vec<u8>,
    pub total: u64,
    pub tag: Option<HeaderValue>,
    pub rest: Option<Continuous>,
}
pub(super) struct Continuous {
    body: Incoming,
    pending: Bytes,
}
impl Continuous {
    pub async fn read(&mut self, length: usize) -> io::Result<Vec<u8>> {
        let mut output = Vec::with_capacity(length);
        while output.len() < length {
            if self.pending.is_empty() {
                let frame = self
                    .body
                    .frame()
                    .await
                    .ok_or_else(bad)?
                    .map_err(|_| bad())?;
                let Ok(bytes) = frame.into_data() else {
                    continue;
                };
                self.pending = bytes;
            }
            let n = (length - output.len()).min(self.pending.len());
            output.extend_from_slice(&self.pending[..n]);
            self.pending.advance(n);
        }
        Ok(output)
    }
}

fn extent(header: &HeaderValue) -> Option<(u64, u64, u64)> {
    let (unit, field) = header.to_str().ok()?.trim().split_once(' ')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (span, total) = field.trim().split_once('/')?;
    let (a, b) = span.split_once('-')?;
    Some((a.parse().ok()?, b.parse().ok()?, total.parse().ok()?))
}

pub(super) async fn fetch(
    client: &mut Client,
    mut url: Url,
    net: Network,
    start: u64,
    length: usize,
    tag: Option<&HeaderValue>,
) -> io::Result<Part> {
    if net == Network::TorrentOnce {
        return Err(bad());
    }
    let end = start
        .checked_add(length.checked_sub(1).ok_or_else(bad)? as u64)
        .ok_or_else(bad)?;
    let mut bytes = Vec::new();
    let mut expected = None;
    let mut tag = tag.cloned();
    let mut redirects = 0;
    for _ in 0..68 {
        let offset = start + bytes.len() as u64;
        url.set_fragment(None);
        if !allowed(&url) {
            return Err(bad());
        }
        let uri = Tracker::parse(url.as_str().as_bytes()).ok_or_else(bad)?.0;
        let mut req = Request::get(uri.path_and_query().ok_or_else(bad)?.as_str())
            .header(header::HOST, uri.authority().ok_or_else(bad)?.as_str())
            .header(header::ACCEPT_ENCODING, "identity")
            .header(header::RANGE, format!("bytes={offset}-{end}"));
        if let Some(validator) = &tag {
            req = req.header(header::IF_RANGE, validator)
        }
        let request = req.body(Empty::<Bytes>::new()).map_err(|_| bad())?;
        let (head, body) = client.get(&uri, request, net).await?.into_parts();
        let headers = &head.headers;
        if matches!(head.status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            redirects += 1;
            let location = headers
                .get(header::LOCATION)
                .and_then(|s| s.to_str().ok())
                .ok_or_else(bad)?;
            let next = url.join(location).map_err(|_| bad())?;
            if redirects > 4 || url.scheme() == "https" && next.scheme() != "https" {
                return Err(bad());
            }
            url = next;
            continue;
        }
        if headers
            .get(header::CONTENT_ENCODING)
            .is_some_and(|h| !h.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Err(bad());
        }
        let etag = headers
            .get(header::ETAG)
            .filter(|s| s.as_bytes().starts_with(b"\"") && s.as_bytes().len() <= 512)
            .cloned();
        if let Some(validator) = &tag
            && headers.get(header::ETAG).is_some_and(|s| s != validator)
        {
            return Err(bad());
        }
        if head.status == StatusCode::OK && offset == 0 && tag.is_none() {
            let announced = headers
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            if let Some(total) = announced
                && total > MAX_BYTES as u64
            {
                if total > LIMIT || length as u64 > total {
                    return Err(bad());
                }
                let mut rest = Continuous {
                    body,
                    pending: Bytes::new(),
                };
                let bytes = rest.read(length).await?;
                return Ok(Part {
                    url,
                    bytes,
                    total,
                    tag: etag,
                    rest: Some(rest),
                });
            }
            let bytes = http::collect(body, MAX_BYTES).await?;
            if bytes.is_empty() || announced.is_some_and(|n| n != bytes.len() as u64) {
                return Err(bad());
            }
            return Ok(Part {
                url,
                total: bytes.len() as u64,
                bytes,
                tag: etag,
                rest: None,
            });
        }
        if head.status != StatusCode::PARTIAL_CONTENT {
            return Err(bad());
        }
        let (a, b, total) = headers
            .get(header::CONTENT_RANGE)
            .and_then(extent)
            .ok_or_else(bad)?;
        if total == 0
            || total > LIMIT
            || a != offset
            || b < a
            || b >= total
            || b > end
            || expected.is_some_and(|t| t != total)
        {
            return Err(bad());
        }
        expected = Some(total);
        if tag.is_none() {
            tag = etag
        }
        let amount = (b - a + 1) as usize;
        let chunk = http::collect(body, amount).await?;
        if chunk.len() != amount {
            return Err(bad());
        }
        if bytes.is_empty() {
            bytes = chunk
        } else {
            bytes.extend(chunk)
        }
        if b == end || b == total - 1 {
            return Ok(Part {
                url,
                bytes,
                total,
                tag,
                rest: None,
            });
        }
    }
    Err(bad())
}
