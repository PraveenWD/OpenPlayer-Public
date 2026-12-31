//! The UI sees display titles and opaque numbers. Metainfo remains native.
use super::{App, Event};
use open_player_core::torrent::{self, Torrent};
use serde_json::{Value, json};
use std::{io::Read, thread};
use tao::{event_loop::EventLoopProxy, window::Window};

pub(super) type Picked = Result<Option<Box<Torrent>>, &'static str>;
fn choose() -> Picked {
    let Some(path) = rfd::FileDialog::new()
        .set_title("Choose a torrent")
        .add_filter("Torrent", &["torrent"])
        .pick_file()
    else {
        return Ok(None);
    };
    let file = std::fs::File::open(path).map_err(|_| "Could not open the torrent.")?;
    if !file.metadata().is_ok_and(|v| v.is_file()) {
        return Err("Choose a .torrent file.");
    }
    let mut data = Vec::new();
    file.take(torrent::MAX_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "Could not read the torrent.")?;
    Torrent::parse(&data).map(|s| Some(Box::new(s)))
}

#[derive(Default)]
pub(super) struct Picker {
    serial: u64,
    lookup: u64,
    pending: Option<Box<Torrent>>,
    restart: bool,
}
impl Drop for Picker {
    fn drop(&mut self) {
        self.clear();
    }
}
impl Picker {
    fn clear(&mut self) {
        torrent::cancel_lookup(std::mem::take(&mut self.lookup));
        self.serial = self.serial.wrapping_add(1);
        self.pending = None;
        self.restart = false;
    }
    pub fn selected(&mut self, serial: u64, reply: Picked) -> Option<Value> {
        if self.serial != serial {
            return None;
        }
        self.clear();
        Some(match reply {
            Ok(Some(info)) => {
                let view = info.view();
                self.pending = Some(info);
                view
            }
            Ok(None) => Value::Null,
            Err(error) => json!({"error":error}),
        })
    }
    pub fn command(
        &mut self,
        action: &str,
        data: &Value,
        app: &mut App,
        window: &Window,
        events: &EventLoopProxy<Event>,
    ) -> Value {
        if action == "torrentClear" {
            self.clear();
            return Value::Null;
        }
        if app.active.is_some() && !app.sample {
            return json!({"error":"Close the current video first."});
        }
        if action == "reviewStream" {
            self.clear();
            let Some((mut info, slot)) = data["id"]
                .as_i64()
                .filter(|_| {
                    data.as_object()
                        .is_some_and(|d| d.len() == 2 || d.len() == 3 && data["restart"] == true)
                })
                .and_then(|id| app.db.saved_stream(id, |d| protect(d, false)))
            else {
                return json!({"error":"Choose that stream again."});
            };
            if !info.review_slot(slot) {
                return json!({"error":torrent::PROXY_REQUIRED});
            }
            let mut view = info.view();
            view["savedId"] = data["id"].clone();
            self.restart = data["restart"] == true;
            self.pending = Some(Box::new(info));
            return view;
        }
        if matches!(action, "torrentPick" | "streamLink" | "magnetOnce") {
            self.clear();
            let once = action == "magnetOnce";
            let link = if action != "torrentPick" {
                let Some(raw) = data["url"].as_str().filter(|u| {
                    !u.trim().is_empty()
                        && u.len() <= torrent::MAX_LINK
                        && data.as_object().is_some_and(|m| m.len() == 2)
                }) else {
                    return json!({"error":"Enter a valid video or torrent link."});
                };
                self.lookup = torrent::new_lookup();
                Some((raw.to_owned(), self.lookup))
            } else {
                None
            };
            let events = events.clone();
            let serial = self.serial;
            if thread::Builder::new()
                .name("stream-picker".into())
                .spawn(move || {
                    let reply = match link {
                        Some((raw, key)) => if once {
                            torrent::resolve_magnet_once(&raw, key)
                        } else {
                            torrent::resolve_link(&raw, key)
                        }
                        .map(|m| Some(Box::new(m))),
                        None => choose(),
                    };
                    let _ = events.send_event(Event::Torrent(serial, reply));
                })
                .is_err()
            {
                self.clear();
                return json!({"error":"Could not open the stream."});
            }
            return json!({"pending":true,"link":self.lookup!=0});
        }
        let Some(slot) = self.pending.as_ref().and_then(|torrent| {
            let slot = u32::try_from(data["id"].as_u64()?).ok()?;
            if !matches!(action, "torrentPlay" | "torrentPlayOnce")
                || data["token"].as_u64() != Some(torrent.token())
                || data.as_object()?.len() != 3
            {
                return None;
            }
            torrent.title(slot).map(|_| slot)
        }) else {
            return json!({"error":"Choose a video again."});
        };
        let Some(info) = self.pending.as_mut() else {
            return Value::Null;
        };
        if let Err(error) = info.choose_route(action == "torrentPlayOnce") {
            let mut view = info.view();
            view["error"] = error.into();
            return view;
        }
        let Some(info) = self.pending.take() else {
            return Value::Null;
        };
        if app.sample {
            app.stop(window);
        }
        let Ok(id) = app
            .db
            .remember_stream(&info, slot, |data| protect(data, true))
        else {
            return json!({"error":"Could not save this stream on this device. Try again."});
        };
        app.reload(Some(id), window);
        let Some(i) = app.items.iter().position(|v| v.id == id) else {
            return json!({"error":"Could not open the saved stream."});
        };
        app.open_source(
            i,
            window,
            false,
            std::mem::take(&mut self.restart),
            Some((*info, slot)),
        );
        Value::Null
    }
}

/// DPAPI binds private link parameters and tracker credentials to the current
/// Windows account. The UI, logs and portable distribution only see a video ID.
pub(super) fn protect(data: &[u8], seal: bool) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    if data.is_empty() {
        return None;
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).ok()?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI borrows the input only for this call, and returns a buffer
    // allocated with LocalAlloc. Copy then release it before returning.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let saved = bytes.to_vec();
        zeroize::Zeroize::zeroize(bytes);
        LocalFree(output.pbData.cast());
        Some(saved)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn resume_data_is_bound_to_windows_and_detects_changes() {
        let original = b"Test playback source";
        let mut blob = super::protect(original, true).unwrap();
        assert!(!blob.windows(original.len()).any(|b| b == original));
        assert_eq!(super::protect(&blob, false).unwrap(), original);
        *blob.last_mut().unwrap() ^= 1;
        assert!(super::protect(&blob, false).is_none());
    }
}
