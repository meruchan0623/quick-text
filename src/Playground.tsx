// Playground: a safe typing box inside the app. Typing an abbreviation here shows what it would
// expand to (and the candidate hint), without sending anything to other programs. Shared by the
// main window and the first-run tutorial as a compact popover under the Playground header button.
import { useEffect, useMemo, useState, type RefObject } from 'react';
import { isTerminatorSupported } from './lib/terminators';

export interface PlaygroundEntry {
  id: string;
  abbreviation: string;
  ignoreCase: boolean;
  triggerMode: 'terminator' | 'immediate';
  description: string;
  previewText: string;
  sourceLabel: '我的指令' | '团队映射' | '团队话术';
}

export interface PlaygroundProps {
  /** In priority order: team phrases first, then 我的指令. */
  entries: readonly PlaygroundEntry[];
  platform?: string | undefined;
  /** Shown as a note when the listener is off; the box still works for trying things out. */
  paused?: boolean;
  anchorRef?: RefObject<HTMLElement | null>;
  onClose?: () => void;
  onExpand?: (entry: PlaygroundEntry) => void;
  inputTutorialRole?: 'primary' | 'related' | undefined;
  hintTutorialRole?: 'primary' | 'related' | undefined;
}

const KEY_CHARS: Record<string, string> = { space: ' ', semicolon: ';', tab: '\t', enter: '\n' };
const lower = (e: PlaygroundEntry, s: string) => (e.ignoreCase ? s.toLowerCase() : s);

function lastToken(text: string): string {
  return text.split(/\s+/).pop() ?? '';
}

export default function Playground({
  entries,
  platform,
  paused = false,
  anchorRef,
  onClose,
  onExpand,
  inputTutorialRole,
  hintTutorialRole,
}: PlaygroundProps) {
  const [text, setText] = useState('');
  const [result, setResult] = useState('输入缩写后按触发键，这里会显示展开结果。');
  const windows = platform === 'windows';
  const keyNames = ['space', 'semicolon', 'tab', 'enter'].filter((k) =>
    isTerminatorSupported(k, platform),
  );
  const keyLabel = windows ? '空格 / 分号' : '空格 / Tab / 回车 / 分号';

  useEffect(() => {
    if (!anchorRef || !onClose) return;
    const closeIfOutside = (event: Event) => {
      const anchor = anchorRef.current;
      if (!anchor) return;
      const path = typeof event.composedPath === 'function' ? event.composedPath() : [];
      if (path.includes(anchor)) return;
      if (event.target instanceof Node && anchor.contains(event.target)) return;
      onClose();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    document.addEventListener('pointerdown', closeIfOutside);
    document.addEventListener('click', closeIfOutside);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', closeIfOutside);
      document.removeEventListener('click', closeIfOutside);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [anchorRef, onClose]);

  const find = (abbr: string, key: string | null): PlaygroundEntry | undefined =>
    entries.find(
      (e) =>
        lower(e, e.abbreviation) === lower(e, abbr) &&
        (key === null ? e.triggerMode === 'immediate' : e.triggerMode === 'terminator'),
    );

  const expand = (entry: PlaygroundEntry) => {
    setResult(`已展开「${entry.abbreviation}」→ ${entry.previewText}（来自${entry.sourceLabel}）`);
    onExpand?.(entry);
  };

  const handleChange = (raw: string) => {
    setText(raw);
    if (raw === '') {
      setResult('输入缩写后按触发键，这里会显示展开结果。');
      return;
    }
    const lastChar = raw.slice(-1);
    const key = keyNames.find((k) => KEY_CHARS[k] === lastChar);
    if (key) {
      const token = lastToken(raw.slice(0, -1));
      if (token === '') return;
      const hit = find(token, key);
      if (hit) expand(hit);
      else setResult(`没有叫「${token}」的缩写，可以点下面的例子试试。`);
      return;
    }
    const token = lastToken(raw);
    const instant = token === '' ? undefined : find(token, null);
    if (instant) expand(instant);
  };

  const hints = useMemo(() => {
    const token = lastToken(text);
    if (Array.from(token).length < 2) return [];
    return entries.filter((e) => lower(e, e.abbreviation).startsWith(lower(e, token))).slice(0, 8);
  }, [entries, text]);

  const samples = entries.slice(0, 6);

  return (
    <div className="playground-popover" role="region" aria-label="Playground">
      <div className="playground-popover-head">
        <strong>Playground</strong>
        {paused && <span className="revision">监听已暂停，仍可练习</span>}
        <button
          type="button"
          className="playground-clear"
          onClick={() => {
            setText('');
            setResult('输入缩写后按触发键，这里会显示展开结果。');
          }}
        >
          清空
        </button>
      </div>
      <div className="playground-section" data-tutorial-role={inputTutorialRole}>
        <div className="playground-head">
          <strong>打字测试框</strong>
          <small>{keyLabel} 触发</small>
        </div>
        <input
          type="text"
          className="playground-input"
          data-tutorial-playground="true"
          aria-label="Playground 测试输入框"
          placeholder="输入缩写，再按空格试试…"
          value={text}
          onChange={(e) => handleChange(e.target.value)}
          onKeyDown={(e) => {
            if (windows || (e.key !== 'Tab' && e.key !== 'Enter')) return;
            const token = lastToken(text);
            const hit = token === '' ? undefined : find(token, e.key.toLowerCase());
            if (!hit) return;
            e.preventDefault();
            expand(hit);
          }}
        />
        <div className="tutorial-playground-result playground-result">{result}</div>
        {samples.length > 0 && (
          <div className="playground-chips">
            <small className="muted">点一个试试：</small>
            {samples.map((s) => (
              <button key={s.id} type="button" onClick={() => setText(s.abbreviation)}>
                {s.abbreviation}
              </button>
            ))}
          </div>
        )}
      </div>
      <div
        className="playground-section tutorial-hint-preview"
        data-tutorial-role={hintTutorialRole}
      >
        <div className="playground-head">
          <strong>候选提示</strong>
          <small>输入满 2 个字就会出现</small>
        </div>
        <div className="playground-hints">
          {hints.length === 0 ? (
            <p className="muted">输入 2 个字以上，这里会列出可能想用的缩写。</p>
          ) : (
            hints.map((h) => (
              <button
                key={h.id}
                type="button"
                className="tutorial-hint-item"
                onClick={() => setText(h.abbreviation)}
              >
                <span>
                  <strong>{h.abbreviation}</strong> <small className="muted">{h.sourceLabel}</small>
                </span>
                <span className="muted">{h.description}</span>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
