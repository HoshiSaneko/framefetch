//! Where finished files live: `根目录/平台/频道或作者/文件`.
//! Works with several pictures get one folder of their own; nothing is ever overwritten.
use crate::models::DownloadTask;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

// Missing metadata means a legacy task: never opt it into this layout.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StorageLayout {
    /// `根目录/平台`
    pub base: String,
    /// Files of one work (gallery images, a video and its cover) share this.
    pub work_id: String,
    /// Final directory, decided once and kept for resumes and siblings.
    pub directory: Option<String>,
    #[serde(default)]
    pub source_key: String,
}

/// Folder names already given to channels and authors, so a rename at the source
/// keeps saving to the same place and two equal names never share a folder.
#[derive(Clone, Default, PartialEq)]
pub struct Folders(BTreeMap<(String, String), String>);

impl Folders {
    pub fn insert(&mut self, base: String, source: String, name: String) {
        self.0.insert((base, source), name);
    }
    pub fn rows(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.0.iter().map(|((base, source), name)| (base.as_str(), source.as_str(), name.as_str()))
    }
    fn name(&mut self, base: &str, source: &str, display: &str) -> String {
        let key = (base.to_string(), source.to_string());
        if let Some(name) = self.0.get(&key) {
            return name.clone();
        }
        let used: HashSet<String> = self.0.iter()
            .filter(|((b, _), _)| b == base).map(|(_, name)| name.to_lowercase()).collect();
        let wanted = safe_component(display, "未知来源");
        let name = numbered(&wanted, "", |name| used.contains(&name.to_lowercase()));
        self.0.insert(key, name.clone());
        name
    }
}

pub struct Placement<'a> {
    /// Stable identity of the channel or author. Falls back to the name when unknown.
    pub source_key: &'a str,
    pub source_name: &'a str,
    /// Set only for works with several files that belong together.
    pub work_folder: Option<&'a str>,
    pub file_name: &'a str,
}

/// `标题 后缀.扩展名`; a long title gives way so the suffix always survives.
pub fn titled(title: &str, fallback: &str, suffix: &str, ext: &str) -> String {
    let mut stem = safe_component(title, fallback);
    while stem.chars().count() + suffix.chars().count() > MAX_CHARS || stem.len() + suffix.len() > MAX_BYTES {
        stem.pop();
    }
    format!("{}{suffix}.{ext}", stem.trim_end())
}

const MAX_CHARS: usize = 80;
// Common file systems allow 255 bytes per name; leave room for " (12)" and the extension.
const MAX_BYTES: usize = 200;

fn shorten(value: &str) -> &str {
    let mut end = 0;
    for (count, (index, c)) in value.char_indices().enumerate() {
        if count >= MAX_CHARS || index + c.len_utf8() > MAX_BYTES { break; }
        end = index + c.len_utf8();
    }
    &value[..end]
}

/// A name valid on Windows and macOS, without an extension.
pub fn safe_component(value: &str, fallback: &str) -> String {
    let clean: String = value.chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = shorten(clean.trim_matches(|c| c == '.' || c == ' '));
    let clean = clean.trim_end_matches(|c| c == '.' || c == ' ');
    if clean.is_empty() { return fallback.into(); }
    let stem = clean.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| stem.strip_prefix(prefix).is_some_and(|s| s.len() == 1 && "123456789".contains(s)));
    if reserved { format!("_{clean}") } else { clean.to_string() }
}

fn split_name(name: &str) -> (String, String) {
    // Only a short plain suffix is an extension; "第1.5集 预告" has none.
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && ext.len() <= 10 && ext.bytes().all(|b| b.is_ascii_alphanumeric()) =>
            (safe_component(stem, "未命名"), format!(".{ext}")),
        _ => (safe_component(name, "未命名"), String::new()),
    }
}

/// Move a finished file to `target`, numbering the name if something appeared there meanwhile.
/// The name is claimed first, so no existing file can be replaced.
pub fn commit(source: &Path, target: &Path) -> Result<PathBuf, String> {
    let directory = target.parent().ok_or("保存路径无效")?;
    std::fs::create_dir_all(directory).map_err(|e| format!("无法创建下载目录：{e}"))?;
    let (stem, ext) = split_name(&target.file_name().ok_or("保存路径无效")?.to_string_lossy());
    loop {
        let path = directory.join(numbered(&stem, &ext, |name| directory.join(name).exists()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("无法创建目标文件：{e}")),
        }
        return match std::fs::rename(source, &path) {
            Ok(()) => Ok(path),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(format!("文件保存失败：{e}"))
            }
        };
    }
}

fn numbered(stem: &str, ext: &str, taken: impl Fn(&str) -> bool) -> String {
    let first = format!("{stem}{ext}");
    if !taken(&first) { return first; }
    (2..).map(|n| format!("{stem} ({n}){ext}")).find(|name| !taken(name)).expect("an unused number exists")
}

