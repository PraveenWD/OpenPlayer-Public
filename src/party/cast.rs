//! The sender follows one explicitly selected receiver. Newer receivers can
//! also accept transport controls for that single Cast item.
use super::{Adjustment, Catalog, Clock, Mode, Result, Room, Sample, Shared, closed, invalid};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
const FRESH: Duration = Duration::from_secs(3);
// A decoder can go quiet while seeking or rebuilding its buffers. Do not
// chase the old position during that interval or end sync on the first ping.
const SEEK_GRACE: Duration = Duration::from_secs(15);

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct ReceiverClock {
    #[serde(flatten)]
    sample: Sample,
    // An old sender ignores this field. Never send a new reply to an old
    // receiver, which would treat an unknown heartbeat as disconnection.
    #[serde(default, rename = "syncPause")]
    sync_pause: bool,
    #[serde(default, rename = "syncSeek")]
    sync_seek: bool,
    #[serde(default, rename = "listenOnly")]
    listen_only: bool,
    #[serde(default)]
    decoder: u64,
}

struct Receiver {
    clock: Clock,
    decoder: u64,
    listen_only: bool,
    sync_pause: bool,
    sync_seek: bool,
}

struct Transport<T> {
    value: T,
    sent: bool,
    at: Instant,
}

impl<T> Transport<T> {
    fn new(value: T) -> Self {
        Self {
            value,
            sent: false,
            at: Instant::now(),
        }
    }
}

#[derive(Default)]
pub(super) struct Cast {
    decoder: u64,
    listen_only: bool,
    local: Option<Clock>,
    receivers: BTreeMap<u32, Receiver>,
    following: Option<u32>,
    outgoing: Option<Transport<bool>>,
    seek: Option<Transport<i64>>,
    incoming: Option<(bool, Instant)>,
    incoming_seek: Option<(i64, Instant)>,
    paused_by_sender: bool,
}

impl Cast {
    fn follow(&mut self, device: Option<u32>) {
        self.following = device;
        self.outgoing = None;
        self.seek = None;
    }

    fn waiting(&self) -> bool {
        self.outgoing.is_some() || self.seek.is_some()
    }
}

impl Shared {
    pub(super) fn reset_cast_decoder(&self, listen_only: bool) -> Result<()> {
        let mut cast = self.cast.lock().map_err(|_| closed())?;
        *cast = Cast {
            decoder: cast.decoder.wrapping_add(1),
            listen_only,
            ..Cast::default()
        };
        Ok(())
    }
    // Only a receiver with a live Cast decoder needs low-latency transport.
    // Browsing a share, hosting and Watch Party retain their usual cadence.
    pub(super) fn control_interval(&self) -> Duration {
        if self.cast.lock().is_ok_and(|cast| {
            cast.local
                .as_ref()
                .is_some_and(|c| c.updated.elapsed() < FRESH)
        }) {
            Duration::from_millis(160)
        } else {
            super::PULSE
        }
    }

