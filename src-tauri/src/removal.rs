use crate::{engine::part_path, models::DownloadTask};
use std::{collections::HashSet, fs, io::ErrorKind, path::PathBuf};

// Delete only recorded files and then empty, task-owned directories.
// A file referenced by another task remains available to that task.
pub fn delete_task_files(targets: &[DownloadTask], remaining: &[DownloadTask]) -> Result<(), String> {
    let paths = |task: &DownloadTask| [PathBuf::from(&task.output_path), part_path(task)];
    let protected: HashSet<_> = remaining.iter().flat_map(paths).collect();
    let selected: HashSet<_> = targets.iter().flat_map(paths).filter(|p| !protected.contains(p)).collect();
    for task in targets { crate::engine::discard_partial(task)?; }
    delete_files(selected)?;
    let mut folders = HashSet::new();
    for task in targets {
        if let Some(dir) = task.storage.as_ref().and_then(|layout| layout.directory.as_ref()) { folders.insert(PathBuf::from(dir)); }
    }
    let mut folders: Vec<_> = folders.into_iter().collect();
    folders.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for folder in folders {
        if !folder.is_absolute() || remaining.iter().any(|t| std::path::Path::new(&t.output_path).starts_with(&folder)) { continue; }
        match fs::symlink_metadata(&folder) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => (),
            Ok(_) => continue,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("无法访问任务目录：{e}")),
        }
        match fs::remove_dir(&folder) {
            Ok(()) => (),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => (),
            Err(e) => return Err(format!("无法清理空任务目录 {}：{e}。可重试删除。", folder.display())),
        }
    }
    Ok(())
}

fn delete_files(paths: HashSet<PathBuf>) -> Result<(), String> {
    // Validate the full set before deleting any file. Missing files are harmless.
    for path in &paths {
        if !path.is_absolute() { return Err("文件路径无效，已保留下载记录。".into()); }
        match fs::symlink_metadata(path) {
            Ok(meta) if !meta.is_file() || meta.file_type().is_symlink() =>
                return Err(format!("无法删除非普通文件 {}，已保留下载记录。", path.display())),
            Ok(_) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(format!("无法访问 {}：{e}。已保留下载记录。", path.display())),
        }
    }
    for path in paths {
        match fs::remove_file(&path) {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(format!("无法删除 {}：{e}。已保留记录，可重试；部分文件可能已删除。", path.display())),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root() -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-data").join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        root
    }
    fn gallery(root: &std::path::Path) -> Vec<DownloadTask> {
        use crate::storage_layout::{place, Folders, Placement};
        let mut folders = Folders::default();
        let mut tasks: Vec<DownloadTask> = vec![];
        for name in ["01.jpg", "02.jpg"] {
            let mut task = match tasks.first() {
                Some(first) => first.sibling(),
                None => DownloadTask::queued("xiaohongshu", "小红书", "https://www.xiaohongshu.com/explore/abc".into(), "相册".into(), root),
            };
            place(&mut task, &mut folders, &tasks, Placement { source_key: "1", source_name: "作者", work_folder: Some("相册"), file_name: name }).unwrap();
            fs::create_dir_all(std::path::Path::new(&task.output_path).parent().unwrap()).unwrap();
            fs::write(&task.output_path, b"image").unwrap();
            fs::write(part_path(&task), b"partial").unwrap();
            tasks.push(task);
        }
        tasks
    }
    #[test]
    fn removing_one_picture_keeps_the_others_and_the_last_one_clears_the_folder() {
        let root = root(); let tasks = gallery(&root);
        let folder = std::path::Path::new(&tasks[0].output_path).parent().unwrap().to_path_buf();
        delete_task_files(&tasks[..1], &tasks[1..]).unwrap();
        assert!(!std::path::Path::new(&tasks[0].output_path).exists());
        assert!(!part_path(&tasks[0]).exists());
        assert!(std::path::Path::new(&tasks[1].output_path).is_file());
        let keep = folder.join("用户文件.txt"); fs::write(&keep, b"keep").unwrap();
        delete_task_files(&tasks[1..], &[]).unwrap();
        assert!(keep.is_file());
        fs::remove_file(&keep).unwrap();
        delete_task_files(&tasks[1..], &[]).unwrap();
        assert!(!folder.exists());
        assert!(root.join("小红书").is_dir());
    }
    #[test]
    fn deletes_selected_files_and_accepts_missing_files_without_removing_neighbors() {
        let root = root();
        let file = root.join("video.mp4");
        let partial = root.join(".framefetch-test.part");
        let neighbor = root.join("keep.txt");
        for path in [&file, &partial, &neighbor] { fs::write(path, b"test").unwrap(); }
        delete_files([file.clone(), partial.clone(), root.join("missing")].into()).unwrap();
        assert!(!file.exists());
        assert!(!partial.exists());
        assert!(neighbor.is_file());
        assert!(root.is_dir());
    }
    #[test]
    fn refuses_directories_before_deleting_any_file() {
        let root = root();
        let file = root.join("keep.txt");
        fs::write(&file, b"test").unwrap();
        assert!(delete_files([root, file.clone()].into()).is_err());
        assert!(file.is_file());
    }
}