pub fn initialize(job: &mut DownloadTask, root: &Path) {
    let platform = match job.platform.as_str() {
        "telegram" => "Telegram",
        "bilibili" => "Bilibili",
        "douyin" => "抖音",
        "xiaohongshu" => "小红书",
        _ => "其他",
    };
    let base = root.join(platform);
    job.output_path = base.join(format!("{}-pending", job.id)).to_string_lossy().into_owned();
    job.storage = Some(StorageLayout {
        base: base.to_string_lossy().into_owned(),
        work_id: job.id.clone(),
        directory: None,
        source_key: String::new(),
    });
}

pub fn is_pending(job: &DownloadTask) -> bool {
    job.output_path.is_empty() || job.output_path.ends_with("pending")
}

/// Decide the final path. `tasks` are the other downloads: queued ones already own their
/// names even though no file exists yet.
pub fn place(job: &mut DownloadTask, folders: &mut Folders, tasks: &[DownloadTask], to: Placement) -> Result<(), String> {
    let layout = job.storage.as_mut().ok_or("任务没有目录信息")?;
    if !Path::new(&layout.base).is_absolute() { return Err("下载目录必须为绝对路径".into()); }
    let directory = match &layout.directory {
        Some(directory) => PathBuf::from(directory),
        None => {
            let key = if to.source_key.is_empty() { format!("name:{}", to.source_name) } else { to.source_key.to_string() };
            let source = Path::new(&layout.base).join(folders.name(&layout.base, &key, to.source_name));
            layout.source_key = key;
            match to.work_folder {
                Some(title) => {
                    let used: HashSet<String> = tasks.iter().filter_map(|t| t.storage.as_ref()?.directory.as_ref())
                        .map(|d| d.to_lowercase()).collect();
                    let name = numbered(&safe_component(title, "未命名作品"), "", |name| {
                        let path = source.join(name);
                        path.exists() || used.contains(&path.to_string_lossy().to_lowercase())
                    });
                    source.join(name)
                }
                None => source,
            }
        }
    };
    layout.directory = Some(directory.to_string_lossy().into_owned());
    // Windows and macOS treat names case-insensitively: "clip.MP4" and "clip.mp4" are one file.
    let used: HashSet<String> = tasks.iter().filter(|t| t.id != job.id && t.status != crate::models::Status::Canceled)
        .filter(|t| Path::new(&t.output_path).parent() == Some(directory.as_path()))
        .filter_map(|t| Some(Path::new(&t.output_path).file_name()?.to_string_lossy().to_lowercase())).collect();
    let (stem, ext) = split_name(to.file_name);
    let name = numbered(&stem, &ext, |name| used.contains(&name.to_lowercase()) || directory.join(name).exists());
    job.output_path = directory.join(&name).to_string_lossy().into_owned();
    job.file_name = name;
    Ok(())
}

