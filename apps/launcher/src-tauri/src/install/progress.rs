//! Fortschritt eines Jobs. Download-Tasks zählen Bytes in Atomics; ein Ticker liest sie ~10×/s aus,
//! berechnet Geschwindigkeit (gleitender Mittelwert) und Restzeit und sendet ein gedrosseltes Event.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::time::Instant;

use parking_lot::Mutex;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Preparing,
    Verifying,
    Downloading,
    Installing,
}

impl Phase {
    fn from_u8(v: u8) -> Phase {
        match v {
            1 => Phase::Verifying,
            2 => Phase::Downloading,
            3 => Phase::Installing,
            _ => Phase::Preparing,
        }
    }
}

#[derive(Default)]
pub struct Tracker {
    phase: AtomicU8,
    done: AtomicU64,
    total: AtomicU64,
    files_done: AtomicU64,
    files_total: AtomicU64,
    speed: Mutex<SpeedState>,
}

#[derive(Default)]
struct SpeedState {
    last: Option<(Instant, u64)>,
    bytes_per_sec: f64,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub done: u64,
    pub total: u64,
    pub files_done: u64,
    pub files_total: u64,
    /// Bytes pro Sekunde (nur beim Herunterladen).
    pub speed: u64,
    /// Restzeit in Sekunden (falls schätzbar).
    pub eta: Option<u64>,
}

impl Tracker {
    pub fn set_phase(&self, p: Phase) {
        self.phase.store(p as u8, Ordering::Relaxed);
        let mut s = self.speed.lock();
        s.last = None;
        s.bytes_per_sec = 0.0;
    }
    pub fn phase(&self) -> Phase {
        Phase::from_u8(self.phase.load(Ordering::Relaxed))
    }
    /// Setzt Zähler für eine neue Phase.
    pub fn reset(&self, total: u64, files_total: u64) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.files_done.store(0, Ordering::Relaxed);
        self.files_total.store(files_total, Ordering::Relaxed);
    }
    pub fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }
    pub fn sub(&self, n: u64) {
        let _ = self
            .done
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                Some(v.saturating_sub(n))
            });
    }
    pub fn file_done(&self) {
        self.files_done.fetch_add(1, Ordering::Relaxed);
    }
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    /// Momentaufnahme inkl. aktualisierter Geschwindigkeit.
    pub fn sample(&self) -> Snapshot {
        let done = self.done.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        let now = Instant::now();
        let mut s = self.speed.lock();
        if let Some((t, d)) = s.last {
            let dt = now.duration_since(t).as_secs_f64();
            if dt >= 0.2 {
                let inst = done.saturating_sub(d) as f64 / dt;
                // Exponentiell geglättet, damit die Anzeige ruhig bleibt.
                s.bytes_per_sec = if s.bytes_per_sec == 0.0 {
                    inst
                } else {
                    s.bytes_per_sec * 0.8 + inst * 0.2
                };
                s.last = Some((now, done));
            }
        } else {
            s.last = Some((now, done));
        }
        let speed = s.bytes_per_sec.max(0.0) as u64;
        let eta = if speed > 0 && total > done {
            Some((total - done) / speed)
        } else {
            None
        };
        Snapshot {
            done,
            total,
            files_done: self.files_done.load(Ordering::Relaxed),
            files_total: self.files_total.load(Ordering::Relaxed),
            speed,
            eta,
        }
    }
}
