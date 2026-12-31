use crate::{
    changes::View,
    models::*,
    storage_layout::{self, Placement},
    store::Store,
    telegram::{self, AuthState, Links},
};
use futures_util::StreamExt;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::{
    io::{AsyncSeekExt, AsyncWriteExt},
    sync::{Mutex, Notify},
};

/// Locks are always taken in this order: auth, running, store, view, data.
pub struct Engine {
    pub root: PathBuf,
    pub data: Mutex<Snapshot>,
    pub auth: Mutex<AuthState>,
    pub running: Mutex<HashMap<String, Arc<AtomicU8>>>,
    store: Mutex<Store>,
    view: Mutex<View>,
    changed: Notify,
    describing: Mutex<()>,
    finished: std::sync::Mutex<Finished>,
}

/// Results since the queue last came to rest, announced together.
#[derive(Default)]
struct Finished {
    done: usize,
    failed: usize,
    name: String,
}
impl Finished {
    fn message(&self) -> Option<(String, String)> {
        Some(match (self.done, self.failed) {
            (0, 0) => return None,
            (1, 0) => ("下载完成".into(), self.name.clone()),
            (0, failed) => ("下载失败".into(), format!("{failed} 个文件没有下载成功")),
            (done, 0) => ("下载完成".into(), format!("{done} 个文件已保存")),
            (done, failed) => ("下载结束".into(), format!("{done} 个文件已保存，{failed} 个失败")),
        })
    }
}
pub struct Shared(pub Arc<Engine>);

impl Engine {
    pub async fn load(root: PathBuf, download_dir: PathBuf) -> Result<Arc<Self>, String> {
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let mut store = Store::open(&root.join("tasks.db")).await?;
        let legacy = root.join("workspace.json");
        let imported = store.settings().is_none() && legacy.exists();
        let mut settings = match store.settings() {
            Some(settings) => settings,
            // Records from the old JSON workspace are set aside, not converted; settings carry over.
            None if imported => std::fs::read(&legacy).ok()
                .and_then(|bytes| serde_json::from_slice::<LegacyWorkspace>(&bytes).ok())
                .map(|old| old.settings).unwrap_or_default(),
            None => Settings::default(),
        };
        // Preserve the saved root across restarts; only unset or invalid paths fall back.
        if !Path::new(&settings.download_dir).is_absolute() {
            settings.download_dir = download_dir.to_string_lossy().into_owned();
        }
        if settings.api_id.trim().is_empty() || settings.api_hash.trim().is_empty() {
            let app: serde_json::Value = serde_json::from_str(include_str!("../telegram-app.json")).map_err(|e| e.to_string())?;
            settings.api_id = app["apiId"].as_str().unwrap_or_default().into();
            settings.api_hash = app["apiHash"].as_str().unwrap_or_default().into();
        }
        settings.concurrency = settings.concurrency.clamp(1, 4);
        let (mut tasks, folders) = (store.tasks(), store.folders());
        for task in &mut tasks {
            task.speed = 0;
            // Interrupted work continues by itself; what the user paused stays paused.
            if matches!(task.status, Status::Downloading | Status::Resolving | Status::Queued) {
                task.status = if settings.resume_on_start { Status::Queued } else { Status::Paused };
            }
        }
        let changes = store.diff(&settings, &tasks, &folders);
        store.apply(changes).await?;
        if imported {
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
            let backup = root.join(format!("workspace.backup-{stamp}.json"));
            std::fs::rename(&legacy, &backup).map_err(|e| format!("无法备份旧下载记录：{e}"))?;
            crate::logging::write("[store] old records backed up; starting with an empty list");
        }
        Ok(Arc::new(Self {
            root,
            data: Mutex::new(Snapshot { settings, tasks, folders, ..Default::default() }),
            auth: Mutex::new(AuthState::default()),
            running: Mutex::new(HashMap::new()),
            store: Mutex::new(store),
            view: Mutex::new(View::default()),
            changed: Notify::new(),
            describing: Mutex::new(()),
            finished: Default::default(),
        }))
    }

    /// Tell the window that something changed. Bursts are merged into one push.
    pub fn emit(&self, _: &AppHandle) {
        self.changed.notify_one();
    }

    /// The full state, consistent with the numbered changes that follow it.
    pub async fn snapshot(&self, app: &AppHandle) -> Snapshot {
        let mut view = self.view.lock().await;
        let mut data = self.data.lock().await.clone();
        if let Some(delta) = view.advance(&data) {
            let _ = app.emit("state-delta", delta);
        }
        data.rev = view.rev;
        data
    }

