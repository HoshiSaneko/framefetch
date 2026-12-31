import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { ChevronLeft, ChevronRight, FolderOpen, Maximize, Pause, Trash2, Play, Volume2, VolumeX, ArrowUpRight } from "lucide-react";
import { Modal } from "./Modal";
import { api } from "./bridge";
import { describe, displayName, errorText, kindOf } from "./media";
import { TopicTags } from "./TopicTags";
import type { DownloadTask } from "./types";

const AUDIO_SETTINGS_KEY = "framefetch.previewAudio";
type PreviewAudio = {volume: number; muted: boolean};
function readPreviewAudio(): PreviewAudio {
  try {
    const saved = JSON.parse(localStorage.getItem(AUDIO_SETTINGS_KEY) || "null");
    return {
      volume: typeof saved?.volume === "number" && Number.isFinite(saved.volume) ? Math.min(1, Math.max(0, saved.volume)) : 1,
      muted: saved?.muted === true,
    };
  } catch { return {volume: 1, muted: false}; }
}

const time = (seconds: number) => `${Math.floor(seconds / 60)}:${Math.floor(seconds % 60).toString().padStart(2, "0")}`;
export function SeekBar({src, duration, current, disabled, onSeek}: {
  src: string; duration: number; current: number; disabled: boolean; onSeek: (value: number) => void;
}) {
  const preview = useRef<HTMLVideoElement>(null);
  const [hover, setHover] = useState<{seconds: number; left: number} | null>(null);
  const [ready, setReady] = useState(false);
  const [failed, setFailed] = useState(false);
  const seekPreview = () => {
    const el = preview.current;
    if (el && hover && el.readyState >= 1) el.currentTime = Math.min(hover.seconds, Math.max(0, duration - 0.05));
  };
  useEffect(() => {
    setReady(false);
    const timer = window.setTimeout(seekPreview, 100);
    return () => window.clearTimeout(timer);
  }, [hover, duration]);
  return <div className="video-seek-wrap" onMouseLeave={() => {setHover(null); setFailed(false);}}>
    <input className="video-seek" aria-label="播放进度" type="range" min={0} max={duration || 1} step={0.1} value={Math.min(current, duration || 1)} disabled={disabled}
      onMouseMove={e => {
        if (disabled || !duration) return;
        const rect = e.currentTarget.getBoundingClientRect();
        const x = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
        setHover({seconds: x / Math.max(1, rect.width) * duration, left: Math.max(88, Math.min(rect.width - 88, x))});
      }}
      onChange={e => onSeek(Number(e.target.value))} />
    {hover && <div className="video-hover-preview" style={{left: hover.left}} role="tooltip" aria-label={`预览 ${time(hover.seconds)}`}>
      <div className="video-hover-frame">
        <video ref={preview} src={src} muted playsInline preload="metadata" aria-hidden="true" style={{opacity: ready ? 1 : 0}}
          onLoadedMetadata={seekPreview} onSeeked={() => {if (preview.current && Math.abs(preview.current.currentTime - Math.min(hover.seconds, duration - 0.05)) < 0.2) setReady(true);}}
          onLoadedData={() => {if (preview.current && Math.abs(preview.current.currentTime - Math.min(hover.seconds, duration - 0.05)) < 0.2) setReady(true);}}
          onError={() => setFailed(true)} />
        {!ready && <span>{failed ? "预览不可用" : "加载预览…"}</span>}
      </div>
      <span className="video-hover-time">{time(hover.seconds)}</span>
    </div>}
  </div>;
}
export function VideoPlayer({task, items = [], onSelect, onClose, onReveal, onRemove}: {
  task: DownloadTask; items?: DownloadTask[]; onSelect?: (id: string) => void; onClose: () => void; onReveal?: () => void; onRemove?: () => void;
}) {
  const index = items.findIndex(item => item.id === task.id);
  const step = (by: number) => { const next = items[index + by]; if (next) onSelect?.(next.id); };
  const image = kindOf(task.fileName) === "图片";
  const video = useRef<HTMLVideoElement>(null);
  const surface = useRef<HTMLDivElement>(null);
  const [src, setSrc] = useState("");
  const [error, setError] = useState("");
  const [playing, setPlaying] = useState(false);
  const [duration, setDuration] = useState(0);
  const [current, setCurrent] = useState(0);
  const [{volume, muted}, setAudio] = useState(readPreviewAudio);
  const updateAudio = (audio: PreviewAudio) => {
    setAudio(audio);
    try { localStorage.setItem(AUDIO_SETTINGS_KEY, JSON.stringify(audio)); } catch { /* Playback still works if storage is unavailable. */ }
  };
  // Apply saved levels before the first source can autoplay, and on source changes.
  useLayoutEffect(() => {
    if (video.current) { video.current.volume = volume; video.current.muted = muted; }
  }, [volume, muted, src, image]);
  useEffect(() => {
    let alive = true;
    setSrc(""); setError("");
    api.playbackPath(task.id).then(path => {if (alive) setSrc(convertFileSrc(path));})
      .catch(e => {if (alive) setError(typeof e === "string" ? e : "无法打开文件");});
    const element = video.current;
    return () => { alive = false; if (element) {element.pause(); element.removeAttribute("src"); element.load();} };
  }, [task.id]);
  const toggle = () => {
    const el = video.current;
    if (!el || !src) return;
    if (el.paused) void el.play().catch(() => setError("当前视频无法播放，请尝试系统播放器。"));
    else el.pause();
  };
  useEffect(() => { setPlaying(false); setDuration(0); setCurrent(0); }, [task.id]);
  return <Modal title={displayName(task)} className={`video-player-modal ${items.length > 1 ? "viewer-many" : ""}`} onClose={onClose}>
    <div className="viewer-bar">
      <span>{task.source} · {describe(task)}{items.length > 1 && <span className="viewer-count">{index + 1} / {items.length}</span>}</span>{!!task.topics?.length && <TopicTags topics={task.topics}/>}
      <button className="button quiet" onClick={() => void api.openFile(task.id).catch(e => setError(errorText(e)))}><ArrowUpRight/>用系统应用打开</button>
      {onReveal && <button className="icon-button" aria-label="打开所在位置" title="打开所在位置" onClick={onReveal}><FolderOpen size={18}/></button>}
      {onRemove && <button className="icon-button" aria-label="删除" title="删除" onClick={onRemove}><Trash2 size={18}/></button>}
    </div>
    <div ref={surface} className="video-player-surface">
      <div className="video-stage">
        {image ? (src && <img className="media-preview-image" src={src} alt={displayName(task)} onError={() => setError("图片加载失败，请检查文件是否存在。")}/>) : <video ref={video} src={src || undefined} poster={task.thumbnail || undefined} autoPlay playsInline preload="metadata"
          onClick={toggle} onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => setPlaying(false)}
          onLoadedMetadata={() => setDuration(Number.isFinite(video.current!.duration) ? video.current!.duration : 0)}
          onTimeUpdate={() => setCurrent(video.current!.currentTime)}
          onError={() => setError("当前视频无法播放，请尝试系统播放器。")} />}
        {!src && !error && <span className="video-loading">{image ? "正在打开图片…" : "正在打开…"}</span>}
        {error && <div className="video-error" role="alert"><p>{error}</p><button className="button" onClick={() => void api.openFile(task.id).catch(() => setError("无法打开文件，请检查文件是否存在。"))}><ArrowUpRight size={17} />{image ? "系统应用打开" : "系统播放器打开"}</button></div>}
      </div>
      {!image && <div className="video-controls">
        <SeekBar src={src} duration={duration} current={current} disabled={!duration || !!error} onSeek={value => {if (video.current) video.current.currentTime = value; setCurrent(value);}} />
        <div className="video-control-row">
          <button className="video-play" aria-label={playing ? "暂停播放" : "播放视频"} disabled={!src || !!error} onClick={toggle}>{playing ? <Pause size={23} /> : <Play size={23} />}</button>
          <span className="video-time">{time(current)} <span>/ {time(duration)}</span></span>
          <div className="video-volume"><button aria-label={muted ? "取消静音" : "静音"} onClick={() => updateAudio({volume, muted: !muted})}>{muted || volume === 0 ? <VolumeX size={20} /> : <Volume2 size={20} />}</button>
            <input aria-label="音量" type="range" min={0} max={1} step={0.01} value={muted ? 0 : volume} onChange={e => updateAudio({volume: Number(e.target.value), muted: false})} />
          </div>
          <button aria-label="全屏播放" onClick={() => {const operation = document.fullscreenElement ? document.exitFullscreen() : surface.current?.requestFullscreen(); void operation?.catch(() => setError("当前窗口不支持全屏播放。"));}}><Maximize size={20} /></button>
        </div>
      </div>}
    </div>
    {items.length > 1 && <><button className="icon-button viewer-step previous" aria-label="上一个" disabled={index <= 0} onClick={() => step(-1)}><ChevronLeft size={24}/></button><button className="icon-button viewer-step next" aria-label="下一个" disabled={index >= items.length - 1} onClick={() => step(1)}><ChevronRight size={24}/></button></>}
  </Modal>;
}
