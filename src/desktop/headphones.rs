//! Software headphone rendering. Eight virtual speakers feed two ears.
//! The optional OpenTrack receiver accepts only local yaw samples. There is no
//! camera, sensor polling or open socket in the default and fixed modes.
use std::{
    fmt::Write,
    net::{Ipv4Addr, UdpSocket},
    time::{Duration, Instant},
};

const PORT: u16 = 4242;
const EXPIRY: Duration = Duration::from_millis(400);
pub const PERIOD: Duration = Duration::from_millis(40);

// FFmpeg 7.1 order: front left/right, centre, LFE, back left/right, side left/right.
const SPEAKERS: [(f64, f64); 8] = [
    (-30., 0.61),
    (30., 0.61),
    (0., 0.64),
    (0., 0.22),
    (-145., 0.36),
    (145., 0.36),
    (-90., 0.40),
    (90., 0.40),
];

fn cues(channel: usize, yaw: f64) -> (f64, f64) {
    if channel == 3 {
        return (0., 0.);
    }
    let side = (SPEAKERS[channel].0 - yaw).to_radians().sin();
    // Stereotools measures delay in interleaved stereo sample units.
    // The far ear trails the near one by up to 0.6 ms.
    (0.64 * side, -1.2 * side)
}

pub fn graph() -> String {
    let mut g = String::from("@space:lavfi=[aformat=channel_layouts=7.1,asplit=8");
    for ch in 0..8 {
        write!(g, "[s{ch}]").unwrap();
    }
    for (ch, (_, gain)) in SPEAKERS.iter().enumerate() {
        let (pan, delay) = cues(ch, 0.);
        write!(g,";[s{ch}]pan=stereo|c0=c{ch}|c1=c{ch},stereotools@ear{ch}=balance_out={pan:.4}:delay={delay:.4}:level_out={gain}[l{ch}]").unwrap();
    }
    g.push(';');
    for ch in 0..8 {
        write!(g, "[l{ch}]").unwrap();
    }
    // Account for the limiter look-ahead in timestamps.
    g.push_str(
        "amix=inputs=8:normalize=0,alimiter=limit=0.97:attack=2:release=65:level=0:latency=1]",
    );
    g
}

fn yaw(packet: &[u8]) -> Option<f64> {
    // OpenTrack UDP, six little-endian doubles. No device identity or location needed.
    if packet.len() != 48 {
        return None;
    }
    let value = f64::from_le_bytes(packet[24..32].try_into().ok()?);
    (-180.0..=180.0).contains(&value).then_some(value)
}

#[derive(Default)]
pub struct Headphones {
    mode: usize,
    socket: Option<UdpSocket>,
    last: Option<Instant>,
    next: Option<Instant>,
    target: f64,
    current: f64,
    error: bool,
}
impl Headphones {
    pub fn start(mode: usize) -> Self {
        let socket = if mode == 2 {
            UdpSocket::bind((Ipv4Addr::LOCALHOST, PORT))
                .ok()
                .and_then(|s| {
                    s.set_nonblocking(true).ok()?;
                    Some(s)
                })
        } else {
            None
        };
        Self {
            mode,
            socket,
            ..Default::default()
        }
    }

    pub fn fail(&mut self) {
        *self = Self {
            error: true,
            ..Default::default()
        };
    }

    pub fn tracking(&self) -> bool {
        self.socket.is_some()
    }
    pub fn description(&self) -> &'static str {
        if self.error {
            return "Unavailable · normal output";
        }
        match self.mode {
            2 if self.socket.is_none() => "Fixed · tracker port unavailable",
            2 if self.last.is_some() => "Head tracking · OpenTrack",
            2 => "Fixed · waiting for OpenTrack",
            1 => "Fixed · headphones",
            _ => "",
        }
    }

    pub fn update(&mut self, mut set: impl FnMut(&str, &str, &str) -> bool) -> bool {
        let Some(socket) = self.socket.as_ref() else {
            return true;
        };
        let now = Instant::now();
        if self.next.is_some_and(|next| now < next) {
            return true;
        }
        self.next = Some(now + PERIOD);
        // Limit work per poll. A larger buffer lets us reject oversized packets.
        let mut packet = [0u8; 49];
        for _ in 0..32 {
            let Ok((size, from)) = socket.recv_from(&mut packet) else {
                break;
            };
            if from.ip().is_loopback()
                && let Some(degrees) = yaw(&packet[..size])
            {
                self.last = Some(now);
                self.target = degrees;
            }
        }
        if self
            .last
            .is_some_and(|seen| now.duration_since(seen) >= EXPIRY)
        {
            self.last = None;
            self.target = 0.;
        }
        let delta = (self.target - self.current + 180.).rem_euclid(360.) - 180.;
        if delta.abs() < 0.35 && (self.last.is_some() || self.current == 0.) {
            return true;
        }
        self.current = if delta.abs() <= 1. {
            self.target
        } else {
            (self.current + 0.65 * delta + 180.).rem_euclid(360.) - 180.
        };
        for ch in [0, 1, 2, 4, 5, 6, 7] {
            let (balance, delay) = cues(ch, self.current);
            let target = format!("stereotools@ear{ch}");
            if !set(&target, "balance_out", &format!("{balance:.4}"))
                || !set(&target, "delay", &format!("{delay:.4}"))
            {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headphones_reject_bad_samples_and_move_the_centre_to_the_opposite_ear() {
        let mut packet = [0u8; 48];
        assert!(yaw(&packet[..47]).is_none());
        for bad in [f64::NAN, f64::INFINITY, 181., -181.] {
            packet[24..32].copy_from_slice(&bad.to_le_bytes());
            assert!(yaw(&packet).is_none());
        }
        packet[24..32].copy_from_slice(&45f64.to_le_bytes());
        let right = yaw(&packet).unwrap();
        let (pan, delay) = cues(2, right);
        assert!(pan < 0. && delay > 0.);
        assert_eq!(cues(2, -right), (-pan, -delay));
        assert_eq!(cues(3, right), (0., 0.));
        assert!(!Headphones::start(1).tracking());
        assert!(!Headphones::start(0).tracking());
    }

    #[test]
    fn local_tracker_updates_and_expires_to_fixed() {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_nonblocking(true).unwrap();
        let source = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut packet = [0u8; 48];
        packet[24..32].copy_from_slice(&60f64.to_le_bytes());
        source
            .send_to(&packet, socket.local_addr().unwrap())
            .unwrap();
        let mut mixer = Headphones {
            mode: 2,
            socket: Some(socket),
            ..Default::default()
        };
        let mut count = 0;
        assert!(mixer.update(|_, _, _| {
            count += 1;
            true
        }));
        assert_eq!(count, 14);
        assert!(mixer.description().starts_with("Head tracking"));
        mixer.last = Some(Instant::now() - EXPIRY);
        for _ in 0..8 {
            mixer.next = None;
            assert!(mixer.update(|_, _, _| true));
        }
        assert_eq!(mixer.current, 0.);
        assert!(mixer.description().starts_with("Fixed"));
    }
}
