//! Saved stream artwork uses the configured HTTPS tunnel, even if the user
//! allowed a one-time direct connection to a torrent swarm. No direct retry.
use super::{Network, http, proxy};
use bytes::Bytes;
use http_body_util::Empty;
use hyper::{Request, StatusCode, Uri, header};
use std::time::Duration;

const PICTURE: &str = "image/webp,image/png,image/jpeg";
const JSON: &str = "application/json";

// The native title clients construct these URLs. Keep the proxy entry point
// narrow as well, especially across the Android native boundary.
fn destination(url: &str) -> Option<(Uri, &'static str, usize)> {
    if url.len() > 32 * 1024 || url.contains(['\\', '#']) || url.chars().any(char::is_control) {
        return None;
    }
    let uri = url.parse::<Uri>().ok()?;
    let path = uri.path();
    if uri.scheme_str() != Some("https")
        || !path.starts_with('/')
        || path.starts_with("//")
        || path.split('/').any(|part| matches!(part, "." | ".."))
    {
        return None;
    }
    let limit = crate::facts::LIMIT;
    let (accept, limit) = match uri.authority()?.as_str() {
        "v3-cinemeta.strem.io"
            if (path.starts_with("/catalog/") || path.starts_with("/meta/"))
                && path.ends_with(".json")
                && uri.query().is_none() =>
        {
            (JSON, limit)
        }
        "query.wikidata.org" if path == "/sparql" && uri.query().is_some() => {
            ("application/sparql-results+json, application/json", limit)
        }
        "commons.wikimedia.org" if path == "/w/api.php" && uri.query().is_some() => (JSON, limit),
        "thumb.wikimedia.org"
            if path.starts_with("/wikipedia/commons/thumb/") && uri.query().is_none() =>
        {
            (PICTURE, 192 * 1024)
        }
        "images.metahub.space"
            if uri.query().is_none()
                && path.ends_with("/img")
                && [
                    "/poster/small/",
                    "/poster/medium/",
                    "/logo/medium/",
                    "/background/medium/",
                ]
                .iter()
                .any(|prefix| {
                    path.strip_prefix(prefix)
                        .and_then(|s| s.strip_suffix("/img"))
                        .is_some_and(crate::facts::valid_id)
                }) =>
        {
            (PICTURE, limit)
        }
        _ => return None,
    };
    Some((uri, accept, limit))
}

pub fn stream_artwork(url: &str, wanted: impl Fn() -> bool) -> Option<Vec<u8>> {
    let (uri, accept, limit) = destination(url)?;
    let net @ Network::Protected(_) = proxy::current().ok()? else {
        return None;
    };
    let current = || wanted() && proxy::current().ok() == Some(net);
    if !current() || tokio::runtime::Handle::try_current().is_ok() {
        return None;
    }
    // The alternate stays on the same approved host and protected route,
    // under the original deadline. Never follow a redirect or change title.
    let alternate = (uri.host()? == "images.metahub.space")
        .then(|| crate::facts::alternate_poster(uri.path()))
        .flatten()
        .and_then(|path| destination(&format!("https://images.metahub.space{path}")))
        .map(|(other, _, _)| other);
    // Called on a native artwork worker, never the UI or playback thread.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let result = runtime.block_on(async {
        let fetch = async {
            let mut client = http::Client::default();
            for target in std::iter::once(&uri).chain(alternate.iter()) {
                if !current() {
                    return None;
                }
                let request = Request::get(target.path_and_query()?.as_str())
                    .header(header::HOST, target.host()?)
                    .header(header::ACCEPT, accept)
                    .header(header::ACCEPT_ENCODING, "identity")
                    .body(Empty::<Bytes>::new())
                    .ok()?;
                let response = client.get(target, request, net).await.ok()?;
                if !current() {
                    return None;
                }
                match response.status() {
                    StatusCode::NOT_FOUND | StatusCode::GONE => continue,
                    StatusCode::OK => {}
                    _ => return None,
                }
                if let Some(length) = response.headers().get(header::CONTENT_LENGTH)
                    && length.to_str().ok()?.parse::<usize>().ok()? > limit
                {
                    return None;
                }
                let bytes = http::collect(response.into_body(), limit).await.ok()?;
                if target.host() == Some("images.metahub.space")
                    && crate::facts::complete_artwork_type(&bytes).is_none()
                {
                    continue;
                }
                return (!bytes.is_empty() && current()).then_some(bytes);
            }
            None
        };
        let cancelled = async {
            while current() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::select! {
            result = fetch => result,
            _ = cancelled => None,
            _ = tokio::time::sleep(Duration::from_secs(9)) => None,
        }
    });
    runtime.shutdown_timeout(Duration::from_millis(80));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted_to_existing_title_endpoints() {
        for url in [
            "https://v3-cinemeta.strem.io/catalog/movie/top/search=Last%20Tide.json",
            "https://v3-cinemeta.strem.io/meta/series/tt1234567.json",
            "https://images.metahub.space/poster/small/tt1234567/img",
            "https://images.metahub.space/poster/medium/tt1234567/img",
            "https://images.metahub.space/logo/medium/tt1234567/img",
            "https://images.metahub.space/background/medium/tt1234567/img",
            "https://query.wikidata.org/sparql?query=example",
            "https://commons.wikimedia.org/w/api.php?action=query",
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/example.jpg",
        ] {
            assert!(destination(url).is_some());
            assert!(stream_artwork(url, || false).is_none());
        }
        for url in [
            "http://v3-cinemeta.strem.io/meta/movie/tt1234567.json",
            "https://example.org/movie.png",
            "https://images.metahub.space/poster/small/not-a-title/img",
            "https://images.metahub.space/poster/medium/tt1234567/img?other",
            "https://images.metahub.space/poster/medium/tt1234567/extra/img",
            "https://images.metahub.space:443/poster/small/tt1234567/img",
            "https://query.wikidata.org/other",
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/../image.jpg",
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/image.jpg?more",
        ] {
            assert!(destination(url).is_none());
        }
    }
}
