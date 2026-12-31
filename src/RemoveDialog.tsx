import { useState } from "react";
import { errorText } from "./media";
import { Modal } from "./Modal";
import type { DownloadTask } from "./types";

export function RemoveDialog({ tasks, onClose, onRemove }: { tasks: DownloadTask[]; onClose: () => void; onRemove: (deleteFiles: boolean) => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const files = tasks.filter(task => task.status === "completed" && !task.discovery).length;
  const remove = async (deleteFiles: boolean) => {
    setBusy(true); setError("");
    try { await onRemove(deleteFiles); }
    catch (reason) { setError(errorText(reason)); setBusy(false); }
  };
  return <Modal title={`移除 ${tasks.length} 项？`} className="remove-modal" onClose={onClose} busy={busy}>
    <p className="muted">{files ? `其中 ${files} 个文件已下载。只移除记录会保留这些文件；删除后无法在拾帧中恢复。` : "未下完的部分会一并删除。"}</p>
    {error && <p className="inline-error" role="alert">{error}</p>}
    <div className="modal-actions"><button className="button quiet" disabled={busy} onClick={onClose}>取消</button>
      {files ? <><button className="button" disabled={busy} onClick={() => void remove(false)}>只移除记录</button><button className="button danger" disabled={busy} onClick={() => void remove(true)}>删除文件</button></>
        : <button className="button danger" disabled={busy} onClick={() => void remove(false)}>移除</button>}</div>
  </Modal>;
}
