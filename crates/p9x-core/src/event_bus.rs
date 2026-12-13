use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SseEvent {
    pub event: String,
    pub data: serde_json::Value,
}

impl SseEvent {
    pub fn new(event: impl Into<String>, data: serde_json::Value) -> Self {
        Self {
            event: event.into(),
            data,
        }
    }

    pub fn format_sse_frame(&self) -> String {
        let json = serde_json::to_string(&self.data).unwrap_or_else(|_| "{}".to_string());
        format!("event: {}\ndata: {}\n\n", self.event, json)
    }
}

/// Shared broadcast bus for `/api/stream/events` (main) and `/api/overlay/events` (overlay).
#[derive(Debug, Clone)]
pub struct EventBus {
    main_tx: broadcast::Sender<SseEvent>,
    overlay_tx: broadcast::Sender<SseEvent>,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (main_tx, _) = broadcast::channel(capacity.max(64));
        let (overlay_tx, _) = broadcast::channel(capacity.max(64));
        Self {
            main_tx,
            overlay_tx,
        }
    }

    pub fn emit(&self, event: impl Into<String>, data: serde_json::Value) {
        let _ = self.main_tx.send(SseEvent::new(event, data));
    }

    pub fn emit_overlay(&self, event: impl Into<String>, data: serde_json::Value) {
        let _ = self.overlay_tx.send(SseEvent::new(event, data));
    }

    pub fn emit_both(&self, event: impl Into<String>, data: serde_json::Value) {
        let ev = SseEvent::new(event, data);
        let _ = self.main_tx.send(ev.clone());
        let _ = self.overlay_tx.send(ev);
    }

    pub fn subscribe_main(&self) -> broadcast::Receiver<SseEvent> {
        self.main_tx.subscribe()
    }

    pub fn subscribe_overlay(&self) -> broadcast::Receiver<SseEvent> {
        self.overlay_tx.subscribe()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(512)
    }
}