    pub async fn persist(&self, app: &AppHandle) -> Result<(), String> {
        self.save().await?;
        self.emit(app);
        Ok(())
    }

    async fn save(&self) -> Result<(), String> {
        let mut store = self.store.lock().await;
        let changes = {
            let data = self.data.lock().await;
            store.diff(&data.settings, &data.tasks, &data.folders)
        };
        store.apply(changes).await
    }

    pub fn thumbs(&self) -> PathBuf {
        self.root.join("thumbs")
    }

    pub fn start_scheduler(self: &Arc<Self>, app: AppHandle) {
        let (engine, window) = (self.clone(), app.clone());
        tauri::async_runtime::spawn(async move {
            loop {
                engine.changed.notified().await;
                {
                    let mut view = engine.view.lock().await;
                    let delta = view.advance(&*engine.data.lock().await);
                    if let Some(delta) = delta {
                        let _ = window.emit("state-delta", delta);
                    }
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        });
        let engine = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(250));
            loop {
                tick.tick().await;
                let mut running = engine.running.lock().await;
                let jobs = {
                    let mut data = engine.data.lock().await;
                    next_jobs(&mut data, &running)
                };
                if running.is_empty() && jobs.is_empty() { engine.announce(&app).await; }
                for job in jobs {
                    let control = Arc::new(AtomicU8::new(0));
                    running.insert(job.id.clone(), control.clone());
                    let (worker, app) = (engine.clone(), app.clone());
                    tauri::async_runtime::spawn(async move { worker.work(job, control, app).await });
                }
            }
        });
    }

    /// Stop the given downloads for good and wait until their files are closed.
    pub async fn stop(&self, ids: &std::collections::HashSet<String>) -> Result<(), String> {
        {
            let running = self.running.lock().await;
            for task in self.data.lock().await.tasks.iter_mut().filter(|t| ids.contains(&t.id) && t.status != Status::Completed) {
                task.status = Status::Canceled;
                if let Some(control) = running.get(&task.id) { control.store(2, Ordering::SeqCst); }
            }
        }
        for _ in 0..100 {
            if !self.running.lock().await.keys().any(|id| ids.contains(id)) { return Ok(()); }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err("有下载还没有停下来，请稍后再试。".into())
    }

    async fn announce(&self, app: &AppHandle) {
        let finished = std::mem::take(&mut *self.finished.lock().unwrap());
        let Some((title, body)) = finished.message() else { return };
        // Someone looking at the window already sees the result.
        let watching = app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
        if !watching && self.data.lock().await.settings.notify_finished { crate::system::notify(app, &title, &body); }
    }

    async fn work(&self, job: DownloadTask, control: Arc<AtomicU8>, app: AppHandle) {
        self.emit(&app);
        let result = self.transfer(&job, &control, &app).await;
        let mut canceled = None;
        if let Some(task) = self.data.lock().await.tasks.iter_mut().find(|t| t.id == job.id) {
            task.speed = 0;
            task.updated_at = now();
            match (control.load(Ordering::SeqCst), result) {
                (0, Ok(())) => {
                    task.status = Status::Completed;
                    task.error = None;
                    if task.discovery.is_none() {
                        let mut finished = self.finished.lock().unwrap();
                        finished.done += 1;
                        finished.name = task.file_name.clone();
                    }
                }
                (0, Err(error)) => {
                    crate::logging::write(format!("[{}] failed {}: {error}", job.platform, job.url));
                    task.status = Status::Failed;
                    task.error = Some(error);
                    self.finished.lock().unwrap().failed += 1;
                }
                // The path may have been decided after `job` was cloned.
                (2, _) => canceled = Some(task.clone()),
                _ => (),
            }
        }
        if let Some(task) = canceled {
            if let Err(error) = discard_partial(&task) {
                if let Some(t) = self.data.lock().await.tasks.iter_mut().find(|t| t.id == job.id) { t.error = Some(error); }
            }
        }
        self.running.lock().await.remove(&job.id);
        if let Err(error) = self.persist(&app).await {
            crate::logging::write(format!("[store] {error}"));
        }
    }

    pub(crate) async fn update_progress(&self, id: &str, downloaded: u64, speed: u64, app: &AppHandle) {
        if let Some(task) = self.data.lock().await.tasks.iter_mut().find(|t| t.id == id) {
            task.downloaded_bytes = downloaded;
            task.updated_at = now();
            task.speed = speed;
        }
        self.emit(app);
    }

    /// Put a finished file in place. Holds the same lock as pause and cancel.
    pub(crate) async fn finish(&self, id: &str, source: &Path, control: &AtomicU8) -> Result<(), String> {
        let size = std::fs::metadata(source).map_err(|e| e.to_string())?.len();
        if size == 0 { return Err("下载文件为空".into()); }
        let mut data = self.data.lock().await;
        if control.load(Ordering::SeqCst) != 0 { return Ok(()); }
        let task = data.tasks.iter_mut().find(|t| t.id == id).ok_or("下载任务已移除")?;
        let path = storage_layout::commit(source, Path::new(&task.output_path))?;
        task.file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        task.output_path = path.to_string_lossy().into_owned();
        task.total_bytes = size;
        task.downloaded_bytes = size;
        task.speed = 0;
        task.status = Status::Completed;
        task.updated_at = now();
        Ok(())
    }

    async fn transfer(&self, job: &DownloadTask, control: &AtomicU8, app: &AppHandle) -> Result<(), String> {
        if job.discovery.is_some() { return crate::douyin_batch::discover(self, job, control, app).await; }
        let provider = crate::providers::get(&job.platform)?;
        crate::providers::require_available(provider)?;
        if crate::providers::for_url(&job.url)?.info().id != provider.info().id {
            return Err("任务平台与链接不一致，请重新创建任务。".into());
        }
        // Finished just before the app was closed: the file is there, only the record is behind.
        if finished_earlier(job) { return Ok(()); }
        provider.transfer(self, job, control, app).await
    }

    pub(crate) async fn telegram(&self) -> Result<Arc<Links>, String> {
        self.auth.lock().await.links.clone().ok_or_else(|| "请先连接 Telegram".into())
    }

    /// Fill in names, sizes and small previews of queued Telegram messages, a hundred per
    /// request. Downloads never wait for this: a worker that gets there first resolves its own.
    pub fn describe_telegram(self: &Arc<Self>, app: AppHandle) {
        let engine = self.clone();
        tauri::async_runtime::spawn(async move {
            let _turn = engine.describing.lock().await;
            let Ok(links) = engine.telegram().await else { return };
            let mut groups: Vec<(crate::links::Destination, Vec<(String, crate::links::MessageLink)>)> = vec![];
            for task in engine.data.lock().await.tasks.iter()
                .filter(|t| t.platform == "telegram" && t.status == Status::Queued && t.media_id == 0) {
                let Ok(link) = crate::links::parse_link(&task.url) else { continue };
                match groups.iter_mut().find(|(d, _)| *d == link.destination) {
                    Some((_, items)) => items.push((task.id.clone(), link)),
                    None => groups.push((link.destination.clone(), vec![(task.id.clone(), link)])),
                }
            }
            for (destination, items) in groups {
                for chunk in items.chunks(100) {
                    let started = Instant::now();
                    let messages: Vec<_> = chunk.iter().map(|(_, link)| link.clone()).collect();
                    let results = match links.resolve_many(&destination, &messages).await {
                        Ok(results) => results,
                        Err(error) if telegram::permanent(&error) => messages.iter().map(|_| Err(error.clone())).collect(),
                        // Temporary trouble: leave the tasks queued for the workers.
                        Err(error) => { crate::logging::write(format!("[telegram] metadata postponed: {error}")); break; }
                    };
                    crate::logging::write(format!("[telegram] described {} messages in {} ms", chunk.len(), started.elapsed().as_millis()));
                    engine.apply_descriptions(&links, chunk, results).await;
                    if let Err(error) = engine.persist(&app).await { crate::logging::write(format!("[store] {error}")); }
                }
            }
        });
    }

    async fn apply_descriptions(&self, links: &Links, items: &[(String, crate::links::MessageLink)], results: Vec<Result<telegram::Resolved, String>>) {
        let running = self.running.lock().await;
        let mut data = self.data.lock().await;
        for ((id, _), result) in items.iter().zip(results) {
            // Respect pause, removal and workers that already started.
            let Some(index) = data.tasks.iter().position(|t| t.id == *id && t.media_id == 0 && t.status == Status::Queued) else { continue };
            if running.contains_key(id) { continue; }
            let result = result.and_then(|resolved| {
                let mut task = prepare_task(&data.tasks[index].clone(), &resolved, &mut data)?;
                task.status = Status::Queued;
                task.thumbnail = telegram::embedded_thumbnail(&resolved.media)
                    .and_then(|bytes| self.save_thumbnail(&format!("{id}-s"), &bytes));
                links.keep(id.clone(), resolved);
                Ok(task)
            });
            match result {
                Ok(task) => data.tasks[index] = task,
                Err(error) => { data.tasks[index].status = Status::Failed; data.tasks[index].error = Some(error); }
            }
            data.tasks[index].updated_at = now();
        }
    }

    fn save_thumbnail(&self, name: &str, bytes: &[u8]) -> Option<String> {
        let path = self.thumbs().join(format!("{name}.{}", telegram::image_type(bytes)?));
        std::fs::create_dir_all(self.thumbs()).ok()?;
        std::fs::write(&path, bytes).ok()?;
        Some(path.to_string_lossy().into_owned())
    }

    pub(crate) async fn transfer_telegram(&self, job: &DownloadTask, control: &AtomicU8, app: &AppHandle) -> Result<(), String> {
        let links = self.telegram().await?;
        let resolved = match links.take(&job.id) {
            Some(resolved) => resolved,
            None => tokio::select! {
                result = tokio::time::timeout(Duration::from_secs(90), links.resolve(&job.url)) => result.map_err(|_| "解析超时，请检查网络后重试")??,
                _ = wait_stopped(control) => return Ok(()),
            },
        };
        if job.media_id != 0 && job.media_id != resolved.media_id {
            return Err("消息中的媒体已经更换，请重新解析链接创建下载。".into());
        }
        let prepared = {
            let mut data = self.data.lock().await;
            if control.load(Ordering::SeqCst) != 0 { return Ok(()); }
            let prepared = prepare_task(job, &resolved, &mut data)?;
            let task = data.tasks.iter_mut().find(|t| t.id == job.id).ok_or("下载任务已移除")?;
            *task = prepared.clone();
            prepared
        };
        self.persist(app).await?;
        let cover = async {
            let has_cover = prepared.thumbnail.as_deref()
                .is_some_and(|path| !path.contains("-s.") && Path::new(path).is_file());
            if has_cover { return; }
            let Some(bytes) = telegram::thumbnail(&links, &resolved.media).await else { return };
            let Some(path) = self.save_thumbnail(&job.id, &bytes) else { return };
            let old = self.data.lock().await.tasks.iter_mut().find(|t| t.id == job.id).and_then(|t| t.thumbnail.replace(path));
            if let Some(old) = old.filter(|old| old.contains("-s.")) { let _ = std::fs::remove_file(old); }
            self.emit(app);
        };
        // The cover loads beside the file and is dropped when the download stops.
        let cover = async { tokio::select! { _ = cover => (), _ = wait_stopped(control) => () } };
        let (result, _) = tokio::join!(self.save_telegram(&links, &prepared, resolved.clone(), control, app), cover);
        result
    }

    async fn save_telegram(&self, links: &Arc<Links>, job: &DownloadTask, resolved: telegram::Resolved, control: &AtomicU8, app: &AppHandle) -> Result<(), String> {
        const CHUNK: u64 = crate::download::CHUNK;
        let size = resolved.preview.size;
        let part = part_path(job);
        tokio::fs::create_dir_all(part.parent().ok_or("保存路径无效")?).await.map_err(|e| format!("无法创建下载目录：{e}"))?;
        let mut file = tokio::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&part).await
            .map_err(|e| format!("无法写入临时文件：{e}"))?;
        let length = file.metadata().await.map_err(|e| e.to_string())?.len();
        let mut offset = resume_offset(length, size, CHUNK);
        rewind(&mut file, offset).await?;
        let mut iter = crate::download::download_chunks(links.clone(), &resolved.media, offset, size)?;
        let mut retries = 0_u32;
        let mut stamp = Instant::now();
        let mut last_bytes = offset;
        self.update_progress(&job.id, offset, 0, app).await;
        loop {
            let chunk = tokio::select! {
                result = iter.next() => result,
                _ = wait_stopped(control) => { file.flush().await.map_err(|e| e.to_string())?; return Ok(()); }
            };
            match chunk {
                Some(Ok(bytes)) if !bytes.is_empty() => {
                    file.write_all(&bytes).await.map_err(|e| format!("写入失败，请检查磁盘剩余空间：{e}"))?;
                    offset += bytes.len() as u64;
                    retries = 0;
                    if stamp.elapsed() >= Duration::from_millis(350) {
                        let speed = ((offset - last_bytes) as f64 / stamp.elapsed().as_secs_f64()) as u64;
                        self.update_progress(&job.id, offset, speed, app).await;
                        stamp = Instant::now();
                        last_bytes = offset;
                    }
                }
                None | Some(Ok(_)) => break,
                Some(Err(error)) => {
                    // Release the old window before waiting or refreshing message metadata.
                    drop(iter);
                    if retries >= 3 || error.contains("分块重试耗尽") || error.contains("FLOOD") || error.contains("失效") {
                        return Err(format!("下载中断（已保留进度，可继续下载）：{error}"));
                    }
                    retries += 1;
                    let mut media = resolved.media.clone();
                    if needs_media_refresh(&error) {
                        let fresh = tokio::select! {
                            result = tokio::time::timeout(Duration::from_secs(90), links.resolve(&job.url)) => result
                                .map_err(|_| format!("刷新文件信息超时；原始下载错误：{error}"))?
                                .map_err(|refresh| format!("刷新文件信息失败：{refresh}；原始下载错误：{error}"))?,
                            _ = wait_stopped(control) => return Ok(()),
                        };
                        if fresh.media_id != job.media_id { return Err("媒体已被替换，请重新创建下载。".into()); }
                        media = fresh.media;
                    } else {
                        tokio::select! { _ = tokio::time::sleep(Duration::from_secs(1 << retries)) => {}, _ = wait_stopped(control) => return Ok(()) }
                    }
                    // Resume from a confirmed chunk boundary rather than trusting iterator state after an error.
                    offset = resume_offset(offset, size, CHUNK);
                    rewind(&mut file, offset).await?;
                    last_bytes = offset;
                    stamp = Instant::now();
                    iter = crate::download::download_chunks(links.clone(), &media, offset, size)?;
                }
            }
        }
        if size > 0 && offset != size {
            return Err(format!("文件尚未下载完整：{offset}/{size}，可继续重试。"));
        }
        file.sync_all().await.map_err(|e| e.to_string())?;
        drop(file);
        self.finish(&job.id, &part, control).await
    }
}

