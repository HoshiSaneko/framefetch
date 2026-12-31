use crate::{
    engine::{discard_partial, Shared},
    models::*,
    telegram,
};
use grammers_client::SignInError;
use std::{collections::HashSet, path::Path, sync::atomic::Ordering, time::Duration};
use tauri::{AppHandle, State, Manager};

#[tauri::command]
pub async fn playback_path(app: AppHandle, state: State<'_, Shared>, id: String) -> Result<String, String> {
    let data = state.0.data.lock().await;
    let task = data.tasks.iter().find(|t| t.id == id && t.status == Status::Completed)
        .ok_or("视频尚未下载完成")?;
    let path = Path::new(&task.output_path).canonicalize().map_err(|_| "文件已移动或删除")?;
    if !path.is_file() { return Err("文件不存在".into()); }
    app.asset_protocol_scope().allow_file(&path).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub async fn telegram_avatar(state: State<'_, Shared>) -> Result<Option<String>, String> {
    if !state.0.data.lock().await.account.connected { return Ok(None); }
    let (client, links) = {
        let auth = state.0.auth.lock().await;
        (auth.client.clone().ok_or("Telegram 尚未连接")?, auth.links.clone().ok_or("Telegram 尚未连接")?)
    };
    let result = tokio::time::timeout(Duration::from_secs(8), async {
        let user = client.get_me().await.ok()?;
        let peer = user.to_ref().await.ok()??;
        let photo = client.iter_profile_photos(peer).next().await.ok()??;
        telegram::thumbnail(&links, &grammers_client::media::Media::Photo(photo)).await.and_then(|bytes| telegram::data_url(&bytes))
    }).await.unwrap_or(None);
    Ok(result)
}

#[tauri::command]
pub async fn remove_downloads(
    app: AppHandle,
    state: State<'_, Shared>,
    ids: Vec<String>,
    delete_files: Option<bool>,
) -> Result<(), String> {
    let ids: HashSet<String> = ids.into_iter().collect();
    state.0.stop(&ids).await?;
    let running = state.0.running.lock().await;
    let mut data = state.0.data.lock().await;
    let (targets, remaining): (Vec<_>, Vec<_>) = data.tasks.iter().cloned().partition(|t| ids.contains(&t.id));
    if targets.iter().any(|t| running.contains_key(&t.id)) {
        return Err("有下载还没有停下来，请稍后再试。".into());
    }
    if delete_files.unwrap_or(false) {
        crate::removal::delete_task_files(&targets, &remaining)?;
    } else {
        // Half a file is of no use without its record.
        for task in targets.iter().filter(|t| t.status != Status::Completed) { discard_partial(task)?; }
    }
    data.tasks = remaining;
    drop(data);
    drop(running);
    let thumbs = state.0.thumbs();
    for path in targets.iter().filter_map(|t| t.thumbnail.as_deref()).map(Path::new).filter(|p| p.starts_with(&thumbs)) {
        let _ = std::fs::remove_file(path);
    }
    state.0.persist(&app).await
}

#[tauri::command]
pub async fn open_download(
    app: AppHandle,
    state: State<'_, Shared>,
    id: String,
) -> Result<(), String> {
    let data = state.0.data.lock().await;
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == id && t.status == Status::Completed)
        .ok_or("文件尚未下载完成")?;
    if !Path::new(&task.output_path).is_file() {
        return Err("文件已移动或删除。".into());
    }
    app.opener()
        .open_path(&task.output_path, None::<String>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_external_link(app: AppHandle, url: String) -> Result<(), String> {
    let parsed = url::Url::parse(&url).map_err(|_| "无效链接")?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err("仅允许打开网页链接。".into());
    }
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn snapshot(app: AppHandle, state: State<'_, Shared>) -> Result<Snapshot, String> {
    Ok(state.0.snapshot(&app).await)
}

pub(crate) fn validate_settings(settings: &Settings, require_api: bool) -> Result<(), String> {
    if !(1..=4).contains(&settings.concurrency) {
        return Err("并发任务数应为 1 到 4".into());
    }
    if !Path::new(&settings.download_dir).is_absolute() {
        return Err("请选择一个有效的绝对路径作为下载文件夹".into());
    }
    if require_api || !settings.api_id.is_empty() || !settings.api_hash.is_empty() {
        if settings
            .api_id
            .parse::<i32>()
            .ok()
            .filter(|x| *x > 0)
            .is_none()
            || settings.api_hash.len() != 32
            || !settings.api_hash.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err("请输入有效的 API ID 和 32 位 API Hash".into());
        }
    }
    if !settings.proxy_url.trim().is_empty() {
        let proxy = url::Url::parse(&settings.proxy_url).map_err(|_| "代理地址格式无效")?;
        if proxy.scheme() != "socks5" || proxy.host_str().is_none() || proxy.port().is_none() {
            return Err("代理格式应为 socks5://主机:端口".into());
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, Shared>,
    settings: Settings,
) -> Result<Settings, String> {
    validate_settings(&settings, false)?;
    let mut auth = state.0.auth.lock().await;
    let mut data = state.0.data.lock().await;
    let connection_changed = data.settings.api_id != settings.api_id
        || data.settings.api_hash != settings.api_hash
        || data.settings.proxy_url != settings.proxy_url;
    if connection_changed && data.account.connected {
        return Err("修改连接设置前，请先退出 Telegram 账号。".into());
    }
    if connection_changed {
        auth.disconnect();
    }
    data.settings = settings.clone();
    drop(data);
    drop(auth);
    state.0.persist(&app).await?;
    Ok(settings)
}

#[tauri::command]
pub async fn restore_session(app: AppHandle, state: State<'_, Shared>) -> Result<Account, String> {
    let mut auth = state.0.auth.lock().await;
    let settings = state.0.data.lock().await.settings.clone();
    if settings.api_id.is_empty() || !state.0.root.join("telegram.session.sqlite").exists() {
        return Ok(Account::default());
    }
    let client = auth.connect(&state.0.root, &settings).await?;
    if !telegram::network(client.is_authorized()).await? {
        return Ok(Account::default());
    }
    let account = telegram::account(&telegram::network(client.get_me()).await?);
    state.0.data.lock().await.account = account.clone();
    state.0.emit(&app);
    state.0.describe_telegram(app);
    Ok(account)
}

#[tauri::command]
pub async fn send_code(
    app: AppHandle,
    state: State<'_, Shared>,
    settings: Settings,
    phone: String,
) -> Result<AuthResult, String> {
    validate_settings(&settings, true)?;
    if !phone.starts_with('+')
        || !(8..=16).contains(&phone.len())
        || !phone[1..].bytes().all(|x| x.is_ascii_digit())
    {
        return Err("请输入包含国家区号的有效手机号".into());
    }
    let mut auth = state.0.auth.lock().await;
    let mut data = state.0.data.lock().await;
    if data.account.connected {
        return Ok(AuthResult {
            step: "connected".into(),
            hint: String::new(),
            account: Some(data.account.clone()),
        });
    }
    if data.settings.api_id != settings.api_id
        || data.settings.api_hash != settings.api_hash
        || data.settings.proxy_url != settings.proxy_url
    {
        auth.disconnect();
    }
    data.settings = settings.clone();
    drop(data);
    state.0.persist(&app).await?;
    let client = auth.connect(&state.0.root, &settings).await?;
    if telegram::network(client.is_authorized()).await? {
        let account = telegram::account(&telegram::network(client.get_me()).await?);
        state.0.data.lock().await.account = account.clone();
        state.0.emit(&app);
        return Ok(AuthResult {
            step: "connected".into(),
            hint: String::new(),
            account: Some(account),
        });
    }
    auth.login_token =
        Some(telegram::network(client.request_login_code(&phone, &settings.api_hash)).await?);
    auth.password_token = None;
    Ok(AuthResult {
        step: "code".into(),
        hint: String::new(),
        account: None,
    })
}

#[tauri::command]
pub async fn sign_in(
    app: AppHandle,
    state: State<'_, Shared>,
    code: String,
) -> Result<AuthResult, String> {
    let mut auth = state.0.auth.lock().await;
    let client = auth.client.clone().ok_or("请先发送验证码")?;
    let token = auth
        .login_token
        .as_ref()
        .ok_or("验证码已失效，请重新发送")?;
    let result = tokio::time::timeout(Duration::from_secs(35), client.sign_in(token, code.trim()))
        .await
        .map_err(|_| "登录超时，请重试")?;
    match result {
        Ok(user) => {
            auth.login_token = None;
            auth.password_token = None;
            let account = telegram::account(&user);
            state.0.data.lock().await.account = account.clone();
            state.0.emit(&app);
            state.0.describe_telegram(app);
            Ok(AuthResult {
                step: "connected".into(),
                hint: String::new(),
                account: Some(account),
            })
        }
        Err(SignInError::PasswordRequired(token)) => {
            let hint = token.hint().unwrap_or("").to_string();
            auth.password_token = Some(token);
            Ok(AuthResult {
                step: "password".into(),
                hint,
                account: None,
            })
        }
        Err(SignInError::InvalidCode) => Err("验证码不正确，请重新输入。".into()),
        Err(SignInError::SignUpRequired) => {
            Err("此号码尚未注册，请先使用 Telegram 官方客户端注册。".into())
        }
        Err(error) => Err(telegram::friendly_error(error)),
    }
}

#[tauri::command]
pub async fn check_password(
    app: AppHandle,
    state: State<'_, Shared>,
    password: String,
    attempt_id: Option<String>,
) -> Result<AuthResult, String> {
    let mut auth = state.0.auth.lock().await;
    if let Some(id) = attempt_id.as_deref() {
        crate::qr_login::validate_attempt(&auth, id)?;
        if !auth
            .qr
            .as_ref()
            .is_some_and(|qr| qr.current.step == "password")
        {
            return Err("请先使用手机扫码确认登录。".into());
        }
    }
    let client = auth.client.clone().ok_or("请重新登录")?;
    // Refresh SRP parameters on each try so timeout and invalid-password retries remain usable.
    if attempt_id.is_some() {
        let password_info = telegram::network(
            client.invoke(&grammers_tl_types::functions::account::GetPassword {}),
        )
        .await?;
        auth.password_token = Some(grammers_client::client::PasswordToken::new(
            password_info.into(),
        ));
    }
    let token = auth.password_token.take().ok_or("验证已失效，请重新登录")?;
    let result = tokio::time::timeout(
        Duration::from_secs(35),
        client.check_password(token, password.as_bytes()),
    )
    .await
    .map_err(|_| "验证超时，请重新开始登录")?;
    match result {
        Ok(user) => {
            auth.login_token = None;
            auth.qr = None;
            let account = telegram::account(&user);
            state.0.data.lock().await.account = account.clone();
            state.0.emit(&app);
            state.0.describe_telegram(app);
            Ok(AuthResult {
                step: "connected".into(),
                hint: String::new(),
                account: Some(account),
            })
        }
        Err(SignInError::InvalidPassword(token)) => {
            auth.password_token = Some(token);
            Err("两步验证密码不正确，请重试。".into())
        }
        Err(error) => Err(telegram::friendly_error(error)),
    }
}

#[tauri::command]
pub async fn logout(app: AppHandle, state: State<'_, Shared>) -> Result<(), String> {
    let mut auth = state.0.auth.lock().await;
    let running = state.0.running.lock().await;
    if !running.is_empty() {
        return Err("请先暂停下载，等待任务停止后再退出账号。".into());
    }
    let client = auth.client.clone().ok_or("当前没有已连接的账号")?;
    let previous_account = {
        let mut data = state.0.data.lock().await;
        let previous = data.account.clone();
        data.account.connected = false;
        previous
    };
    drop(running);
    if let Err(error) = telegram::network(client.sign_out()).await {
        if !error.contains("会话已失效") {
            state.0.data.lock().await.account = previous_account;
            state.0.emit(&app);
            return Err(error);
        }
    }
    auth.disconnect();
    let mut data = state.0.data.lock().await;
    data.account = Account::default();
    for task in &mut data.tasks {
        if task.status == Status::Queued {
            task.status = Status::Paused;
            task.updated_at = now();
        }
    }
    drop(data);
    state.0.persist(&app).await
}

#[tauri::command]
pub async fn preview_link(state: State<'_, Shared>, url: String) -> Result<MediaPreview, String> {
    let provider = crate::providers::for_url(&url)?;
    crate::providers::require_available(provider)?;
    provider.preview(&state.0, &url).await.map(|r| r.preview)
}

fn canonical(input: &str) -> Result<(&'static str, &'static str, String, String), String> {
    let input = input.split_whitespace().find(|s| s.starts_with("https://") || s.starts_with("http://")).unwrap_or(input)
        .trim_end_matches(['。', '，', ')', '）']);
    let provider = crate::providers::for_url(input)?;
    crate::providers::require_available(provider)?;
    let info = provider.info();
    let (url, title) = match info.id {
        "douyin" => (crate::douyin_download::canonical(input)?, "抖音作品".to_string()),
        "xiaohongshu" => (crate::xiaohongshu_download::canonical(input)?, "小红书作品".to_string()),
        "bilibili" => (crate::bilibili_download::canonical(input)?, "哔哩哔哩视频".to_string()),
        _ => {
            let link = crate::links::parse_link(input)?;
            (link.canonical, format!("消息 {}", link.message_id))
        }
    };
    Ok((info.id, info.name, url, title))
}

/// Add links to the list without touching the network. Everything else happens in the queue.
pub(crate) fn add_links(data: &mut Snapshot, urls: Vec<String>, force: bool, telegram: bool) -> Vec<AddResult> {
    let root = Path::new(&data.settings.download_dir).to_path_buf();
    let time = now();
    let mut added: Vec<DownloadTask> = vec![];
    // Most links are new; one lookup spares them a walk through the whole list.
    let known: HashSet<String> = data.tasks.iter().flat_map(|t| [link_key(&t.url), link_key(&t.origin)]).map(String::from).collect();
    let results = urls.into_iter().map(|input| {
        let (platform, name, url, title) = match canonical(&input) {
            Ok(link) => link,
            Err(error) => return AddResult::error(&input, error),
        };
        if platform == "telegram" && !telegram { return AddResult::error(&input, "请先连接 Telegram".into()); }
        let key = link_key(&url);
        let same = |t: &DownloadTask| (link_key(&t.url) == key || link_key(&t.origin) == key)
            && t.bilibili.as_ref().is_none_or(|s| s.kind == "video");
        if let Some(task) = added.iter().find(|t| same(t)) {
            return AddResult::existing(&input, Existing::Listed(task.id.clone()));
        }
        if !force && known.contains(key) {
            if let Some(found) = data.existing(same) { return AddResult::existing(&input, found); }
        }
        let mut task = DownloadTask::queued(platform, name, url, title, &root);
        task.created_at = time;
        match platform {
            "xiaohongshu" => task.xiaohongshu = Some(crate::xiaohongshu_download::default_selection()),
            "bilibili" => task.bilibili = Some(crate::bilibili_download::Selection { kind: "video".into(), format: None }),
            _ => (),
        }
        added.push(task);
        AddResult::added(&input)
    }).collect();
    data.tasks.splice(0..0, added);
    results
}

#[tauri::command]
pub async fn enqueue_links(app: AppHandle, state: State<'_, Shared>, urls: Vec<String>, force: Option<bool>) -> Result<Vec<AddResult>, String> {
    if urls.is_empty() || urls.len() > 500 { return Err("每次请添加 1 至 500 个链接".into()); }
    // Accept links while the saved login is still being restored.
    let session = state.0.root.join("telegram.session.sqlite").exists();
    let results = {
        let mut data = state.0.data.lock().await;
        if !Path::new(&data.settings.download_dir).is_absolute() { return Err("请选择有效的绝对下载路径".into()); }
        let telegram = data.account.connected || session;
        add_links(&mut data, urls, force.unwrap_or(false), telegram)
    };
    state.0.persist(&app).await?;
    state.0.describe_telegram(app);
    Ok(results)
}

/// Pause, resume or cancel any number of downloads in one step. Items the action does not
/// apply to are left alone.
#[tauri::command]
pub async fn control_downloads(app: AppHandle, state: State<'_, Shared>, ids: Vec<String>, action: String) -> Result<(), String> {
    if !["pause", "resume", "cancel"].contains(&action.as_str()) { return Err("未知任务操作".into()); }
    let ids: HashSet<String> = ids.into_iter().collect();
    let mut discard = vec![];
    let mut disconnected = false;
    {
        let running = state.0.running.lock().await;
        let mut data = state.0.data.lock().await;
        let connected = data.account.connected;
        // Acting on a scan also acts on everything it has found.
        let batches: Vec<_> = data.tasks.iter().filter(|t| t.discovery.is_some() && ids.contains(&t.id))
            .filter_map(|t| t.batch.as_ref().map(|b| b.id.clone())).collect();
        for task in data.tasks.iter_mut().filter(|t| ids.contains(&t.id) || t.batch.as_ref().is_some_and(|b| batches.contains(&b.id))) {
            if task.status == Status::Completed || (task.status == Status::Canceled && action != "resume") { continue; }
            match action.as_str() {
                "resume" => {
                    if !matches!(task.status, Status::Paused | Status::Failed | Status::Canceled) { continue; }
                    if task.platform == "telegram" && !connected { disconnected = true; continue; }
                    task.status = Status::Queued;
                    task.error = None;
                }
                "pause" => {
                    if task.status == Status::Failed { continue; }
                    if let Some(control) = running.get(&task.id) { control.store(1, Ordering::SeqCst); }
                    task.status = Status::Paused;
                }
                _ => {
                    match running.get(&task.id) {
                        Some(control) => control.store(2, Ordering::SeqCst),
                        None => discard.push(task.clone()),
                    }
                    task.status = Status::Canceled;
                }
            }
            task.speed = 0;
            task.updated_at = now();
        }
    }
    state.0.persist(&app).await?;
    for task in &discard { discard_partial(task)?; }
    if action == "resume" { state.0.describe_telegram(app); }
    if disconnected { return Err("Telegram 任务未继续，请先连接 Telegram。".into()); }
    Ok(())
}

#[tauri::command]
pub async fn open_logs(app: AppHandle, state: State<'_, Shared>) -> Result<(), String> {
    let folder = crate::logging::directory(&state.0.root);
    app.opener().open_path(folder.to_string_lossy().to_string(), None::<String>).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reveal_download(
    app: AppHandle,
    state: State<'_, Shared>,
    id: String,
) -> Result<(), String> {
    let data = state.0.data.lock().await;
    let task = data
        .tasks
        .iter()
        .find(|t| t.id == id && t.status == Status::Completed)
        .ok_or("该文件尚未下载完成")?;
    if let (Some(_), Some(batch)) = (&task.discovery, &task.batch) {
        // A scan has no file of its own; show where its works were saved.
        let file = data.tasks.iter().find(|t| t.discovery.is_none() && t.status == Status::Completed
            && t.batch.as_ref().is_some_and(|b| b.id == batch.id) && Path::new(&t.output_path).is_file()).ok_or("还没有下载完成的作品")?;
        return app.opener().reveal_item_in_dir(&file.output_path).map_err(|e| e.to_string());
    }
    if !Path::new(&task.output_path).is_file() {
        return Err("文件已移动或删除。".into());
    }
    app.opener()
        .reveal_item_in_dir(&task.output_path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_download_folder(app: AppHandle, state: State<'_, Shared>) -> Result<(), String> {
    let folder = state.0.data.lock().await.settings.download_dir.clone();
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|e| e.to_string())?;
    app.opener()
        .open_path(folder, None::<String>)
        .map_err(|e| e.to_string())
}

/// Supported links in the clipboard that are not in the list yet. Other text never leaves here.
#[tauri::command]
pub async fn clipboard_links(state: State<'_, Shared>) -> Result<Vec<String>, String> {
    if !state.0.data.lock().await.settings.watch_clipboard { return Ok(vec![]); }
    let text = crate::system::clipboard_text().unwrap_or_default();
    Ok(new_links(&*state.0.data.lock().await, &text))
}

fn new_links(data: &Snapshot, text: &str) -> Vec<String> {
    static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"https?://[^\s，。）)」】]+").unwrap());
    let mut seen: HashSet<String> = data.tasks.iter().flat_map(|t| [link_key(&t.url), link_key(&t.origin)]).map(String::from).collect();
    LINK.find_iter(text).filter_map(|link| {
        let (_, _, url, _) = canonical(link.as_str()).ok()?;
        seen.insert(link_key(&url).into()).then(|| link.as_str().to_string())
    }).take(100).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> Snapshot {
        let root = std::env::temp_dir().join(format!("framefetch-add-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        Snapshot { settings: Settings { download_dir: root.to_string_lossy().into_owned(), concurrency: 4, ..Default::default() }, ..Default::default() }
    }
    fn status(results: &[AddResult]) -> Vec<AddStatus> { results.iter().map(|r| r.status).collect() }

    #[test]
    fn mixed_links_are_added_in_order_and_bad_ones_do_not_block_the_rest() {
        let mut data = workspace();
        let urls = ["https://t.me/demo/1", "https://example.com/x", "https://www.bilibili.com/video/BV1xx411c7mD", "https://t.me/s/demo/1", "分享 https://v.douyin.com/abc/ 复制打开"];
        let results = add_links(&mut data, urls.map(String::from).to_vec(), false, true);
        assert_eq!(status(&results), [AddStatus::Added, AddStatus::Error, AddStatus::Added, AddStatus::Active, AddStatus::Added]);
        let platforms: Vec<_> = data.tasks.iter().map(|t| t.platform.as_str()).collect();
        assert_eq!(platforms, ["telegram", "bilibili", "douyin"]);
        assert!(data.tasks.iter().all(|t| t.status == Status::Queued && t.batch.is_none()));
    }

    #[test]
    fn a_finished_link_prompts_only_while_its_file_exists() {
        let mut data = workspace();
        let link = || vec!["https://t.me/demo/1".to_string()];
        add_links(&mut data, link(), false, true);
        assert_eq!(status(&add_links(&mut data, link(), false, true)), [AddStatus::Active]);
        let file = Path::new(&data.settings.download_dir).join("a.mp4");
        std::fs::write(&file, b"x").unwrap();
        data.tasks[0].status = Status::Completed;
        data.tasks[0].output_path = file.to_string_lossy().into_owned();
        let id = data.tasks[0].id.clone();
        let results = add_links(&mut data, link(), false, true);
        assert_eq!((results[0].status, results[0].task_id.as_ref()), (AddStatus::Duplicate, Some(&id)));
        // Choosing to download again keeps the first record and file.
        assert_eq!(status(&add_links(&mut data, link(), true, true)), [AddStatus::Added]);
        assert_eq!(data.tasks.len(), 2);
        data.tasks.remove(0);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(status(&add_links(&mut data, link(), false, true)), [AddStatus::Added]);
        assert_eq!(data.tasks.len(), 1);
        assert_ne!(data.tasks[0].id, id);
        let _ = std::fs::remove_dir_all(&data.settings.download_dir);
    }

    #[test]
    fn clipboard_offers_only_new_supported_links() {
        let mut data = workspace();
        add_links(&mut data, vec!["https://t.me/demo/1".into()], false, true);
        let text = "看这个 https://t.me/demo/1 和 https://t.me/demo/2，还有 https://t.me/demo/2 https://example.com/x https://v.douyin.com/abc/ 密码是 123";
        assert_eq!(new_links(&data, text), ["https://t.me/demo/2", "https://v.douyin.com/abc/"]);
        assert!(new_links(&data, "普通文字").is_empty());
    }

    #[test]
    fn share_tokens_do_not_hide_duplicates() {
        let mut data = workspace();
        let link = |token: &str| vec![format!("https://www.xiaohongshu.com/explore/6aa7b8680000000025037390?xsec_token={token}")];
        add_links(&mut data, link("a"), false, true);
        assert_eq!(status(&add_links(&mut data, link("b"), false, true)), [AddStatus::Active]);
    }

    #[test]
    fn telegram_links_need_an_account() {
        let mut data = workspace();
        let results = add_links(&mut data, vec!["https://t.me/demo/1".into()], false, false);
        assert_eq!(status(&results), [AddStatus::Error]);
        assert!(data.tasks.is_empty());
    }
}
