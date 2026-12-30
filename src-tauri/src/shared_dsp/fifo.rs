//! Session-owned FIFO reservation; only the supervisor consumes/releases a grant.
use super::Error;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
static NEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Granted,
    Consumed(u64),
    Released,
    Revoked,
}
pub(super) struct Lease {
    pub id: u64,
    pub session: u64,
    pub transition: u64,
    pub pipe: PathBuf,
    pub pipe_identity: (u64, u64),
    pub root_identity: (u64, u64),
    /// The sample format this session's CamillaDSP reads from the pipe.
    pub capture_format: std::sync::OnceLock<String>,
    phase: Mutex<Phase>,
    pub protected: Arc<AtomicBool>,
}
// Deliberately not Clone. The actor also retains the underlying lease.
pub(crate) struct Reservation(pub(super) Arc<Lease>);
pub(crate) struct Consumed {
    lease: Arc<Lease>,
    attempt: u64,
}
impl Lease {
    pub fn new(
        session: u64,
        transition: u64,
        pipe: PathBuf,
        pipe_identity: (u64, u64),
        root_identity: (u64, u64),
    ) -> Arc<Self> {
        Arc::new(Self {
            id: NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
                .expect("FIFO identity exhausted"),
            session,
            transition,
            pipe,
            pipe_identity,
            root_identity,
            capture_format: Default::default(),
            phase: Mutex::new(Phase::Granted),
            protected: Arc::new(AtomicBool::new(true)),
        })
    }
    // Atomically revoke an unconsumed grant before destructive cleanup.
    pub fn authorize_cleanup(&self) -> bool {
        let mut p = self
            .phase
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match *p {
            Phase::Granted => {
                *p = Phase::Revoked;
                self.protected.store(false, Ordering::Release);
                true
            }
            Phase::Released | Phase::Revoked => true,
            Phase::Consumed(_) => false,
        }
    }
}
impl Reservation {
    pub fn capture_format(&self) -> &str {
        self.0.capture_format.get().map_or("", String::as_str)
    }
    pub fn consume(self, attempt: u64) -> Result<Consumed, Error> {
        {
            let mut p = self.0.phase.lock().map_err(|_| Error::CleanupFailed)?;
            if *p != Phase::Granted {
                return Err(Error::Cancelled);
            }
            *p = Phase::Consumed(attempt);
        }
        Ok(Consumed {
            lease: self.0,
            attempt,
        })
    }
}
impl Consumed {
    pub fn pipe(&self) -> &std::path::Path {
        &self.lease.pipe
    }
    pub fn identities(&self) -> ((u64, u64), (u64, u64)) {
        (self.lease.root_identity, self.lease.pipe_identity)
    }
    // Called only by the owned supervisor after it has excluded FIFO use.
    pub fn release(&self) -> Result<(), Error> {
        let mut p = self.lease.phase.lock().map_err(|_| Error::CleanupFailed)?;
        if *p != Phase::Consumed(self.attempt) {
            return Err(Error::Cancelled);
        }
        *p = Phase::Released;
        self.lease.protected.store(false, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_with_wrong_attempt_cannot_unprotect_resource() {
        let l = Lease::new(1, 2, "/fixture".into(), (3, 4), (3, 5));
        let real = Reservation(l.clone())
            .consume(8)
            .unwrap_or_else(|_| panic!("consume"));
        let forged = Consumed {
            lease: l.clone(),
            attempt: 9,
        };
        assert!(forged.release().is_err());
        assert!(!l.authorize_cleanup());
        real.release().unwrap();
        assert!(real.release().is_err());
        assert!(l.authorize_cleanup());
    }
}
#[cfg(test)]
pub(crate) fn test_reservation(path: PathBuf) -> Reservation {
    test_reservation_reading(path, super::CAPTURE_FORMAT)
}
#[cfg(test)]
pub(crate) fn test_reservation_reading(path: PathBuf, format: &str) -> Reservation {
    use std::os::unix::fs::MetadataExt;
    let root = std::fs::symlink_metadata(path.parent().unwrap()).unwrap();
    let file = std::fs::symlink_metadata(&path).unwrap();
    let lease = Lease::new(
        1,
        2,
        path,
        (file.dev(), file.ino()),
        (root.dev(), root.ino()),
    );
    lease.capture_format.set(format.into()).unwrap();
    Reservation(lease)
}