/// Oldest additions first, and top to bottom within one addition.
fn next_jobs(data: &mut Snapshot, running: &HashMap<String, Arc<AtomicU8>>) -> Vec<DownloadTask> {
    let connected = data.account.connected;
    let active = |t: &&DownloadTask| running.contains_key(&t.id);
    let mut capacity = data.settings.concurrency.saturating_sub(data.tasks.iter().filter(|t| t.discovery.is_none()).filter(active).count());
    let mut discovery_slot = !data.tasks.iter().filter(|t| t.discovery.is_some()).any(|t| active(&t));
    let mut waiting: Vec<_> = data.tasks.iter().enumerate()
        .filter(|(_, t)| t.status == Status::Queued && !running.contains_key(&t.id) && (t.platform != "telegram" || connected))
        .map(|(index, t)| (t.created_at, index)).collect();
    waiting.sort_unstable();
    let mut jobs = vec![];
    for (_, index) in waiting {
        let task = &mut data.tasks[index];
        if task.discovery.is_some() {
            if !std::mem::take(&mut discovery_slot) { continue; }
        } else {
            if capacity == 0 { continue; }
            capacity -= 1;
        }
        task.status = Status::Resolving;
        task.updated_at = now();
        task.error = None;
        task.speed = 0;
        jobs.push(task.clone());
    }
    jobs
}

