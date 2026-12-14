import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { errorText, isMissingCommand } from './ipc/errors';
import { invoke } from './ipc/transport';
import type { RunningApp } from './ipc/types';
import { buildBlacklistView, type BlacklistItem } from './lib/blacklist';
import { every } from './lib/timers';

export interface BlacklistPickerProps {
  blacklist: readonly string[];
  disabled: boolean;
  onToggle: (id: string, checked: boolean) => void;
  pollIntervalMs?: number;
}

const UNSUPPORTED_TEXT = '当前版本的桌面引擎不支持读取运行中程序列表。';

export default function BlacklistPicker({
  blacklist,
  disabled,
  onToggle,
  pollIntervalMs = 2000,
}: BlacklistPickerProps) {
  const [runningApps, setRunningApps] = useState<RunningApp[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [unsupported, setUnsupported] = useState(false);
  const [error, setError] = useState('');

  const mountedRef = useRef(true);
  const inFlightRef = useRef(false);
  const unsupportedRef = useRef(false);

  const refresh = useCallback(async () => {
    if (inFlightRef.current || unsupportedRef.current) return;
    inFlightRef.current = true;
    try {
      const apps = await invoke<RunningApp[]>('list_running_apps');
      if (!mountedRef.current) return;
      setRunningApps(Array.isArray(apps) ? apps : []);
      setError('');
      setLoaded(true);
    } catch (err) {
      if (!mountedRef.current) return;
      if (isMissingCommand(err)) {
        unsupportedRef.current = true;
        setUnsupported(true);
        setError('');
      } else {
        setError(errorText(err) ?? '无法获取运行中程序');
      }
      setLoaded(true);
    } finally {
      inFlightRef.current = false;
    }
  }, []);

  const refreshRef = useRef(refresh);
  useEffect(() => {
    refreshRef.current = refresh;
  });

  useEffect(() => {
    mountedRef.current = true;
    if (unsupported) {
      return () => {
        mountedRef.current = false;
      };
    }

    void refreshRef.current();

    const stopTimer =
      pollIntervalMs > 0
        ? every(pollIntervalMs, () => {
            void refreshRef.current();
          })
        : null;

    const onFocus = () => {
      void refreshRef.current();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'visible') void refreshRef.current();
    };

    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onVisibilityChange);

    return () => {
      mountedRef.current = false;
      stopTimer?.();
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onVisibilityChange);
    };
  }, [pollIntervalMs, unsupported]);

  const view = useMemo(
    () => buildBlacklistView(blacklist, runningApps),
    [blacklist, runningApps],
  );

  const renderItem = (item: BlacklistItem) => (
    <label key={item.id.toLowerCase()} className="blacklist-picker-item">
      <input
        type="checkbox"
        checked={item.checked}
        disabled={disabled}
        onChange={(e) => onToggle(item.id, e.target.checked)}
      />
      <span className="blacklist-picker-name">{item.name}</span>
      {item.name !== item.id && <span className="blacklist-picker-id">{item.id}</span>}
      <span className={`blacklist-picker-tag ${item.running ? 'running' : 'stopped'}`}>
        {item.running ? '运行中' : '未运行'}
      </span>
    </label>
  );

  return (
    <div className="blacklist-picker">
      <div className="blacklist-picker-head">
        <span>从运行中程序选择</span>
        <button
          type="button"
          className="blacklist-picker-refresh"
          disabled={unsupported}
          onClick={() => void refresh()}
        >
          刷新
        </button>
      </div>
      {unsupported ? (
        <p className="muted blacklist-picker-note">{UNSUPPORTED_TEXT}</p>
      ) : (
        <>
          {error && (
            <p className="blacklist-picker-error" role="alert">
              {error}
            </p>
          )}
          {view.checked.length === 0 && view.unchecked.length === 0 ? (
            <p className="muted blacklist-picker-note">
              {!loaded ? '正在读取运行中程序…' : '暂无运行中的程序'}
            </p>
          ) : (
            <div className="blacklist-picker-list">
              {view.checked.map(renderItem)}
              {view.unchecked.map(renderItem)}
            </div>
          )}
        </>
      )}
    </div>
  );
}
