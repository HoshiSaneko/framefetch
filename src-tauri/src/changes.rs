//! What the window is told after a change: only the differences, never the whole list.
use crate::models::*;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    id: String,
    downloaded_bytes: u64,
    total_bytes: u64,
    speed: u64,
    updated_at: u64,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Delta {
    pub rev: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub progress: Vec<Progress>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub upserts: Vec<DownloadTask>,
    /// Present only when tasks were added, removed or reordered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
}

/// The state the window has already received.
#[derive(Default)]
pub struct View {
    pub rev: u64,
    tasks: HashMap<String, DownloadTask>,
    order: Vec<String>,
    account: Account,
    settings: Settings,
}

fn only_progress(old: &DownloadTask, new: &DownloadTask) -> bool {
    // Compare without cloning large fields: progress is the hot path.
    old.status == new.status && old.title == new.title && old.file_name == new.file_name
        && old.output_path == new.output_path && old.error == new.error && old.source == new.source
        && old.url == new.url && old.thumbnail == new.thumbnail && old.media_id == new.media_id
        && old.topics == new.topics && old.storage == new.storage && old.batch == new.batch
        && old.discovery == new.discovery && old.bilibili == new.bilibili && old.xiaohongshu == new.xiaohongshu
}

impl View {
    pub fn advance(&mut self, data: &Snapshot) -> Option<Delta> {
        let mut delta = Delta::default();
        for task in &data.tasks {
            match self.tasks.get_mut(&task.id) {
                Some(old) if old == task => continue,
                Some(old) if only_progress(old, task) => {
                    delta.progress.push(Progress {
                        id: task.id.clone(), downloaded_bytes: task.downloaded_bytes,
                        total_bytes: task.total_bytes, speed: task.speed, updated_at: task.updated_at,
                    });
                    *old = task.clone();
                }
                _ => {
                    delta.upserts.push(task.clone());
                    self.tasks.insert(task.id.clone(), task.clone());
                }
            }
        }
        if self.order.len() != data.tasks.len() || self.order.iter().zip(&data.tasks).any(|(id, t)| *id != t.id) {
            self.order = data.tasks.iter().map(|t| t.id.clone()).collect();
            let ids: std::collections::HashSet<&String> = self.order.iter().collect();
            self.tasks.retain(|id, _| ids.contains(id));
            delta.order = Some(self.order.clone());
        }
        if self.account != data.account { self.account = data.account.clone(); delta.account = Some(data.account.clone()); }
        if self.settings != data.settings { self.settings = data.settings.clone(); delta.settings = Some(data.settings.clone()); }
        let empty = delta.progress.is_empty() && delta.upserts.is_empty() && delta.order.is_none()
            && delta.account.is_none() && delta.settings.is_none();
        if empty { return None; }
        self.rev += 1;
        delta.rev = self.rev;
        Some(delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn data(count: usize) -> Snapshot {
        let tasks = (0..count).map(|i| serde_json::from_value(serde_json::json!({
            "id":uuid::Uuid::new_v4().to_string(),"platform":"telegram","url":format!("https://t.me/demo/{i}"),
            "title":"一段比较长的视频标题，用来模拟真实消息".repeat(3),"fileName":"视频.mp4","totalBytes":9_000_000_000u64,"downloadedBytes":0,"speed":0,
            "status":"downloading","outputPath":"C:/Downloads/Telegram/频道/视频.mp4","createdAt":1,"error":null,"source":"频道","topics":["旅行","摄影"]
        })).unwrap()).collect();
        Snapshot { tasks, ..Default::default() }
    }

    #[test]
    fn progress_with_thousands_of_records_stays_under_ten_kilobytes() {
        let mut state = data(5000);
        let mut view = View::default();
        assert_eq!(view.advance(&state).unwrap().upserts.len(), 5000);
        assert!(view.advance(&state).is_none());
        for task in state.tasks.iter_mut().take(8) { task.downloaded_bytes = 8_000_000_000; task.speed = 90_000_000; task.updated_at = 1_798_000_000_000; }
        let delta = view.advance(&state).unwrap();
        assert_eq!((delta.progress.len(), delta.upserts.len()), (8, 0));
        assert!(delta.order.is_none());
        assert!(serde_json::to_vec(&delta).unwrap().len() < 10 * 1024);
    }

    #[test]
    fn additions_removals_and_status_changes_are_complete() {
        let mut state = data(3);
        let mut view = View::default();
        view.advance(&state);
        let removed = state.tasks.remove(1);
        state.tasks[0].status = Status::Completed;
        let delta = view.advance(&state).unwrap();
        assert_eq!(delta.upserts.len(), 1);
        assert!(!delta.order.unwrap().contains(&removed.id));
        assert_eq!(delta.rev, 2);
    }
}