fn finished_earlier(job: &DownloadTask) -> bool {
    // Names are only handed out while unused, so a complete file at this path is this task's own.
    !storage_layout::is_pending(job) && job.total_bytes > 0 && !part_path(job).exists()
        && std::fs::metadata(&job.output_path).is_ok_and(|m| m.is_file() && m.len() == job.total_bytes)
}

async fn rewind(file: &mut tokio::fs::File, offset: u64) -> Result<(), String> {
    file.set_len(offset).await.map_err(|e| e.to_string())?;
    file.seek(std::io::SeekFrom::Start(offset)).await.map(|_| ()).map_err(|e| e.to_string())
}

pub fn resume_offset(length: u64, expected: u64, chunk: u64) -> u64 {
    let safe = if expected > 0 { length.min(expected) } else { length };
    safe / chunk * chunk
}
pub(crate) async fn wait_stopped(control: &AtomicU8) {
    while control.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
pub fn part_path(task: &DownloadTask) -> PathBuf {
    Path::new(&task.output_path).parent().unwrap_or(Path::new(".")).join(format!(".framefetch-{}.part", task.id))
}
/// Remove what an unfinished download left behind. Finished files are never touched.
pub fn discard_partial(task: &DownloadTask) -> Result<(), String> {
    let _ = std::fs::remove_file(part_path(task));
    crate::bilibili_download::cleanup(task)?;
    crate::xiaohongshu_download::cleanup(task)
}

fn needs_media_refresh(error: &str) -> bool {
    error.contains("FILE_REFERENCE_EXPIRED") || error.contains("FILE_REFERENCE_INVALID")
}

/// Fill in what the message says and decide the final path once. Resumes keep theirs.
fn prepare_task(job: &DownloadTask, resolved: &telegram::Resolved, data: &mut Snapshot) -> Result<DownloadTask, String> {
    let preview = &resolved.preview;
    let mut task = job.clone();
    task.status = Status::Downloading;
    task.topics = preview.topics.clone();
    task.source = preview.source.clone();
    if storage_layout::is_pending(job) {
        storage_layout::place(&mut task, &mut data.folders, &data.tasks, Placement {
            source_key: &preview.source_id, source_name: &preview.source, work_folder: None, file_name: &preview.file_name,
        })?;
        task.title = preview.title.clone();
        task.total_bytes = preview.size;
        task.media_id = resolved.media_id;
    }
    Ok(task)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn queued(id: &str, created_at: u64) -> DownloadTask {
        let mut task = DownloadTask::queued("telegram", "Telegram", format!("https://t.me/demo/{id}"), id.into(), &std::env::temp_dir());
        task.id = id.into();
        task.created_at = created_at;
        task
    }
    fn root() -> PathBuf {
        let root = std::env::temp_dir().join(format!("framefetch-engine-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn only_expired_file_references_need_message_refresh() {
        assert!(needs_media_refresh("400 FILE_REFERENCE_EXPIRED"));
        assert!(needs_media_refresh("400 FILE_REFERENCE_INVALID"));
        assert!(!needs_media_refresh("下载分块超时，请重试"));
    }

    #[test]
    fn results_are_announced_together() {
        let text = |done, failed| Finished { done, failed, name: "a.mp4".into() }.message().map(|m| m.1);
        assert_eq!(text(0, 0), None);
        assert_eq!(text(1, 0).unwrap(), "a.mp4");
        assert_eq!(text(12, 2).unwrap(), "12 个文件已保存，2 个失败");
    }

    #[tokio::test]
    async fn restart_waits_when_automatic_resume_is_off() {
        let root = root();
        let engine = Engine::load(root.clone(), root.join("downloads")).await.unwrap();
        engine.data.lock().await.settings.resume_on_start = false;
        engine.data.lock().await.tasks = vec![queued("1", 1)];
        engine.save().await.unwrap();
        drop(engine);
        let engine = Engine::load(root.clone(), root.join("downloads")).await.unwrap();
        assert_eq!(engine.data.lock().await.tasks[0].status, Status::Paused);
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn resumes_only_from_complete_chunks() {
        assert_eq!(resume_offset(600_000, 2_000_000, 524_288), 524_288);
        assert_eq!(resume_offset(9_000_000, 1_100_000, 524_288), 1_048_576);
        assert_eq!(resume_offset(0, 100, 524_288), 0);
    }

    #[test]
    fn queue_starts_with_the_oldest_addition_and_reads_top_to_bottom() {
        let mut data = Snapshot { settings: Settings { concurrency: 3, ..Default::default() }, ..Default::default() };
        data.tasks = vec![queued("new-1", 9), queued("new-2", 9), queued("old", 1), queued("paused", 0)];
        data.tasks[3].status = Status::Paused;
        assert!(next_jobs(&mut data, &HashMap::new()).is_empty(), "Telegram waits for a connection");
        data.account.connected = true;
        let running = HashMap::from([("other".to_string(), Arc::new(AtomicU8::new(0)))]);
        let ids: Vec<_> = next_jobs(&mut data, &running).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["old", "new-1", "new-2"]);
        assert!(data.tasks[..3].iter().all(|t| t.status == Status::Resolving));
    }

    #[tokio::test]
    async fn restart_keeps_every_task_and_resumes_all_but_paused_ones() {
        let root = root();
        let engine = Engine::load(root.clone(), root.join("downloads")).await.unwrap();
        {
            let mut data = engine.data.lock().await;
            for (index, status) in [Status::Downloading, Status::Resolving, Status::Queued, Status::Paused, Status::Failed, Status::Completed].into_iter().enumerate() {
                let mut task = queued(&format!("task-{index}"), 1);
                task.status = status;
                task.downloaded_bytes = 524_288;
                task.speed = 9;
                data.tasks.push(task);
            }
        }
        engine.save().await.unwrap();
        drop(engine); // as abrupt as a killed process: nothing is written on exit
        let engine = Engine::load(root.clone(), root.join("other")).await.unwrap();
        let data = engine.data.lock().await;
        let status: Vec<_> = data.tasks.iter().map(|t| t.status.clone()).collect();
        assert_eq!(status, [Status::Queued, Status::Queued, Status::Queued, Status::Paused, Status::Failed, Status::Completed]);
        assert!(data.tasks.iter().all(|t| t.speed == 0 && t.downloaded_bytes == 524_288));
        assert_eq!(Path::new(&data.settings.download_dir), root.join("downloads"));
        drop(data);
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn adding_a_hundred_links_to_a_large_list_is_immediate() {
        let root = root();
        let engine = Engine::load(root.clone(), root.join("downloads")).await.unwrap();
        engine.data.lock().await.tasks = (0..5000).map(|n| {
            let mut task = queued(&format!("{}", n + 1000), 1);
            task.status = Status::Completed;
            task
        }).collect();
        engine.save().await.unwrap();
        engine.view.lock().await.advance(&*engine.data.lock().await);
        let started = Instant::now();
        let urls = (1..=100).map(|n| format!("https://t.me/demo/{n}")).collect();
        let results = crate::commands::add_links(&mut *engine.data.lock().await, urls, false, true);
        engine.save().await.unwrap();
        let delta = engine.view.lock().await.advance(&*engine.data.lock().await).unwrap();
        let elapsed = started.elapsed();
        assert!(results.iter().all(|r| r.status == AddStatus::Added));
        println!("added 100 to 5000 in {} ms, push {} KB", elapsed.as_millis(), serde_json::to_vec(&delta).unwrap().len() / 1024);
        assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
        drop(engine);
        let engine = Engine::load(root.clone(), root.join("downloads")).await.unwrap();
        assert_eq!(engine.data.lock().await.tasks.len(), 5100);
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn old_workspace_is_backed_up_and_only_its_settings_carry_over() {
        let root = root();
        let old = serde_json::json!({"settings":{"downloadDir":root.join("mine"),"concurrency":2,"apiId":"1","apiHash":"h","proxyUrl":"socks5://127.0.0.1:1080"},"tasks":[{"id":"legacy"}]}).to_string();
        std::fs::write(root.join("workspace.json"), &old).unwrap();
        std::fs::write(root.join("telegram.session.sqlite"), b"login").unwrap();
        for _ in 0..2 {
            let engine = Engine::load(root.clone(), root.join("default")).await.unwrap();
            let data = engine.data.lock().await;
            assert!(data.tasks.is_empty());
            assert_eq!(Path::new(&data.settings.download_dir), root.join("mine"));
            assert_eq!((data.settings.concurrency, data.settings.proxy_url.as_str()), (2, "socks5://127.0.0.1:1080"));
        }
        assert!(!root.join("workspace.json").exists());
        let backups: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("workspace.backup-")).collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read_to_string(&backups[0]).unwrap(), old);
        assert_eq!(std::fs::read(root.join("telegram.session.sqlite")).unwrap(), b"login");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_file_completed_just_before_closing_is_recognized() {
        let root = root();
        let mut task = DownloadTask::queued("telegram", "Telegram", "https://t.me/demo/1".into(), "x".into(), &root);
        assert!(!finished_earlier(&task));
        task.output_path = root.join("a.mp4").to_string_lossy().into_owned();
        task.total_bytes = 4;
        std::fs::write(&task.output_path, b"done").unwrap();
        assert!(finished_earlier(&task));
        std::fs::write(part_path(&task), b"d").unwrap();
        assert!(!finished_earlier(&task));
        std::fs::remove_dir_all(root).unwrap();
    }
}
