//! The device's proxy-only preference is independent of a proxy profile.
//! There is no direct route until the local policy has been loaded.
use crate::Catalog;
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

const KEY: &str = "stream-proxy-only-v1";
pub(super) const BLOCKED: &str = "Proxy only is on. Use a trusted HTTPS proxy.";
const BUSY: &str = "Close the stream or cancel the link first.";
const SAVE_ERROR: &str = "Could not save stream privacy settings.";
// The low bit is the lock. Every change invalidates outstanding one-time
// grants, even if the user subsequently returns to the previous setting.
static POLICY: AtomicU64 = AtomicU64::new(1);
static CHANGE: Mutex<()> = Mutex::new(());

pub fn proxy_only() -> bool {
    POLICY.load(Ordering::Acquire) & 1 != 0
}

pub(super) fn permission() -> Option<u64> {
    let value = POLICY.load(Ordering::Acquire);
    (value & 1 == 0).then_some(value)
}

fn apply(only: bool) {
    let before = POLICY.load(Ordering::Acquire);
    if (before & 1 != 0) != only {
        POLICY.store(before.wrapping_add(1), Ordering::Release);
        super::links::invalidate_lookup();
    }
}

pub(super) fn restore(db: &Catalog) {
    if let Ok(_guard) = CHANGE.try_lock() {
        // Malformed records and database errors must not enable direct access.
        let saved = db.preferences(KEY);
        apply(!matches!(saved.as_deref(), Ok("" | "0")));
    }
}

pub fn set_proxy_only(db: &Catalog, only: bool) -> Result<(), &'static str> {
    let _guard = CHANGE.try_lock().map_err(|_| BUSY)?;
    super::session::when_idle(|| {
        db.put_preferences(KEY, if only { "1" } else { "0" })
            .map_err(|_| SAVE_ERROR)?;
        apply(only);
        Ok(())
    })
    .ok_or(BUSY)?
}

// Keep changes serialized with magnet discovery. The UI offers Cancel while
// resolving and a concurrent host request receives a recoverable busy reply.
pub(super) fn begin_direct_lookup() -> Result<MutexGuard<'static, ()>, &'static str> {
    let guard = CHANGE.try_lock().map_err(|_| BUSY)?;
    permission().ok_or(BLOCKED)?;
    Ok(guard)
}
