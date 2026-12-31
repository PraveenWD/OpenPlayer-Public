//! An opt-in transport control on the existing paired socket. Each peer has a
//! separate, revocable grant. File selection, playback rate, output and session
//! management are never part of this protocol.
use super::{Adjustment, Mode, Result, Room, Sample, Shared, closed, invalid};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const MAX_SEEK: i64 = 604_800_000;
const MAX_STEP: i64 = 60_000;
const FRESH: Duration = Duration::from_secs(3);

// Older guests ignore additional clock fields. A missing grant (older host)
// always leaves a new guest in view-only mode.
#[derive(Deserialize, Serialize)]
pub(super) struct Reply {
    #[serde(flatten)]
    pub clock: Sample,
    #[serde(default)]
    device: u32,
    #[serde(default)]
    grant: u32,
    #[serde(default)]
    pub chat: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<super::social::Message>,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Intent {
    grant: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pause: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seek: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<i64>,
}
impl Intent {
    fn valid(&self) -> bool {
        self.grant != 0
            && (self.pause.is_some() || self.seek.is_some() || self.step.is_some())
            && self.seek.is_none_or(|v| (0..=MAX_SEEK).contains(&v))
            && self.step.is_none_or(|v| {
                self.seek.is_none() && v != 0 && (-MAX_STEP..=MAX_STEP).contains(&v)
            })
    }
    pub fn apply(self, change: &mut Adjustment, current: i64) {
        if self.pause.is_some() {
            change.pause = self.pause;
        }
        if let Some(at) = self.seek {
            change.seek = Some(at);
        } else if let Some(step) = self.step {
            change.seek = Some(
                change
                    .seek
                    .unwrap_or(current)
                    .saturating_add(step)
                    .clamp(0, MAX_SEEK),
            );
        }
    }
}

/// One bounded slot on each end of a paired control connection. Coalesce
/// repeated scrubs/steps before the next clock tick, never replay a backlog.
#[derive(Default)]
pub(super) struct Controls {
    device: u32,
    generation: u32,
    grant: u32,
    pending: Option<(Instant, Intent)>,
}
impl Controls {
    pub fn allowed(&self) -> bool {
        self.grant != 0
    }
    pub fn permit(&mut self, allowed: bool) -> Result<()> {
        if allowed != self.allowed() {
            self.pending = None;
            self.generation = self.generation.checked_add(1).ok_or_else(closed)?;
            self.grant = if allowed { self.generation } else { 0 };
        }
        Ok(())
    }
    pub fn reply(&self, device: u32, clock: Sample) -> Reply {
        Reply {
            clock,
            device,
            grant: self.grant,
            chat: false,
            messages: Vec::new(),
        }
    }
    pub fn queue(&mut self, request: Intent) -> Result<()> {
        if !request.valid() || request.grant != self.grant {
            return Err(invalid());
        }
        let mut next = self.take().map(|(_, v)| v).unwrap_or_default();
        next.grant = self.grant;
        if request.pause.is_some() {
            next.pause = request.pause;
        }
        if let Some(target) = request.seek {
            next.seek = Some(target);
            next.step = None;
        }
        if let Some(step) = request.step {
            if let Some(pos) = next.seek {
                next.seek = Some((pos + step).clamp(0, MAX_SEEK));
            } else {
                let sum = (next.step.unwrap_or(0) + step).clamp(-MAX_STEP, MAX_STEP);
                next.step = (sum != 0).then_some(sum);
            }
        }
        self.pending = next.valid().then(|| (Instant::now(), next));
        Ok(())
    }
    pub fn take(&mut self) -> Option<(Instant, Intent)> {
        self.pending
            .take()
            .filter(|(when, action)| when.elapsed() < FRESH && self.grant == action.grant)
    }
}
impl Shared {
    pub fn receive_grant(&self, reply: &Reply) -> Result<()> {
        self.receive_chat(reply)?;
        let mut controls = self.controls.lock().map_err(|_| closed())?;
        if reply.device != controls.device || reply.grant != controls.grant {
            controls.device = reply.device;
            controls.grant = reply.grant;
            controls.pending = None;
            self.changed();
        }
        Ok(())
    }
    pub fn clock_request(&self) -> Result<String> {
        let mut controls = self.controls.lock().map_err(|_| closed())?;
        let Some((_, action)) = controls.take() else {
            return self.chat.lock().map_err(|_| closed())?.outgoing();
        };
        Ok(serde_json::to_string(&action)?)
    }
    pub fn guest_status(&self) -> (u32, bool) {
        self.controls
            .lock()
            .map(|v| (v.device, v.allowed()))
            .unwrap_or_default()
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", deny_unknown_fields)]
enum Command {
    #[serde(rename = "partyMessage")]
    Message { content: super::social::Content },
    #[serde(rename = "shareControl")]
    Grant {
        room: String,
        device: u32,
        allowed: bool,
    },
    #[serde(rename = "partyControl")]
    Request {
        device: u32,
        operation: Transport,
        value: i64,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Transport {
    Pause,
    Seek,
    SeekBy,
}

impl Room {
    /// Process a local UI action. A network peer cannot supply a device ID
    /// or grant privileges. Only the authenticated peer socket identifies it.
    pub fn transport(&self, input: &serde_json::Value) -> Result<()> {
        if self.is_server() || !self.alive() {
            return Err(invalid());
        }
        match (
            &self.mode,
            Command::deserialize(input).map_err(|_| invalid())?,
        ) {
            (_, Command::Message { content }) => self.say(content),
            (
                Mode::Host { id, server, .. },
                Command::Grant {
                    room,
                    device,
                    allowed,
                },
            ) if *id == room => server.grant(device, allowed),
            (
                Mode::Guest(_),
                Command::Request {
                    device,
                    operation,
                    value,
                },
            ) => {
                let mut c = self.state.controls.lock().map_err(|_| closed())?;
                if device == 0 || c.device != device {
                    return Err(invalid());
                }
                let mut command = Intent {
                    grant: c.grant,
                    ..Intent::default()
                };
                match operation {
                    Transport::Pause if (0..=1).contains(&value) => {
                        command.pause = Some(value != 0)
                    }
                    Transport::Seek => command.seek = Some(value),
                    Transport::SeekBy => command.step = Some(value),
                    _ => return Err(invalid()),
                }
                c.queue(command)?;
                self.state.wake.notify_one();
                Ok(())
            }
            _ => Err(invalid()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grant_scope_and_freshness_survive_repeated_scrubs_and_revocation() {
        let mut c = Controls::default();
        let step = Intent {
            grant: 1,
            step: Some(10_000),
            ..Default::default()
        };
        assert!(c.queue(step).is_err());
        c.permit(true).unwrap();
        c.queue(step).unwrap();
        c.queue(step).unwrap();
        assert_eq!(c.take().unwrap().1.step, Some(20_000));
        c.queue(step).unwrap();
        c.permit(false).unwrap();
        c.permit(true).unwrap();
        assert!(c.take().is_none());
        assert!(c.queue(step).is_err());
        let fresh = Intent {
            grant: c.grant,
            ..step
        };
        c.queue(fresh).unwrap();
        c.pending.as_mut().unwrap().0 -= Duration::from_secs(5);
        assert!(c.take().is_none());
        assert!(
            c.queue(Intent {
                grant: c.grant,
                seek: Some(1),
                ..step
            })
            .is_err()
        );
        assert!(
            c.queue(Intent {
                grant: c.grant,
                step: Some(i64::MIN),
                ..step
            })
            .is_err()
        );
        assert!(serde_json::from_str::<Intent>(r#"{"grant":1,"device":4,"pause":true}"#).is_err());
    }
}
