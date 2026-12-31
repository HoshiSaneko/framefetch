use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub download_dir: String,
    pub concurrency: usize,
    pub api_id: String,
    pub api_hash: String,
    pub proxy_url: String,
    /// Unfinished downloads continue when the app starts again.
    pub resume_on_start: bool,
    pub notify_finished: bool,
    pub watch_clipboard: bool,
    /// Closing the window leaves downloads running in the tray.
    pub keep_running: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            download_dir: String::new(), concurrency: 4, api_id: String::new(), api_hash: String::new(), proxy_url: String::new(),
            resume_on_start: true, notify_finished: true, watch_clipboard: true, keep_running: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub connected: bool,
    pub name: String,
    pub username: String,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Queued,
    Resolving,
    Downloading,
    Paused,
    Completed,
    Failed,
    Canceled,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadBatch {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTask {
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub storage: Option<crate::storage_layout::StorageLayout>,
    #[serde(default)]
    pub xiaohongshu: Option<crate::xiaohongshu_download::Selection>,
    #[serde(default)]
    pub bilibili: Option<crate::bilibili_download::Selection>,
    #[serde(default)]
    pub discovery: Option<Discovery>,
    #[serde(default)]
    pub batch: Option<DownloadBatch>,
    pub id: String,
    pub platform: String,
    pub url: String,
    /// The link as it was added; `url` may later become the resolved address.
    #[serde(default)]
    pub origin: String,
    pub title: String,
    pub file_name: String,
    #[serde(default)]
    pub thumbnail: Option<String>,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub speed: u64,
    pub status: Status,
    pub output_path: String,
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    pub error: Option<String>,
    pub source: String,
    #[serde(default)]
    pub media_id: i64,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    pub kind: String,
    pub source: String,
    pub cursor: String,
    pub seen: Vec<String>,
    pub pages: usize,
    pub done: bool,
}

/// Settings carried over from the JSON workspace used before the task database.
#[derive(Deserialize)]
pub struct LegacyWorkspace {
    pub settings: Settings,
}

#[derive(Clone, Default, Serialize)]
pub struct Snapshot {
    /// Matches the numbered changes pushed afterwards.
    pub rev: u64,
    pub settings: Settings,
    pub account: Account,
    pub tasks: Vec<DownloadTask>,
    #[serde(skip)]
    pub folders: crate::storage_layout::Folders,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaPreview {
    pub topics: Vec<String>,
    pub url: String,
    pub title: String,
    pub file_name: String,
    #[serde(default)]
    pub thumbnail: Option<String>,
    pub size: u64,
    pub source: String,
    /// Stable identity of the channel or author; names can change.
    pub source_id: String,
    pub kind: String,
}

impl DownloadTask {
    /// A queued download saved under `root`; everything else is filled in when it resolves.
    pub fn queued(platform: &str, source: &str, url: String, title: String, root: &std::path::Path) -> Self {
        let time = now();
        let mut task = Self {
            topics: vec![], storage: None, xiaohongshu: None, bilibili: None, discovery: None, batch: None,
            id: uuid::Uuid::new_v4().to_string(), platform: platform.into(), origin: url.clone(), url,
            file_name: title.clone(), title, thumbnail: None, total_bytes: 0, downloaded_bytes: 0, speed: 0,
            status: Status::Queued, output_path: String::new(), created_at: time, updated_at: time,
            error: None, source: source.into(), media_id: 0,
        };
        crate::storage_layout::initialize(&mut task, root);
        task
    }
    /// Another file of the same work: same folder, own identity and progress.
    pub fn sibling(&self) -> Self {
        let mut task = self.clone();
        task.id = uuid::Uuid::new_v4().to_string();
        task.status = Status::Queued;
        task.output_path.clear();
        task.downloaded_bytes = 0;
        task.total_bytes = 0;
        task.speed = 0;
        task.error = None;
        task
    }
}

/// What the list already holds for a link that is being added again.
#[derive(Debug, PartialEq)]
pub enum Existing {
    /// Finished and still on disk.
    Downloaded(String),
    /// Waiting, running, paused or failed.
    Listed(String),
}

/// The outcome of adding one link.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AddResult {
    pub url: String,
    pub status: AddStatus,
    /// The existing download when nothing was added.
    pub task_id: Option<String>,
    pub message: Option<String>,
}
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AddStatus { Added, Duplicate, Active, Error }

impl AddResult {
    pub fn added(url: &str) -> Self {
        Self { url: url.into(), status: AddStatus::Added, task_id: None, message: None }
    }
    pub fn error(url: &str, message: String) -> Self {
        Self { url: url.into(), status: AddStatus::Error, task_id: None, message: Some(message) }
    }
    pub fn existing(url: &str, existing: Existing) -> Self {
        let (status, id, message) = match existing {
            Existing::Downloaded(id) => (AddStatus::Duplicate, id, "已经下载过，文件仍在本机"),
            Existing::Listed(id) => (AddStatus::Active, id, "已在下载列表中"),
        };
        Self { url: url.into(), status, task_id: Some(id), message: Some(message.into()) }
    }
}

/// Links to one work compare equal even when share tokens or picture numbers differ.
pub fn link_key(url: &str) -> &str {
    if url.contains("xiaohongshu.com/") || url.contains("douyin.com/") { url.split('?').next().unwrap_or(url) } else { url }
}

impl Snapshot {
    /// Find an earlier download of the same content. Records whose files are gone make way.
    pub fn existing(&mut self, same: impl Fn(&DownloadTask) -> bool) -> Option<Existing> {
        let mut gone = vec![];
        let mut kept = None;
        for task in self.tasks.iter().filter(|t| t.discovery.is_none() && t.status != Status::Canceled && same(t)) {
            if task.status != Status::Completed { return Some(Existing::Listed(task.id.clone())); }
            if std::path::Path::new(&task.output_path).is_file() { kept.get_or_insert_with(|| task.id.clone()); }
            else { gone.push(task.id.clone()); }
        }
        if let Some(id) = kept { return Some(Existing::Downloaded(id)); }
        self.tasks.retain(|t| !gone.contains(&t.id));
        None
    }

    /// Keep files of one work together in the list instead of scattering them.
    pub fn insert_after(&mut self, id: &str, tasks: Vec<DownloadTask>) {
        let index = self.tasks.iter().position(|t| t.id == id).map_or(0, |i| i + 1);
        self.tasks.splice(index..index, tasks);
    }
}

#[derive(Serialize)]
pub struct AuthResult {
    pub step: String,
    pub hint: String,
    pub account: Option<Account>,
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

