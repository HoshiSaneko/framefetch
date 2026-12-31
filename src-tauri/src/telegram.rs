use crate::{
    links::{parse_link, Destination, MessageLink},
    models::{Account, MediaPreview, Settings},
    storage_layout::{readable_title, titled},
};
use grammers_client::{
    client::{ClientConfiguration, LoginToken, PasswordToken, RetryContext, RetryPolicy},
    media::{Downloadable, Media, PhotoSize},
    peer::Peer,
    Client,
};
use grammers_mtsender::{ConnectionParams, InvocationError, SenderPool};
use grammers_session::{storages::SqliteSession, types::{PeerId, PeerRef}, Session};
use grammers_tl_types as tl;
use std::{
    collections::HashMap,
    ops::ControlFlow,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::{sync::OnceCell, task::JoinHandle, time::timeout};

/// Milliseconds Telegram has asked us to wait since the app started, for the transfer log.
pub static THROTTLED_MS: AtomicU64 = AtomicU64::new(0);

/// Waits out short rate limits like the default policy, but leaves a trace in the log.
struct Patient;
impl RetryPolicy for Patient {
    fn should_retry(&self, context: &RetryContext) -> ControlFlow<(), Duration> {
        let wait = match &context.error {
            InvocationError::Rpc(error) if error.code == 420 && context.fail_count.get() <= 3 =>
                error.value.filter(|seconds| *seconds <= 30).map(|s| Duration::from_secs(s as u64)),
            InvocationError::Io(_) if context.fail_count.get() == 1 => Some(Duration::from_secs(1)),
            _ => None,
        };
        let Some(wait) = wait else { return ControlFlow::Break(()) };
        if matches!(context.error, InvocationError::Rpc(_)) { THROTTLED_MS.fetch_add(wait.as_millis() as u64, Ordering::Relaxed); }
        crate::logging::write(format!("[telegram] waiting {} s: {}", wait.as_secs(), context.error));
        ControlFlow::Continue(wait)
    }
}

#[derive(Default)]
pub struct AuthState {
    pub session: Option<Arc<SqliteSession>>,
    pub links: Option<Arc<Links>>,
    pub qr: Option<crate::qr_login::QrAttempt>,
    pub qr_update: Arc<AtomicBool>,
    pub client: Option<Client>,
    pub login_token: Option<LoginToken>,
    pub password_token: Option<PasswordToken>,
    pub runner: Option<JoinHandle<()>>,
    pub updates: Option<JoinHandle<()>>,
}

impl AuthState {
    pub fn disconnect(&mut self) {
        if let Some(client) = self.client.take() {
            client.disconnect();
        }
        if let Some(task) = self.runner.take() {
            task.abort();
        }
        if let Some(task) = self.updates.take() {
            task.abort();
        }
        self.login_token = None;
        self.password_token = None;
        self.qr = None;
        self.session = None;
        self.links = None;
        self.qr_update.store(false, Ordering::SeqCst);
    }
    pub async fn connect(&mut self, root: &Path, settings: &Settings) -> Result<Client, String> {
        if let Some(client) = &self.client {
            return Ok(client.clone());
        }
        let api_id = settings
            .api_id
            .parse::<i32>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or("请先填写有效的 API ID")?;
        let session = Arc::new(
            SqliteSession::open(root.join("telegram.session.sqlite"))
                .await
                .map_err(|e| format!("无法打开本地会话：{e}"))?,
        );
        let pool = SenderPool::with_configuration(
            session.clone(),
            api_id,
            ConnectionParams {
                device_model: "FrameFetch Desktop".into(),
                app_version: "0.1.0".into(),
                proxy_url: if settings.proxy_url.trim().is_empty() {
                    None
                } else {
                    Some(settings.proxy_url.clone())
                },
                ..Default::default()
            },
        );
        let client = Client::with_configuration(pool.handle, ClientConfiguration { retry_policy: Box::new(Patient), ..Default::default() });
        self.runner = Some(tokio::spawn(async move {
            pool.runner.run().await;
        }));
        let mut updates = pool.updates;
        let qr_update = self.qr_update.clone();
        self.updates = Some(tokio::spawn(async move {
            while let Some(update) = updates.recv().await {
                if crate::qr_login::is_login_update(&update) {
                    qr_update.store(true, Ordering::SeqCst);
                }
            }
        }));
        self.links = Some(Arc::new(Links::new(client.clone(), session.clone())));
        self.session = Some(session);
        self.client = Some(client.clone());
        Ok(client)
    }
}

pub async fn network<T>(
    future: impl std::future::Future<Output = Result<T, grammers_mtsender::InvocationError>>,
) -> Result<T, String> {
    timeout(Duration::from_secs(35), future)
        .await
        .map_err(|_| "连接 Telegram 超时，请检查网络或 SOCKS5 代理。".to_string())?
        .map_err(friendly_error)
}

pub fn friendly_error(error: impl std::fmt::Display) -> String {
    let text = error.to_string();
    if text.contains("PHONE_CODE_INVALID") {
        "验证码不正确，请重新输入。".into()
    } else if text.contains("PHONE_CODE_EXPIRED") {
        "验证码已过期，请重新获取。".into()
    } else if text.contains("PHONE_NUMBER_INVALID") {
        "手机号格式不正确，请包含国家区号。".into()
    } else if text.contains("FLOOD_WAIT") {
        format!("Telegram 暂时限制请求频率，请稍后重试。{text}")
    } else if text.contains("AUTH_KEY_UNREGISTERED") || text.contains("SESSION_REVOKED") {
        "会话已失效，请重新连接 Telegram。".into()
    } else if text.contains("CHANNEL_PRIVATE") {
        "当前账号无法访问此频道，请先在 Telegram 中加入。".into()
    } else {
        text
    }
}

pub fn account(user: &grammers_client::peer::User) -> Account {
    Account {
        connected: true,
        name: user.first_name().unwrap_or("Telegram 用户").to_string(),
        username: user.username().unwrap_or("").to_string(),
    }
}

#[derive(Clone)]
pub struct Resolved {
    pub preview: MediaPreview,
    pub media: Media,
    pub media_id: i64,
}

/// A channel, group or user whose messages can be read.
pub struct Source {
    peer: PeerRef,
    id: i64,
    name: String,
}

/// One Telegram connection plus everything worth remembering while it lasts.
/// Dropped on disconnect, so nothing leaks from one account to the next.
pub struct Links {
    client: Client,
    session: Arc<SqliteSession>,
    sources: Mutex<HashMap<String, Arc<OnceCell<Source>>>>,
    ready: Mutex<HashMap<String, Resolved>>,
    /// Counts successful logins to other data centers; also keeps them single-flight.
    logins: tokio::sync::Mutex<u64>,
}

impl Links {
    pub fn new(client: Client, session: Arc<SqliteSession>) -> Self {
        Self { client, session, sources: Default::default(), ready: Default::default(), logins: Default::default() }
    }

    /// Remember a resolved message for the worker that will download it.
    pub fn keep(&self, id: String, resolved: Resolved) {
        self.ready.lock().unwrap_or_else(|e| e.into_inner()).insert(id, resolved);
    }
    pub fn take(&self, id: &str) -> Option<Resolved> {
        self.ready.lock().unwrap_or_else(|e| e.into_inner()).remove(id)
    }

    /// Look a channel up once; everyone else waits for that answer. Failures are not remembered.
    async fn source(&self, destination: &Destination) -> Result<Arc<OnceCell<Source>>, String> {
        let key = format!("{destination:?}").to_lowercase();
        let cell = self.sources.lock().unwrap_or_else(|e| e.into_inner()).entry(key).or_default().clone();
        cell.get_or_try_init(|| self.find_source(destination)).await?;
        Ok(cell)
    }

    async fn find_source(&self, destination: &Destination) -> Result<Source, String> {
        let started = Instant::now();
        let peer = match destination {
            Destination::Public(username) => network(self.client.resolve_username(username)).await
                .map_err(|error| format!("查找频道失败：{error}"))?.ok_or("没有找到此频道或用户")?,
            Destination::Private(id) => match self.known_channel(*id).await {
                Some(peer) => peer,
                None => self.scan_dialogs(*id).await?,
            },
        };
        let reference = peer.to_ref().await.map_err(friendly_error)?.ok_or("无法访问此频道")?;
        crate::logging::write(format!("[telegram] found channel in {} ms", started.elapsed().as_millis()));
        Ok(Source { peer: reference, id: peer.id().bare_id_unchecked(), name: peer.name().unwrap_or("Telegram").to_string() })
    }

    /// Channels seen before are kept in the session file; asking for one directly takes a
    /// single request instead of paging through every chat.
    async fn known_channel(&self, id: i64) -> Option<Peer> {
        let reference = self.session.peer_ref(PeerId::channel(id)?).await.ok()??;
        network(self.client.resolve_peer(reference)).await.ok()
    }

    async fn scan_dialogs(&self, id: i64) -> Result<Peer, String> {
        let mut dialogs = self.client.iter_dialogs();
        while let Some(dialog) = network(dialogs.next()).await.map_err(|error| format!("读取频道列表失败：{error}"))? {
            if dialog.peer().id().bare_id_unchecked() == id && !matches!(dialog.peer(), Peer::User(_)) {
                return Ok(dialog.peer().clone());
            }
        }
        Err("未找到此私密频道，请确认当前账号已经加入。".into())
    }

    pub async fn resolve(&self, input: &str) -> Result<Resolved, String> {
        let link = parse_link(input)?;
        let destination = link.destination.clone();
        self.resolve_many(&destination, &[link]).await?.pop().unwrap_or_else(|| Err("此消息不存在或已被删除".into()))
    }

    /// Up to 100 messages of one channel in one request.
    pub async fn resolve_many(&self, destination: &Destination, links: &[MessageLink]) -> Result<Vec<Result<Resolved, String>>, String> {
        let cell = self.source(destination).await?;
        let source = cell.get().ok_or("无法访问此频道")?;
        let ids: Vec<i32> = links.iter().map(|link| link.message_id).collect();
        let messages = network(self.client.get_messages_by_id(source.peer, &ids)).await
            .map_err(|error| format!("读取消息失败：{error}"))?;
        Ok(links.iter().zip(messages).map(|(link, message)| describe(link, source, message)).collect())
    }

    /// One block of a file, asked directly from the data center that stores it.
    pub async fn file_block(&self, location: &tl::enums::InputFileLocation, dc: &AtomicI32, offset: u64, limit: i32) -> Result<Vec<u8>, String> {
        let request = tl::functions::upload::GetFile { precise: false, cdn_supported: false, location: location.clone(), offset: offset as i64, limit };
        let mut moves = 0;
        loop {
            let logins = *self.logins.lock().await;
            let target = dc.load(Ordering::Relaxed);
            let result = timeout(Duration::from_secs(60), self.client.invoke_in_dc(target, &request)).await
                .map_err(|_| "文件分块超时，请检查网络或 SOCKS5 代理。")?;
            match result {
                Ok(tl::enums::upload::File::File(file)) => return Ok(file.bytes),
                Ok(tl::enums::upload::File::CdnRedirect(_)) => return Err("Telegram 要求从 CDN 读取此文件，暂不支持。".into()),
                Err(InvocationError::Rpc(error)) if error.code == 303 && moves < 3 => {
                    moves += 1;
                    dc.store(error.value.ok_or("Telegram 返回了无效的数据中心")? as i32, Ordering::Relaxed);
                }
                Err(InvocationError::Rpc(error)) if error.name == "AUTH_KEY_UNREGISTERED" && moves < 3 => {
                    moves += 1;
                    self.login_to(target, logins).await?;
                }
                Err(InvocationError::Io(error)) => return Err(format!("网络中断：{error}")),
                Err(InvocationError::Dropped) => return Err("网络中断：连接已关闭".into()),
                Err(error) => return Err(friendly_error(error)),
            }
        }
    }

    async fn login_to(&self, dc: i32, seen: u64) -> Result<(), String> {
        let mut logins = self.logins.lock().await;
        // Another block already renewed the login while this one was waiting.
        if *logins != seen { return Ok(()); }
        let tl::enums::auth::ExportedAuthorization::Authorization(exported) =
            network(self.client.invoke(&tl::functions::auth::ExportAuthorization { dc_id: dc })).await?;
        network(self.client.invoke_in_dc(dc, &tl::functions::auth::ImportAuthorization { id: exported.id, bytes: exported.bytes })).await?;
        *logins += 1;
        crate::logging::write(format!("[telegram] authorized data center {dc}"));
        Ok(())
    }
}

/// Where the bytes of a photo or document live.
pub fn file_location(media: &Media) -> Option<(tl::enums::InputFileLocation, i32)> {
    let dc = match media {
        Media::Photo(photo) => match photo.raw.photo.as_ref()? { tl::enums::Photo::Photo(photo) => photo.dc_id, _ => return None },
        Media::Document(doc) => document_dc(doc)?,
        Media::Sticker(sticker) => document_dc(&sticker.document)?,
        _ => return None,
    };
    Some((media.to_raw_input_location()?, dc))
}
fn document_dc(doc: &grammers_client::media::Document) -> Option<i32> {
    match doc.raw.document.as_ref()? { tl::enums::Document::Document(doc) => Some(doc.dc_id), _ => None }
}

/// Failures that asking again cannot fix.
pub fn permanent(error: &str) -> bool {
    ["没有找到", "未找到", "无法访问", "USERNAME_INVALID", "USERNAME_NOT_OCCUPIED", "CHANNEL_INVALID"].iter().any(|s| error.contains(s))
}

fn describe(link: &MessageLink, source: &Source, message: Option<grammers_client::message::Message>) -> Result<Resolved, String> {
    let message = message.ok_or("此消息不存在或已被删除")?;
    // Resolve accessible media and let the download RPC determine availability.
    // noforwards is not used as a local download capability check.
    let media = message.media().ok_or("这条消息没有可下载的媒体或文件")?;
    let (original, ext, size, kind, media_id) = match &media {
        Media::Photo(photo) => {
            if photo.raw.ttl_seconds.is_some() { return Err("不支持保存阅后即焚媒体".into()); }
            (None, "jpg".to_string(), photo.size().unwrap_or(0) as u64, "图片", photo.id())
        }
        Media::Document(doc) => document_info(doc)?,
        Media::Sticker(sticker) => document_info(&sticker.document)?,
        _ => return Err("当前仅支持视频、图片、音频和文件，不支持此消息类型。".into()),
    };
    let caption = readable_title(message.text());
    let file_name = message_file_name(caption.as_deref(), original.as_deref(), &ext, message.date().with_timezone(&chrono::Local), message.id());
    Ok(Resolved {
        preview: MediaPreview {
            topics: message_topics(message.text(), message.fmt_entities().map(Vec::as_slice).unwrap_or(&[])),
            url: link.canonical.clone(),
            title: caption.unwrap_or_else(|| file_name.clone()).chars().take(120).collect(),
            file_name,
            thumbnail: None,
            size,
            source: source.name.clone(),
            source_id: source.id.to_string(),
            kind: kind.into(),
        },
        media,
        media_id,
    })
}

/// Caption, else the sender's file name, else date and message number.
fn message_file_name(caption: Option<&str>, original: Option<&str>, ext: &str, date: chrono::DateTime<chrono::Local>, id: i32) -> String {
    if let Some(caption) = caption { return titled(caption, "消息", "", ext); }
    if let Some(name) = original { return name.to_string(); }
    format!("{}_消息{id}.{ext}", date.format("%Y-%m-%d"))
}

fn message_topics(text: &str, entities: &[grammers_tl_types::enums::MessageEntity]) -> Vec<String> {
    // Telegram entity offsets and lengths count UTF-16 code units, not UTF-8 bytes.
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let mut topics = Vec::new();
    for entity in entities {
        let grammers_tl_types::enums::MessageEntity::Hashtag(tag) = entity else { continue };
        let (Ok(start), Ok(length)) = (usize::try_from(tag.offset), usize::try_from(tag.length)) else { continue };
        let Some(end) = start.checked_add(length) else { continue };
        let Some(units) = utf16.get(start..end) else { continue };
        let Ok(value) = String::from_utf16(units) else { continue };
        let Some(topic) = value.strip_prefix('#').filter(|topic| !topic.is_empty()) else { continue };
        if !topics.iter().any(|existing| existing == topic) {
            topics.push(topic.to_string());
        }
    }
    topics
}

#[cfg(test)]
mod topic_tests {
    use super::message_topics;
    use grammers_tl_types::{enums::MessageEntity, types::MessageEntityHashtag};

    fn hashtag(offset: i32, length: i32) -> MessageEntity {
        MessageEntity::Hashtag(MessageEntityHashtag { offset, length })
    }

    #[test]
    fn extracts_full_caption_with_utf16_offsets_and_deduplicates() {
        let text = format!("🎬{}\n#旅行 #video_2026 #旅行", "正文".repeat(100));
        let offset = text[..text.find('#').unwrap()].encode_utf16().count() as i32;
        assert_eq!(message_topics(&text, &[
            hashtag(offset, 3), hashtag(offset + 4, 11), hashtag(offset + 16, 3),
        ]), vec!["旅行", "video_2026"]);
    }

    #[test]
    fn ignores_unmarked_text_and_invalid_entities() {
        assert!(message_topics("https://example.com/#anchor #plain", &[]).is_empty());
        assert!(message_topics("🎬 #", &[
            hashtag(-1, 2), hashtag(0, 1), hashtag(3, 1),
            hashtag(0, -1), hashtag(100, 3),
        ]).is_empty());
    }
}

type DocumentInfo = (Option<String>, String, u64, &'static str, i64);
fn document_info(doc: &grammers_client::media::Document) -> Result<DocumentInfo, String> {
    if doc.raw.ttl_seconds.is_some() { return Err("不支持保存阅后即焚媒体".into()); }
    let mime = doc.mime_type().unwrap_or("application/octet-stream");
    let (kind, fallback) = if mime.starts_with("video/") {
        ("视频", match mime { "video/webm" => "webm", "video/quicktime" => "mov", "video/x-matroska" => "mkv", _ => "mp4" })
    } else if mime.starts_with("audio/") {
        ("音频", match mime { "audio/ogg" => "ogg", "audio/mp4" | "audio/x-m4a" => "m4a", "audio/flac" | "audio/x-flac" => "flac", "audio/wav" | "audio/x-wav" => "wav", _ => "mp3" })
    } else if mime.starts_with("image/") {
        ("图片", match mime { "image/png" => "png", "image/webp" => "webp", "image/gif" => "gif", _ => "jpg" })
    } else {
        ("文件", match mime { "application/zip" => "zip", "application/pdf" => "pdf", "application/x-tgsticker" => "tgs", _ => "bin" })
    };
    let name = doc.name().map(str::trim).filter(|name| !name.is_empty()).map(str::to_string);
    let ext = name.as_deref().and_then(|name| Path::new(name).extension()?.to_str())
        .filter(|ext| ext.len() <= 10 && ext.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or(fallback).to_string();
    Ok((name, ext, doc.size().unwrap_or(0) as u64, kind, doc.id()))
}

fn thumbs(media: &Media) -> Vec<PhotoSize> {
    match media {
        Media::Document(doc) => doc.thumbs(),
        Media::Photo(photo) => photo.thumbs(),
        _ => vec![],
    }
}

/// The tiny preview that already came with the message.
pub fn embedded_thumbnail(media: &Media) -> Option<Vec<u8>> {
    thumbs(media).iter().filter(|t| !matches!(t, PhotoSize::Path(_)))
        .filter_map(|t| t.to_data()).find(|b| !b.is_empty() && b.len() <= 65536)
}

// Thumbnail failure must never prevent media downloads. Bound both time and payload.
pub async fn thumbnail(links: &Links, media: &Media) -> Option<Vec<u8>> {
    let sizes = thumbs(media);
    let remote = sizes.iter().filter(|t| t.size() > 0 && t.size() <= 65536 && t.to_raw_input_location().is_some())
        .max_by_key(|t| t.size());
    if let (Some(location), Some((_, dc))) = (remote.and_then(|t| t.to_raw_input_location()), file_location(media)) {
        let dc = AtomicI32::new(dc);
        if let Ok(Ok(bytes)) = timeout(Duration::from_secs(10), links.file_block(&location, &dc, 0, 65536)).await {
            if image_type(&bytes).is_some() { return Some(bytes); }
        }
    }
    embedded_thumbnail(media)
}

pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8]) { Some("jpg") }
    else if bytes.starts_with(b"\x89PNG") { Some("png") }
    else if bytes.starts_with(b"RIFF") { Some("webp") }
    else { None }
}

/// For pictures shown before any task exists, such as the account avatar.
pub fn data_url(bytes: &[u8]) -> Option<String> {
    use base64::Engine as _;
    let kind = match image_type(bytes)? { "jpg" => "jpeg", other => other };
    Some(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[cfg(test)]
mod name_tests {
    use super::*;
    use chrono::TimeZone;
    #[test]
    fn names_prefer_caption_then_original_then_date() {
        let date = chrono::Local.with_ymd_and_hms(2026, 12, 28, 9, 0, 0).unwrap();
        assert_eq!(message_file_name(Some("山间日出/航拍"), Some("IMG_1.MOV"), "MOV", date, 1234), "山间日出 航拍.MOV");
        assert_eq!(message_file_name(None, Some("report.pdf"), "pdf", date, 1234), "report.pdf");
        assert_eq!(message_file_name(None, None, "mp4", date, 1234), "2026-12-28_消息1234.mp4");
    }
}