    // Report the generation so the host discards queued controls. Keep it
    // locally too, to discard in-flight replies for the previous decoder.
    pub(super) fn server_heartbeat(&self) -> Result<(String, u64)> {
        let catalog = self.catalog()?;
        if let Catalog::Server { items, .. } = catalog.as_ref()
            && items.len() == 1
            && items[0].cast_at.is_some()
            && items[0].cast_sync
            && let Ok(cast) = self.cast.lock()
            && let Some(clock) = &cast.local
            && clock.updated.elapsed() < FRESH
        {
            let report = ReceiverClock {
                sample: clock.now(),
                listen_only: cast.listen_only,
                sync_pause: true,
                sync_seek: true,
                decoder: cast.decoder,
            };
            return Ok((
                format!("cast:{}", serde_json::to_string(&report)?),
                cast.decoder,
            ));
        }
        Ok(("ping".into(), 0))
    }
    pub(super) fn cast_idle(&self, device: u32) -> Result<String> {
        {
            let cast = self.cast.lock().map_err(|_| closed())?;
            if cast.following == Some(device)
                && cast
                    .receivers
                    .get(&device)
                    .is_some_and(|r| r.clock.updated.elapsed() < SEEK_GRACE)
            {
                return Ok("pong".into());
            }
        }
        self.receive_clock(device, None)
    }
    pub(super) fn receive_clock(
        &self,
        device: u32,
        sample: Option<ReceiverClock>,
    ) -> Result<String> {
        let mut cast = self.cast.lock().map_err(|_| closed())?;
        if let Some(ReceiverClock {
            sample: value,
            listen_only,
            sync_pause,
            sync_seek,
            decoder,
        }) = sample
        {
            if !value.valid() {
                return Err(invalid());
            }
            let previous = cast.receivers.insert(
                device,
                Receiver {
                    clock: Clock {
                        value,
                        updated: Instant::now(),
                    },
                    decoder,
                    listen_only,
                    sync_pause,
                    sync_seek,
                },
            );
            if previous
                .as_ref()
                .is_none_or(|r| r.listen_only != listen_only)
            {
                self.changed();
            }
            if cast.following == Some(device) && previous.is_some_and(|r| r.decoder != decoder) {
                // Start over keeps the pairing. Pending transport belonged
                // to the closed decoder and must not move this new one.
                cast.follow(Some(device));
                *self.last_correction.lock().map_err(|_| closed())? = None;
            }
            if cast.following == Some(device)
                && let Some(request) = &mut cast.outgoing
            {
                if request.at.elapsed() >= SEEK_GRACE || !sync_pause {
                    cast.follow(None);
                    self.changed();
                } else if !request.sent {
                    request.sent = true;
                    return Ok(if request.value {
                        "cast-pause"
                    } else {
                        "cast-resume"
                    }
                    .into());
                } else if value.playing != request.value {
                    // A fresh receiver clock confirms the new state. Do not
                    // reapply a stale playing clock while the request travels.
                    cast.outgoing = None;
                }
            }
            if cast.following == Some(device)
                && let Some(seek) = &mut cast.seek
            {
                if !sync_seek || seek.at.elapsed() >= SEEK_GRACE {
                    cast.follow(None);
                    self.changed();
                } else if !seek.sent {
                    seek.sent = true;
                    return Ok(format!("cast-seek:{}", seek.value));
                } else if value.position.abs_diff(seek.value)
                    <= if value.playing {
                        (value.rate * 1000.).max(850.) as u64
                    } else {
                        140
                    }
                {
                    cast.seek = None;
                }
            }
        } else if cast.receivers.remove(&device).is_some() {
            if cast.following == Some(device) {
                cast.follow(None);
            }
            self.changed();
        }
        Ok("pong".into())
    }
    pub(super) fn receive_cast_seek(&self, decoder: u64, position: i64) -> Result<()> {
        if self.catalog()?.cast_at().is_none() || !(0..=604_800_000).contains(&position) {
            return Err(invalid());
        }
        let mut cast = self.cast.lock().map_err(|_| closed())?;
        if cast.decoder == decoder
            && cast
                .local
                .as_ref()
                .is_some_and(|c| c.updated.elapsed() < SEEK_GRACE)
        {
            cast.incoming_seek = Some((position, Instant::now()));
        }
        Ok(())
    }
    pub(super) fn receive_cast_pause(&self, decoder: u64, pause: bool) -> Result<()> {
        if self.catalog()?.cast_at().is_none() {
            return Err(invalid());
        }
        let mut cast = self.cast.lock().map_err(|_| closed())?;
        if cast.decoder == decoder
            && cast
                .local
                .as_ref()
                .is_some_and(|c| c.updated.elapsed() < SEEK_GRACE)
        {
            cast.incoming = Some((pause, Instant::now()));
        }
        Ok(())
    }
    pub(super) fn cast_status(&self, status: &mut serde_json::Value, devices: &[u32]) {
        if let Ok(cast) = self.cast.lock() {
            let ready: Vec<_> = devices
                .iter()
                .filter(|id| {
                    cast.receivers
                        .get(id)
                        .is_some_and(|r| r.clock.updated.elapsed() < FRESH)
                })
                .collect();
            status["syncDevices"] = serde_json::json!(ready);
            let following = cast.following.filter(|id| devices.contains(id));
            status["following"] = serde_json::json!(following);
            // Only the chosen receiver can redirect sender audio. The
            // published flag also covers receivers predating listenOnly.
            status["senderMuted"] = following
                .is_some_and(|id| {
                    status["items"][0]["audioOnly"] == true
                        || cast.receivers.get(&id).is_some_and(|r| r.listen_only)
                })
                .into();
        }
    }
}

