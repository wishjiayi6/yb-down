use serde::Serialize;

use super::{SelectedEntry, VideoPreview};

/// 用于表示 `CollectionEntryPayload` 的数据结构。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct CollectionEntryPayload {
    pub(in crate::app) session_id: String,
    pub(in crate::app) url: String,
    pub(in crate::app) entry: SelectedEntry,
}

/// 用于表示 `CollectionProgressPayload` 的数据结构。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct CollectionProgressPayload {
    pub(in crate::app) session_id: String,
    pub(in crate::app) current: usize,
    pub(in crate::app) total: usize,
    pub(in crate::app) progress: f64,
    pub(in crate::app) message: String,
}

/// 用于表示 `CollectionDonePayload` 的数据结构。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct CollectionDonePayload {
    pub(in crate::app) session_id: String,
    pub(in crate::app) total: usize,
}

/// 用于表示 `CollectionErrorPayload` 的数据结构。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct CollectionErrorPayload {
    pub(in crate::app) session_id: String,
    pub(in crate::app) message: String,
}

/// 用于表示 `PreviewProgressPayload` 的数据结构。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct PreviewProgressPayload {
    pub(in crate::app) session_id: String,
    pub(in crate::app) url: String,
    pub(in crate::app) progress: f64,
    pub(in crate::app) message: String,
}

/// 用于表示 `PreviewDonePayload` 的数据结构。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct PreviewDonePayload {
    pub(in crate::app) session_id: String,
    pub(in crate::app) url: String,
    pub(in crate::app) preview: VideoPreview,
}

/// 用于表示 `PreviewErrorPayload` 的数据结构。
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct PreviewErrorPayload {
    pub(in crate::app) session_id: String,
    pub(in crate::app) url: String,
    pub(in crate::app) message: String,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub(in crate::app) struct ToolUpdateProgressPayload {
    pub(in crate::app) tool: String,
    pub(in crate::app) channel: Option<String>,
    pub(in crate::app) progress: f64,
    pub(in crate::app) message: String,
}
