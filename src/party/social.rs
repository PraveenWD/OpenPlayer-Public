//! Ephemeral group chat rides on the paired Watch Party control socket.
//! No names, URLs for media, files or arbitrary HTML are exchanged.
use super::{Kind, Result, Room, Shared, closed, invalid};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const HISTORY: usize = 24;
const BATCH: usize = 4;
const COOLDOWN: Duration = Duration::from_millis(300);

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Content {
    kind: String,
    text: String,
}
impl Content {
    fn valid(&self) -> bool {
        match self.kind.as_str() {
            "text" => {
                !self.text.trim().is_empty()
                    && self.text.chars().count() <= 120
                    && !self.text.chars().any(|c| {
                        c.is_control()
                            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                    })
            }
            "emoji" => matches!(self.text.as_str(), "❤️" | "😂" | "👏" | "🔥" | "😮" | "👍"),
            "gif" => matches!(self.text.as_str(), "love" | "laugh" | "cheer"),
            _ => false,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Message {
    id: u32,
    device: u32,
    #[serde(flatten)]
    content: Content,
}

#[derive(Default)]
pub(super) struct Chat {
    enabled: bool,
    messages: VecDeque<Message>,
    pending: VecDeque<Content>,
    last_local: Option<Instant>,
}
impl Chat {
    fn push(&mut self, message: Message) {
        if self.messages.len() == HISTORY {
            self.messages.pop_front();
        }
        self.messages.push_back(message);
    }
    fn append(&mut self, device: u32, content: Content) -> Result<()> {
        if !self.enabled || !content.valid() {
            return Err(invalid());
        }
        let id = self
            .messages
            .back()
            .map_or(0, |m| m.id)
            .checked_add(1)
            .ok_or_else(closed)?;
        self.push(Message {
            id,
            device,
            content,
        });
        Ok(())
    }
    pub fn outgoing(&mut self) -> Result<String> {
        if let Some(body) = self.pending.pop_front() {
            return Ok(format!("chat:{}", serde_json::to_string(&body)?));
        }
        Ok("clock".into())
    }
}

impl Room {
    pub fn enable_chat(&self) -> Result<()> {
        if self.is_guest() || self.is_server() || !self.alive() {
            return Err(invalid());
        }
        self.state.chat.lock().map_err(|_| closed())?.enabled = true;
        self.state.changed();
        Ok(())
    }
    pub(super) fn say(&self, content: Content) -> Result<()> {
        let mut chat = self.state.chat.lock().map_err(|_| closed())?;
        if self.is_server()
            || !chat.enabled
            || !content.valid()
            || chat.last_local.is_some_and(|at| at.elapsed() < COOLDOWN)
        {
            return Err(invalid());
        }
        if self.is_guest() {
            if chat.pending.len() >= BATCH {
                return Err(invalid());
            }
            chat.pending.push_back(content);
            self.state.wake.notify_one();
        } else {
            chat.append(0, content)?;
            self.state.changed();
        }
        chat.last_local = Some(Instant::now());
        Ok(())
    }
}

impl Shared {
    pub(super) fn chat_status(&self, status: &mut serde_json::Value) {
        if let Ok(chat) = self.chat.lock()
            && chat.enabled
        {
            status["chat"] = true.into();
            status["messages"] = serde_json::json!(chat.messages);
        }
    }
    pub(super) fn chat_tick(
        &self,
        device: u32,
        incoming: Option<&str>,
        cursor: &mut u32,
        last: &mut Option<Instant>,
        reply: &mut super::controls::Reply,
    ) -> Result<()> {
        let mut chat = self.chat.lock().map_err(|_| closed())?;
        if !chat.enabled || self.kind != Kind::Party {
            return Ok(());
        }
        if let Some(body) = incoming
            && last.is_none_or(|at| at.elapsed() >= COOLDOWN)
            && let Ok(content) = serde_json::from_str::<Content>(body)
            && chat.append(device, content).is_ok()
        {
            *last = Some(Instant::now());
            self.changed();
        }
        reply.chat = true;
        reply.messages = chat
            .messages
            .iter()
            .filter(|m| m.id > *cursor)
            .take(BATCH)
            .cloned()
            .collect();
        if let Some(end) = reply.messages.last() {
            *cursor = end.id;
        }
        Ok(())
    }
    pub(super) fn receive_chat(&self, reply: &super::controls::Reply) -> Result<()> {
        let mut chat = self.chat.lock().map_err(|_| closed())?;
        if !reply.chat {
            return Ok(());
        }
        if reply.messages.len() > BATCH {
            return Err(invalid());
        }
        if !chat.enabled {
            chat.enabled = true;
            self.changed();
        }
        for entry in &reply.messages {
            if entry.id == 0 || !entry.content.valid() {
                return Err(invalid());
            }
            if chat.messages.back().is_none_or(|m| entry.id > m.id) {
                chat.push(entry.clone());
                self.changed();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chat_bounds_and_offline_reactions() {
        let mut chat = Chat::default();
        let emoji = || Content {
            kind: "emoji".into(),
            text: "👏".into(),
        };
        assert!(chat.append(1, emoji()).is_err());
        chat.enabled = true;
        for _ in 0..50 {
            chat.append(1, emoji()).unwrap();
        }
        assert_eq!(chat.messages.len(), HISTORY);
        assert_eq!(chat.messages.front().unwrap().id, 27);
        for (kind, text) in [
            ("gif", "https://invalid.example/1"),
            ("text", "  "),
            ("text", "x\nx"),
            ("emoji", "fake"),
            ("text", "\u{202e}abc"),
        ] {
            assert!(
                chat.append(
                    0,
                    Content {
                        kind: kind.into(),
                        text: text.into()
                    }
                )
                .is_err()
            );
        }
        assert!(
            chat.append(
                0,
                Content {
                    kind: "text".into(),
                    text: "x".repeat(121)
                }
            )
            .is_err()
        );
        assert!(
            chat.append(
                0,
                Content {
                    kind: "text".into(),
                    text: "தமிழ்".into()
                }
            )
            .is_ok()
        );
    }
}