impl Room {
    /// Device zero releases the sender from sync. Room ID prevents a stale
    /// panel from following a reused device number in another session.
    pub fn follow_cast(&self, room: &str, device: u32) -> Result<()> {
        let Mode::Host { id, server, .. } = &self.mode else {
            return Err(invalid());
        };
        if !self.alive()
            || self.cast_position().is_none()
            || room != id
            || device != 0 && !server.devices().contains(&device)
        {
            return Err(invalid());
        }
        let mut cast = self.state.cast.lock().map_err(|_| closed())?;
        if device != 0
            && cast
                .receivers
                .get(&device)
                .is_none_or(|r| r.clock.updated.elapsed() >= FRESH)
        {
            return Err(invalid());
        }
        cast.follow((device != 0).then_some(device));
        *self.state.last_correction.lock().map_err(|_| closed())? = None;
        self.state.changed();
        Ok(())
    }
    /// Called by an explicit transport action on the single published item.
    /// Decoder buffering, menu pauses and clock corrections never call this.
    pub fn cast_pause(&self, pause: bool) {
        if self.cast_position().is_none() || !self.alive() {
            return;
        }
        let Ok(mut cast) = self.state.cast.lock() else {
            return;
        };
        if self.is_guest() {
            cast.incoming = None;
            cast.paused_by_sender = false;
            return;
        }
        let Some(device) = cast.following else { return };
        // A previously paired receiver can go quiet while decoding a seek.
        // Queue this explicit action without trusting its stale clock for drift.
        if cast
            .receivers
            .get(&device)
            .is_some_and(|r| r.sync_pause && r.clock.updated.elapsed() < SEEK_GRACE)
        {
            cast.outgoing = Some(Transport::new(pause));
        } else {
            // A receiver with a read-only clock cannot acknowledge this action.
            // Let the local button win without interrupting the other screen.
            cast.follow(None);
            self.state.changed();
        }
    }
    /// User-initiated absolute time in milliseconds. A relative jump is
    /// resolved once on the sender, so repeated skips cannot add up twice.
    pub fn cast_seek(&self, position: i64) -> bool {
        if !(0..=604_800_000).contains(&position) || self.cast_position().is_none() || !self.alive()
        {
            return false;
        }
        let Ok(mut cast) = self.state.cast.lock() else {
            return false;
        };
        if self.is_guest() {
            cast.incoming_seek = None;
            return false;
        }
        let Some(device) = cast.following else {
            return false;
        };
        if cast
            .receivers
            .get(&device)
            .is_none_or(|r| !r.sync_seek || r.clock.updated.elapsed() >= SEEK_GRACE)
        {
            // Keep an older peer connected without sending an unsupported frame.
            cast.follow(None);
            self.state.changed();
            return false;
        }
        cast.seek = Some(Transport::new(position));
        true
    }
    /// Only call this for the single published item, never another local file.
    pub fn cast_tick(&self, position: i64, playing: bool, rate: f64) -> Adjustment {
        let unchanged = Adjustment::default();
        if self.cast_position().is_none() || !self.alive() {
            return unchanged;
        }
        let Ok(mut cast) = self.state.cast.lock() else {
            return unchanged;
        };
        if self.is_guest() {
            let value = Sample {
                position,
                playing,
                rate,
            };
            if self.selected.load(std::sync::atomic::Ordering::Acquire) == 1 && value.valid() {
                let mut action = Adjustment::default();
                if let Some((target, at)) = cast.incoming_seek.take()
                    && at.elapsed() < SEEK_GRACE
                {
                    action.seek = Some(target);
                }
                if let Some((pause, at)) = cast.incoming.take()
                    && at.elapsed() < SEEK_GRACE
                    && playing == pause
                    && (pause || cast.paused_by_sender)
                {
                    // Never start a title manually paused by the receiver.
                    cast.paused_by_sender = pause;
                    action.pause = Some(pause);
                }
                if action != unchanged {
                    return action;
                }
                if playing {
                    cast.paused_by_sender = false;
                }
                let wake = cast.local.as_ref().is_none_or(|c| {
                    c.value.playing != playing || c.now().position.abs_diff(position) > 750
                });
                cast.local = Some(Clock {
                    value,
                    updated: Instant::now(),
                });
                if wake {
                    self.state.wake.notify_one();
                }
            }
            return unchanged;
        }
        let Some(device) = cast.following else {
            return unchanged;
        };
        if cast.waiting() {
            if cast
                .outgoing
                .as_ref()
                .is_some_and(|v| v.at.elapsed() >= SEEK_GRACE)
                || cast
                    .seek
                    .as_ref()
                    .is_some_and(|v| v.at.elapsed() >= SEEK_GRACE)
            {
                cast.follow(None);
                self.state.changed();
            }
            return unchanged;
        }
        let Some(clock) = cast
            .receivers
            .get(&device)
            .map(|r| &r.clock)
            .filter(|c| c.updated.elapsed() < SEEK_GRACE)
        else {
            cast.follow(None);
            self.state.changed();
            return unchanged;
        };
        if clock.updated.elapsed() >= FRESH {
            return unchanged;
        }
        let target = clock.now();
        drop(cast);
        self.correct_clock(target, position, playing, rate)
    }
}
