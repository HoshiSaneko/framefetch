//! Task database. Only rows that changed since the last save are written.
use crate::{models::*, storage_layout::Folders};
use libsql::{params, Builder, Connection, Database};
use std::{collections::HashMap, path::Path};

const GAP: i64 = 1024;

pub struct Store {
    conn: Connection,
    _db: Database,
    saved: HashMap<String, (i64, DownloadTask)>,
    settings: Option<Settings>,
    folders: Folders,
}

/// A consistent copy of what must be written, collected while the task lock is held.
#[derive(Default)]
pub struct Changes {
    tasks: Vec<(i64, DownloadTask)>,
    moved: Vec<(i64, String)>,
    removed: Vec<String>,
    settings: Option<Settings>,
    folders: Option<Folders>,
}
impl Changes {
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty() && self.moved.is_empty() && self.removed.is_empty()
            && self.settings.is_none() && self.folders.is_none()
    }
}

fn text(error: impl std::fmt::Display) -> String {
    format!("任务数据库读写失败：{error}")
}

/// Give every task a rank that sorts like the list. Adding to either end touches only the
/// new rows; anything that cannot fit between its neighbours renumbers the whole list.
fn ranks(tasks: &[DownloadTask], saved: &HashMap<String, (i64, DownloadTask)>) -> Vec<i64> {
    let known: Vec<Option<i64>> = tasks.iter().map(|t| saved.get(&t.id).map(|s| s.0)).collect();
    let mut result = vec![0; tasks.len()];
    let mut index = 0;
    let mut previous: Option<i64> = None;
    while index < tasks.len() {
        if let Some(rank) = known[index] {
            if previous.is_some_and(|p| p >= rank) {
                return (0..tasks.len() as i64).map(|i| i * GAP).collect();
            }
            result[index] = rank;
            previous = Some(rank);
            index += 1;
            continue;
        }
        let end = (index..tasks.len()).find(|i| known[*i].is_some()).unwrap_or(tasks.len());
        let count = (end - index) as i64;
        let next = known.get(end).copied().flatten();
        let (start, step) = match (previous, next) {
            (None, None) => (0, GAP),
            (Some(p), None) => (p + GAP, GAP),
            (None, Some(n)) => (n - count * GAP, GAP),
            (Some(p), Some(n)) => {
                let step = (n - p) / (count + 1);
                if step < 1 {
                    return (0..tasks.len() as i64).map(|i| i * GAP).collect();
                }
                (p + step, step)
            }
        };
        for offset in 0..count {
            result[index + offset as usize] = start + offset * step;
        }
        previous = Some(result[end - 1]);
        index = end;
    }
    result
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self, String> {
        match Self::try_open(path).await {
            Ok(store) => Ok(store),
            Err(error) if error.contains("malformed") || error.contains("not a database") => {
                // Never let a damaged list stop the app from starting; keep the file for recovery.
                let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
                crate::logging::write(format!("[store] damaged database set aside: {error}"));
                for suffix in ["", "-wal", "-shm"] {
                    let from = path.with_file_name(format!("tasks.db{suffix}"));
                    if from.exists() {
                        std::fs::rename(&from, path.with_file_name(format!("tasks.broken-{stamp}.db{suffix}"))).map_err(text)?;
                    }
                }
                Self::try_open(path).await
            }
            Err(error) => Err(error),
        }
    }

    async fn try_open(path: &Path) -> Result<Self, String> {
        let db = Builder::new_local(path).build().await.map_err(text)?;
        let conn = db.connect().map_err(text)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;
             CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS tasks(id TEXT PRIMARY KEY, rank INTEGER NOT NULL, body TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS folders(base TEXT NOT NULL, source TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(base, source));
             PRAGMA user_version=1;",
        ).await.map_err(text)?;
        let mut store = Self { conn, _db: db, saved: HashMap::new(), settings: None, folders: Folders::default() };
        let mut rows = store.conn.query("SELECT id, rank, body FROM tasks", ()).await.map_err(text)?;
        while let Some(row) = rows.next().await.map_err(text)? {
            let id: String = row.get(0).map_err(text)?;
            let body: String = row.get(2).map_err(text)?;
            match serde_json::from_str::<DownloadTask>(&body) {
                Ok(task) => { store.saved.insert(id, (row.get(1).map_err(text)?, task)); }
                // One unreadable row must not hide every other download.
                Err(error) => crate::logging::write(format!("[store] skipped task {id}: {error}")),
            }
        }
        let mut rows = store.conn.query("SELECT value FROM meta WHERE key='settings'", ()).await.map_err(text)?;
        if let Some(row) = rows.next().await.map_err(text)? {
            store.settings = serde_json::from_str(&row.get::<String>(0).map_err(text)?).ok();
        }
        let mut rows = store.conn.query("SELECT base, source, name FROM folders", ()).await.map_err(text)?;
        while let Some(row) = rows.next().await.map_err(text)? {
            store.folders.insert(row.get(0).map_err(text)?, row.get(1).map_err(text)?, row.get(2).map_err(text)?);
        }
        Ok(store)
    }

    pub fn tasks(&self) -> Vec<DownloadTask> {
        let mut rows: Vec<_> = self.saved.values().collect();
        rows.sort_by_key(|(rank, _)| *rank);
        rows.into_iter().map(|(_, task)| task.clone()).collect()
    }
    pub fn settings(&self) -> Option<Settings> { self.settings.clone() }
    pub fn folders(&self) -> Folders { self.folders.clone() }

    pub fn diff(&self, settings: &Settings, tasks: &[DownloadTask], folders: &Folders) -> Changes {
        let mut changes = Changes::default();
        let ranks = ranks(tasks, &self.saved);
        for (task, rank) in tasks.iter().zip(ranks) {
            match self.saved.get(&task.id) {
                Some((old, saved)) if saved == task => {
                    if *old != rank { changes.moved.push((rank, task.id.clone())); }
                }
                _ => changes.tasks.push((rank, task.clone())),
            }
        }
        // Equal sizes with nothing new means nothing was removed; skip building the id set.
        let added = changes.tasks.iter().filter(|(_, t)| !self.saved.contains_key(&t.id)).count();
        if self.saved.len() + added != tasks.len() {
            let ids: std::collections::HashSet<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
            changes.removed = self.saved.keys().filter(|id| !ids.contains(id.as_str())).cloned().collect();
        }
        if self.settings.as_ref() != Some(settings) { changes.settings = Some(settings.clone()); }
        if &self.folders != folders { changes.folders = Some(folders.clone()); }
        changes
    }

    pub async fn apply(&mut self, changes: Changes) -> Result<(), String> {
        if changes.is_empty() { return Ok(()); }
        let tx = self.conn.transaction().await.map_err(text)?;
        for (rank, task) in &changes.tasks {
            let body = serde_json::to_string(task).map_err(text)?;
            tx.execute(
                "INSERT INTO tasks(id, rank, body) VALUES(?1, ?2, ?3)
                 ON CONFLICT(id) DO UPDATE SET rank=excluded.rank, body=excluded.body",
                params![task.id.clone(), *rank, body],
            ).await.map_err(text)?;
        }
        for (rank, id) in &changes.moved {
            tx.execute("UPDATE tasks SET rank=?1 WHERE id=?2", params![*rank, id.clone()]).await.map_err(text)?;
        }
        for id in &changes.removed {
            tx.execute("DELETE FROM tasks WHERE id=?1", params![id.clone()]).await.map_err(text)?;
        }
        if let Some(settings) = &changes.settings {
            let value = serde_json::to_string(settings).map_err(text)?;
            tx.execute("INSERT INTO meta(key, value) VALUES('settings', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![value]).await.map_err(text)?;
        }
        if let Some(folders) = &changes.folders {
            for (base, source, name) in folders.rows() {
                tx.execute("INSERT INTO folders(base, source, name) VALUES(?1, ?2, ?3) ON CONFLICT(base, source) DO UPDATE SET name=excluded.name",
                    params![base.to_owned(), source.to_owned(), name.to_owned()]).await.map_err(text)?;
            }
        }
        tx.commit().await.map_err(text)?;
        for (rank, task) in changes.tasks { self.saved.insert(task.id.clone(), (rank, task)); }
        for (rank, id) in changes.moved { if let Some(row) = self.saved.get_mut(&id) { row.0 = rank; } }
        for id in changes.removed { self.saved.remove(&id); }
        if let Some(settings) = changes.settings { self.settings = Some(settings); }
        if let Some(folders) = changes.folders { self.folders = folders; }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task(id: &str) -> DownloadTask {
        serde_json::from_value(serde_json::json!({
            "id":id,"platform":"telegram","url":format!("https://t.me/demo/{id}"),"title":id,"fileName":"a.mp4",
            "totalBytes":1,"downloadedBytes":0,"speed":0,"status":"queued","outputPath":"C:/a.mp4","createdAt":1,"error":null,"source":"频道"
        })).unwrap()
    }
    fn ids(tasks: &[DownloadTask]) -> Vec<&str> { tasks.iter().map(|t| t.id.as_str()).collect() }

    #[tokio::test]
    async fn order_edits_and_removals_survive_reopening() {
        let dir = std::env::temp_dir().join(format!("framefetch-store-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tasks.db");
        let settings = Settings { concurrency: 3, ..Default::default() };
        let folders = Folders::default();
        let mut store = Store::open(&path).await.unwrap();
        let mut tasks = vec![task("b"), task("c")];
        store.apply(store.diff(&settings, &tasks, &folders)).await.unwrap();
        tasks.insert(0, task("a")); tasks.insert(2, task("middle")); tasks.push(task("z"));
        let changes = store.diff(&settings, &tasks, &folders);
        assert_eq!(changes.tasks.len(), 3);
        assert!(changes.moved.is_empty() && changes.settings.is_none());
        store.apply(changes).await.unwrap();
        tasks[1].title = "新标题".into(); tasks.remove(3);
        let changes = store.diff(&settings, &tasks, &folders);
        assert_eq!((changes.tasks.len(), changes.removed.len()), (1, 1));
        store.apply(changes).await.unwrap();
        assert!(store.diff(&settings, &tasks, &folders).is_empty());
        drop(store);
        let store = Store::open(&path).await.unwrap();
        let loaded = store.tasks();
        assert_eq!(ids(&loaded), vec!["a", "b", "middle", "z"]);
        assert_eq!(loaded[1].title, "新标题");
        assert_eq!(store.settings().unwrap().concurrency, 3);
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn damaged_database_is_set_aside_instead_of_blocking_startup() {
        let dir = std::env::temp_dir().join(format!("framefetch-store-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tasks.db"), vec![7u8; 8192]).unwrap();
        let store = Store::open(&dir.join("tasks.db")).await.unwrap();
        assert!(store.tasks().is_empty());
        assert!(std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("tasks.broken-")));
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn one_change_among_thousands_writes_one_row() {
        let dir = std::env::temp_dir().join(format!("framefetch-store-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = Store::open(&dir.join("tasks.db")).await.unwrap();
        let mut tasks: Vec<_> = (0..5000).map(|i| task(&format!("t{i}"))).collect();
        let (settings, folders) = (Settings::default(), Folders::default());
        store.apply(store.diff(&settings, &tasks, &folders)).await.unwrap();
        for i in 0..100 { tasks.insert(0, task(&format!("new{i}"))); }
        let start = std::time::Instant::now();
        let changes = store.diff(&settings, &tasks, &folders);
        assert_eq!((changes.tasks.len(), changes.moved.len()), (100, 0));
        store.apply(changes).await.unwrap();
        assert!(start.elapsed().as_millis() < 1000, "adding 100 to 5000 took {:?}", start.elapsed());
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }
}