/// A caption or title reduced to something worth using as a file name.
pub fn readable_title(text: &str) -> Option<String> {
    static NOISE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(||
        regex::Regex::new(r"https?://\S+|#[^#\s]+?\[话题\]#|#[^#\s，。！？、；：,!?;:]+").expect("valid noise pattern"));
    text.lines().find_map(|line| {
        let clean = NOISE.replace_all(line, " ");
        let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
        // A line of only punctuation or emoji separators does not identify anything.
        clean.chars().any(char::is_alphanumeric).then_some(clean)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(platform: &str, root: &Path) -> DownloadTask {
        let mut job: DownloadTask = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::new_v4().to_string(), "platform": platform,
            "url":"https://example.test/work", "title":"待解析", "fileName":"pending",
            "totalBytes":0,"downloadedBytes":0,"speed":0,"status":"queued",
            "outputPath":"", "createdAt":1,"error":null,"source":platform
        })).unwrap();
        initialize(&mut job, root);
        job
    }
    fn root() -> PathBuf { std::env::temp_dir().join(format!("framefetch-layout-{}", uuid::Uuid::new_v4())) }
    fn file<'a>(key: &'a str, source: &'a str, name: &'a str) -> Placement<'a> {
        Placement { source_key: key, source_name: source, work_folder: None, file_name: name }
    }

    #[test]
    fn every_platform_saves_by_source() {
        let root = root();
        for (platform, folder) in [("telegram", "Telegram"), ("bilibili", "Bilibili"), ("douyin", "抖音"), ("xiaohongshu", "小红书")] {
            let mut job = task(platform, &root);
            place(&mut job, &mut Folders::default(), &[], file("1", "旅行频道", "山间日出.mp4")).unwrap();
            assert_eq!(Path::new(&job.output_path), root.join(folder).join("旅行频道").join("山间日出.mp4"));
        }
    }

    #[test]
    fn a_hundred_equal_names_stay_distinct_before_any_file_exists() {
        let root = root();
        let (mut folders, mut tasks) = (Folders::default(), Vec::new());
        for index in 0..100 {
            let mut job = task("telegram", &root);
            // Alternating case would collide on Windows and macOS.
            place(&mut job, &mut folders, &tasks, file("1", "频道", if index % 2 == 0 { "视频.mp4" } else { "视频.MP4" })).unwrap();
            tasks.push(job);
        }
        let names: HashSet<_> = tasks.iter().map(|t| t.output_path.to_lowercase()).collect();
        assert_eq!(names.len(), 100);
        assert_eq!(tasks[1].file_name, "视频 (2).MP4");
        // Bookkeeping must not grow with the number of siblings.
        let sizes: Vec<_> = tasks.iter().map(|t| serde_json::to_string(&t.storage).unwrap().len()).collect();
        assert_eq!(sizes[0], sizes[99]);
    }

    #[test]
    fn existing_files_are_never_reused() {
        let root = root();
        let folder = root.join("Telegram").join("频道");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("视频.mp4"), b"mine").unwrap();
        let mut job = task("telegram", &root);
        place(&mut job, &mut Folders::default(), &[], file("1", "频道", "视频.mp4")).unwrap();
        assert_eq!(job.file_name, "视频 (2).mp4");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn renamed_channels_keep_their_folder_and_equal_names_do_not_mix() {
        let root = root();
        let mut folders = Folders::default();
        let mut paths = Vec::new();
        for (key, name) in [("1", "旧名"), ("1", "新名"), ("2", "旧名")] {
            let mut job = task("telegram", &root);
            place(&mut job, &mut folders, &[], file(key, name, "a.mp4")).unwrap();
            paths.push(Path::new(&job.output_path).parent().unwrap().file_name().unwrap().to_string_lossy().into_owned());
        }
        assert_eq!(paths, ["旧名", "旧名", "旧名 (2)"]);
    }

    #[test]
    fn galleries_share_one_folder_and_separate_works_do_not() {
        let root = root();
        let mut folders = Folders::default();
        let gallery = |name| Placement { source_key: "1", source_name: "作者", work_folder: Some("京都三日"), file_name: name };
        let mut first = task("xiaohongshu", &root);
        place(&mut first, &mut folders, &[], gallery("01.jpg")).unwrap();
        let mut second = first.clone();
        second.id = uuid::Uuid::new_v4().to_string();
        place(&mut second, &mut folders, std::slice::from_ref(&first), gallery("02.jpg")).unwrap();
        assert_eq!(Path::new(&first.output_path), root.join("小红书/作者/京都三日/01.jpg"));
        assert_eq!(Path::new(&second.output_path), root.join("小红书/作者/京都三日/02.jpg"));
        let mut other = task("xiaohongshu", &root);
        place(&mut other, &mut folders, &[first, second], gallery("01.jpg")).unwrap();
        assert_eq!(Path::new(&other.output_path), root.join("小红书/作者/京都三日 (2)/01.jpg"));
    }

    #[test]
    fn finished_files_never_replace_something_that_appeared_meanwhile() {
        let root = root();
        std::fs::create_dir_all(&root).unwrap();
        let (part, target) = (root.join("x.part"), root.join("视频.mp4"));
        std::fs::write(&part, b"new").unwrap();
        std::fs::write(&target, b"old").unwrap();
        let saved = commit(&part, &target).unwrap();
        assert_eq!(saved, root.join("视频 (2).mp4"));
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
        assert_eq!(std::fs::read(&saved).unwrap(), b"new");
        assert!(!part.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn suffixes_survive_long_titles() {
        let name = titled(&"很长的标题".repeat(80), "x", " 封面", "jpg");
        assert!(name.ends_with(" 封面.jpg"));
        assert_eq!(split_name(&name).0 + ".jpg", name);
    }

    #[test]
    fn names_are_valid_on_windows_and_macos() {
        assert_eq!(safe_component("CON", "x"), "_CON");
        assert_eq!(safe_component("lpt1.说明", "x"), "_lpt1.说明");
        assert_eq!(safe_component(" a/b:c?\n. ", "x"), "a b c");
        assert_eq!(safe_component("../..", "x"), "x");
        for long in ["👨‍👩‍👧‍👦".repeat(80), "很长的标题".repeat(80)] {
            let name = safe_component(&long, "x");
            assert!(name.len() <= MAX_BYTES && name.chars().count() <= MAX_CHARS && !name.is_empty());
        }
        assert_eq!(split_name("第1.5集 预告"), ("第1.5集 预告".into(), String::new()));
        assert_eq!(split_name("a.b.MOV"), ("a.b".into(), ".MOV".into()));
    }

    #[test]
    fn titles_skip_tags_links_and_decoration() {
        assert_eq!(readable_title("#旅行 #vlog\n🎬 山间日出 航拍 #风景\nhttps://a.test").as_deref(), Some("🎬 山间日出 航拍"));
        assert_eq!(readable_title("———\n🔥🔥\n"), None);
        assert_eq!(readable_title("京都 #小众[话题]#").as_deref(), Some("京都"));
    }
}
