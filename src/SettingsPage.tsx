import { useEffect, useState } from "react";
import { AboutModal } from "./AboutModal";
import { BilibiliCard } from "./BilibiliCard";
import { api } from "./bridge";
import { DouyinCard } from "./DouyinCard";
import { errorText } from "./media";
import { PlatformCardHeader } from "./PlatformCardHeader";
import { Segments } from "./Segments";
import type { Theme } from "./theme";
import type { Account, Settings } from "./types";
import { XiaohongshuCard } from "./XiaohongshuCard";

const automatic = [
  ["resumeOnStart", "重启后继续下载", "手动暂停的保持暂停"],
  ["notifyFinished", "下载完成后通知", "一批文件只通知一次"],
  ["watchClipboard", "识别剪贴板链接", "只提示，不会自动下载"],
  ["keepRunning", "关闭窗口后继续下载", "在系统托盘中运行，可从托盘退出"],
] as const;

function TelegramCard({ account, onLogin, onError }: { account: Account; onLogin: () => void; onError: (error: unknown) => void }) {
  const [avatar, setAvatar] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    setAvatar(null);
    if (account.connected) void api.telegramAvatar().then(value => { if (alive) setAvatar(value); }).catch(() => {});
    return () => { alive = false; };
  }, [account.connected, account.username, account.name]);
  return <section className="platform-card telegram">
    <PlatformCardHeader id="telegram" name="Telegram" connected={account.connected}/>
    <div className="platform-card-bottom">{account.connected ? <>
      <span className="connected-name">{avatar ? <img className="account-avatar" src={avatar} alt="Telegram 账号头像" onError={() => setAvatar(null)}/> : <span className="account-avatar account-avatar-fallback">{Array.from(account.name || "T")[0]}</span>}<span className="account-nickname">{account.name}</span></span>
      <button className="button" onClick={() => void api.logout().catch(onError)}>断开连接</button></>
      : <button className="button" onClick={onLogin}>扫码登录</button>}</div>
  </section>;
}

export function SettingsPage({ settings, account, theme, onTheme, onLogin, onDouyin, onError }: {
  settings: Settings; account: Account; theme: Theme; onTheme: (theme: Theme) => void; onLogin: () => void;
  onDouyin: (connected: boolean) => void; onError: (error: unknown) => void;
}) {
  const [proxy, setProxy] = useState(settings.proxyUrl);
  const [proxyError, setProxyError] = useState("");
  const [about, setAbout] = useState(false);
  useEffect(() => setProxy(settings.proxyUrl), [settings.proxyUrl]);
  const save = (patch: Partial<Settings>) => api.saveSettings({ ...settings, ...patch });
  const change = (patch: Partial<Settings>) => void save(patch).catch(onError);
  const saveProxy = () => {
    if (proxy.trim() === settings.proxyUrl) return;
    setProxyError("");
    void save({ proxyUrl: proxy.trim() }).catch(error => setProxyError(errorText(error)));
  };
  return <div className="page settings"><div>
    <section><h2>保存与下载</h2><div className="group">
      <div><span className="name">保存位置<small title={settings.downloadDir}>{settings.downloadDir || "未设置"}</small><small>按 平台 / 频道或作者 分文件夹，已有文件不会移动</small></span>
        <button className="button" onClick={() => void api.openFolder().catch(onError)}>打开</button>
        <button className="button" onClick={() => void api.pickFolder().then(async folder => { if (folder) await save({ downloadDir: folder }); }).catch(onError)}>更改</button></div>
      <div><span className="name">同时下载</span><Segments label="同时下载" value={settings.concurrency} options={[1, 2, 3, 4].map(count => [count, count] as const)} onChange={concurrency => change({ concurrency })}/></div>
      <label className="wrap"><span className="name">Telegram 代理{account.connected && <small>断开 Telegram 后才能修改</small>}</span><input aria-label="Telegram 代理" value={proxy} disabled={account.connected} placeholder="不使用，例如 socks5://127.0.0.1:1080" onChange={event => setProxy(event.target.value)} onBlur={saveProxy} onKeyDown={event => { if (event.key === "Enter") saveProxy(); }}/>
        {proxyError && <span className="inline-error" role="alert">{proxyError}</span>}</label>
    </div></section>
    <section><h2>账号</h2><div className="group">
      <TelegramCard account={account} onLogin={onLogin} onError={onError}/><BilibiliCard/><DouyinCard onConnectionChange={onDouyin}/><XiaohongshuCard/>
    </div></section>
    <section><h2>自动处理</h2><div className="group">
      {automatic.map(([key, name, note]) => <label key={key}><span className="name">{name}<small>{note}</small></span><input type="checkbox" role="switch" checked={settings[key]} onChange={event => change({ [key]: event.target.checked })}/></label>)}
    </div></section>
    <section><h2>外观与诊断</h2><div className="group">
      <div><span className="name">外观</span><Segments label="外观" value={theme} options={[["system", "跟随系统"], ["light", "浅色"], ["dark", "深色"]] as const} onChange={onTheme}/></div>
      <div><span className="name">日志</span><button className="button" onClick={() => void api.openLogs().catch(onError)}>打开日志文件夹</button></div>
      <div><span className="name">关于拾帧</span><button className="button" onClick={() => setAbout(true)}>查看说明</button></div>
    </div></section>
    {about && <AboutModal onClose={() => setAbout(false)}/>}
  </div></div>;
}
