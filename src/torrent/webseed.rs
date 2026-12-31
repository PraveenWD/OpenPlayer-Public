//! BEP 19 HTTP seeds. Validate the complete piece, including any bytes shared
//! with a neighbouring file. Only expose the selected file to the decoder.
use super::{
    Network, Shared, bad, bencode::Value, http::Client, meta::label, ranges, tracker::Tracker,
};
use std::{io, sync::Arc, time::Duration};
use tokio::time::timeout;
use url::Url;

#[derive(Default)]
pub(super) struct Seeds {
    pub bases: Vec<Url>,
    files: Vec<File>,
    root: Option<String>,
}
struct File {
    offset: u64,
    size: u64,
    names: Vec<String>,
    padding: bool,
    link: bool,
}
impl Seeds {
    pub fn parse(
        root: &Value<'_>,
        info: &Value<'_>,
        v2: Option<&super::v2::Layout>,
    ) -> Option<Self> {
        let list = root.get(b"url-list")?;
        let mut bases = Vec::new();
        for entry in list
            .list()
            .unwrap_or(std::slice::from_ref(list))
            .iter()
            .take(16)
        {
            if let Some(raw) = entry.bytes().filter(|b| b.len() <= super::MAX_LINK)
                && let Ok(name) = std::str::from_utf8(raw)
                && !name.contains(['\\', '#'])
                && !name.chars().any(char::is_control)
                && let Ok(url) = Url::parse(name)
                && ranges::allowed(&url)
                && Tracker::parse(url.as_str().as_bytes()).is_some()
                && !bases.contains(&url)
            {
                bases.push(url);
                if bases.len() == 4 {
                    break;
                }
            }
        }
        if bases.is_empty() {
            return None;
        }
        let name = label(info.get(b"name.utf-8").or_else(|| info.get(b"name"))?)?;
        let mut files = Vec::new();
        if let Some(layout) = v2 {
            let size = info.get(b"piece length")?.uint()?;
            let single = layout.files.len() == 1 && layout.files[0].path.len() == 1;
            for file in &layout.files {
                files.push(File {
                    offset: file.first as u64 * size,
                    size: file.len,
                    names: file.path.clone(),
                    padding: false,
                    link: false,
                });
            }
            Some(Self {
                bases,
                files,
                root: (!single).then_some(name),
            })
        } else if let Some(entries) = info.get(b"files") {
            let mut offset = 0u64;
            for value in entries.list()? {
                let parts = value
                    .get(b"path.utf-8")
                    .or_else(|| value.get(b"path"))?
                    .list()?;
                let names = parts.iter().map(label).collect::<Option<Vec<_>>>()?;
                let size = value.get(b"length")?.uint()?;
                let attr = value
                    .get(b"attr")
                    .and_then(Value::bytes)
                    .unwrap_or_default();
                if size != 0 {
                    files.push(File {
                        offset,
                        size,
                        names,
                        padding: attr.contains(&b'p'),
                        link: attr.contains(&b'l'),
                    });
                }
                offset = offset.checked_add(size)?;
            }
            Some(Self {
                bases,
                files,
                root: Some(name),
            })
        } else {
            files.push(File {
                offset: 0,
                size: info.get(b"length")?.uint()?,
                names: vec![name],
                padding: false,
                link: false,
            });
            Some(Self {
                bases,
                files,
                root: None,
            })
        }
    }

    fn url(&self, base: &Url, file: &File) -> io::Result<Url> {
        let mut result = base.clone();
        if self.root.is_some() || base.path().ends_with('/') {
            let mut path = result.path_segments_mut().map_err(|_| bad())?;
            path.pop_if_empty();
            if let Some(root) = &self.root {
                path.push(root);
            }
            path.extend(file.names.iter());
        }
        Ok(result)
    }

    async fn piece(
        &self,
        shared: &Shared,
        base: &Url,
        client: &mut Client,
        net: Network,
        index: u32,
    ) -> io::Result<Vec<u8>> {
        let mut pos = u64::from(index) * shared.meta.size as u64;
        let len = shared.meta.length(index);
        let mut bytes = Vec::with_capacity(len);
        let first = self.files.partition_point(|f| f.offset + f.size <= pos);
        for f in self.files[first..].iter().take(64) {
            if f.link || f.offset > pos {
                return Err(bad());
            }
            let start = pos - f.offset;
            let amount = (f.size - start).min((len - bytes.len()) as u64) as usize;
            if f.padding {
                bytes.resize(bytes.len() + amount, 0);
            } else {
                let part =
                    ranges::fetch(client, self.url(base, f)?, net, start, amount, None).await?;
                if part.total != f.size || part.bytes.len() < amount {
                    return Err(bad());
                }
                bytes.extend_from_slice(&part.bytes[..amount]);
            }
            pos += amount as u64;
            if bytes.len() == len {
                break;
            }
        }
        if bytes.len() != len || !shared.meta.verify(index, &bytes) {
            return Err(bad());
        }
        Ok(bytes)
    }
}

pub(super) async fn download(shared: Arc<Shared>, source: usize, net: Network) -> io::Result<()> {
    let seeds = &shared.meta.seeds;
    let mut client = Client::default();
    loop {
        let ready = shared.work.notified();
        let Some(index) = shared.claim(|_| true)? else {
            ready.await;
            continue;
        };
        let read = seeds.piece(&shared, &seeds.bases[source], &mut client, net, index);
        let data = tokio::select! {
            biased;
            result = timeout(Duration::from_secs(16), read) => result.ok().and_then(Result::ok),
            _ = shared.obsolete(index) => {
                // A partial HTTP response cannot be reused for the new range.
                client = Client::default();
                shared.complete(index, None);
                continue;
            }
        };
        let valid = data.is_some();
        shared.complete(index, data);
        if !valid {
            return Err(bad());
        }
    }
}
