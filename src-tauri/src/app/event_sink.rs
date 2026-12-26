use serde::Serialize;
use tauri::{AppHandle, Emitter};

/// 轻量事件发射抽象，便于核心下载/解析逻辑逐步解耦 `tauri::AppHandle` 并在无 Tauri 运行时下进行单元测试。
pub(crate) trait EventSink: Send + Sync {
    fn emit_json(&self, event: &str, payload: serde_json::Value) -> Result<(), String>;
}

pub(crate) fn emit_typed_event<S: EventSink + ?Sized, T: Serialize>(
    sink: &S,
    event: &str,
    payload: &T,
) -> Result<(), String> {
    let value = serde_json::to_value(payload)
        .map_err(|err| format!("序列化事件载荷失败({event}): {err}"))?;
    sink.emit_json(event, value)
}

impl EventSink for AppHandle {
    fn emit_json(&self, event: &str, payload: serde_json::Value) -> Result<(), String> {
        self.emit(event, payload)
            .map_err(|err| format!("发射事件失败({event}): {err}"))
    }
}

#[cfg(test)]
pub(crate) struct RecordingEventSink {
    events: std::sync::Mutex<Vec<(String, serde_json::Value)>>,
}

#[cfg(test)]
impl RecordingEventSink {
    pub(crate) fn new() -> Self {
        Self {
            events: std::sync::Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn snapshot(&self) -> Vec<(String, serde_json::Value)> {
        self.events.lock().expect("lock events").clone()
    }
}

#[cfg(test)]
impl EventSink for RecordingEventSink {
    fn emit_json(&self, event: &str, payload: serde_json::Value) -> Result<(), String> {
        self.events
            .lock()
            .expect("lock events")
            .push((event.to_string(), payload));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_event_sink_captures_typed_events_without_tauri_runtime() {
        #[derive(Serialize)]
        struct SamplePayload {
            id: &'static str,
            progress: f64,
        }

        let sink = RecordingEventSink::new();
        emit_typed_event(
            &sink,
            "download://progress",
            &SamplePayload {
                id: "task-1",
                progress: 42.5,
            },
        )
        .expect("emit succeeds");

        let captured = sink.snapshot();
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].0, "download://progress");
        assert_eq!(captured[0].1["id"], "task-1");
        assert_eq!(captured[0].1["progress"], 42.5);
    }
}
