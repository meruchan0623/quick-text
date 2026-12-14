// The update toast window (src-tauri/src/update_toast.rs): a downloaded update is ready.
import { createRoot } from 'react-dom/client';
import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { applyTheme, currentTheme } from '../theme';
import '../style.css';
import './toast.css';

applyTheme(currentTheme());
if (!navigator.userAgent.includes('Windows'))
  document.documentElement.classList.add('toast-opaque');
window.addEventListener('storage', () => applyTheme(currentTheme()));

const version = new URLSearchParams(location.search).get('v') ?? '';

function Toast() {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const dismiss = () => void invoke('dismiss_update_toast');
  const install = () => {
    setBusy(true);
    setFailed(false);
    invoke('install_update').catch(() => {
      setBusy(false);
      setFailed(true);
    });
  };
  return (
    <div className="toast">
      <button className="toast-close" aria-label="关闭" onClick={dismiss}>
        ×
      </button>
      <div className="toast-head">
        <span className="toast-dot" />
        <span className="toast-title">新版本已就绪</span>
      </div>
      <p className="toast-text">
        {failed ? '安装没有完成，请稍后再试' : `Quicktext ${version} 已下载，重启即可完成更新`}
      </p>
      <div className="toast-actions">
        <button className="toast-btn ghost" onClick={dismiss} disabled={busy}>
          稍后
        </button>
        <button className="toast-btn primary" onClick={install} disabled={busy}>
          {busy ? '正在更新…' : '重启更新'}
        </button>
      </div>
    </div>
  );
}

const host = document.getElementById('toast-root');
if (!host) throw new Error('update.html is missing #toast-root');
createRoot(host).render(<Toast />);
