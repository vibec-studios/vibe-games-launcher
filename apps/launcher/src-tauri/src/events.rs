//! Events vom Kern an das Frontend. Der Kern kennt Tauri nicht direkt, sondern nur [`EventSink`],
//! damit sich die Engine ohne Fenster testen lässt.

use parking_lot::Mutex;
use serde_json::Value;

/// Bibliothek/Status hat sich geändert – Frontend lädt `get_library` neu.
pub const LIBRARY_CHANGED: &str = "library-changed";
/// Sources (Status, Anmeldung) haben sich geändert.
pub const SOURCES_CHANGED: &str = "sources-changed";
/// Warteschlange geändert (Payload: Liste aller Jobs).
pub const QUEUE_CHANGED: &str = "queue-changed";
/// Fortschritt des aktiven Jobs (Payload: Job), gedrosselt auf ~10/s.
pub const DOWNLOAD_PROGRESS: &str = "download-progress";
/// Spiel gestartet/beendet (Payload: `{ key, running, playtimeSecs }`).
pub const GAME_STATE: &str = "game-state";
/// Anmeldestatus einer Source geändert (Payload: `{ source }`).
pub const AUTH_CHANGED: &str = "auth-changed";
/// Hinweis für die Oberfläche (Payload: `{ level, message }`).
pub const NOTIFY: &str = "notify";

pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
}

/// Verwirft alle Events.
pub struct NullSink;

impl EventSink for NullSink {
    fn emit(&self, _event: &str, _payload: Value) {}
}

/// Zeichnet Events auf (Tests).
#[derive(Default)]
pub struct RecordingSink {
    pub events: Mutex<Vec<(String, Value)>>,
}

impl EventSink for RecordingSink {
    fn emit(&self, event: &str, payload: Value) {
        self.events.lock().push((event.to_string(), payload));
    }
}

impl RecordingSink {
    pub fn count(&self, event: &str) -> usize {
        self.events
            .lock()
            .iter()
            .filter(|(e, _)| e == event)
            .count()
    }
}

pub fn notify(sink: &dyn EventSink, level: &str, message: impl Into<String>) {
    sink.emit(
        NOTIFY,
        serde_json::json!({ "level": level, "message": message.into() }),
    );
}
