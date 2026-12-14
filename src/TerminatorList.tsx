import { effectiveTerminators, unsupportedTerminators } from './lib/terminators';
import { keyNames, keys } from './model';

const platformNames: Record<string, string> = {
  windows: 'Windows',
  macos: 'macOS',
  linux: 'Linux',
};

/** 触发字符 column: supported keys, then the unsupported ones marked as such. */
export function TerminatorList({
  keys: list,
  platform,
}: {
  keys: string[];
  platform?: string | undefined;
}) {
  const usable = effectiveTerminators(list, platform);
  const unusable = list.filter((k) => !usable.includes(k));
  return (
    <>
      {usable.map((k) => keyNames[k] || k).join(' / ') || '—'}
      {unusable.length > 0 && (
        <small className="muted">
          {' '}
          {unusable.map((k) => keyNames[k] || k).join('、')} 暂不支持
        </small>
      )}
    </>
  );
}

/**
 * Terminator checkboxes. Keys the platform cannot use are grayed out with a note (S-12); one that
 * an old config already has stays checked and can still be unchecked.
 */
export function EndKeys({
  value,
  onChange,
  platform,
}: {
  value: string[];
  onChange: (v: string[]) => void;
  platform?: string | undefined;
}) {
  const keySet = new Set(value);
  const unsupported = unsupportedTerminators(platform);
  const stale = unsupported.some((k) => keySet.has(k));
  return (
    <div className="inline end-keys">
      {keys.map((k) => {
        const off = unsupported.includes(k);
        return (
          <label key={k} className={off ? 'unsupported' : undefined}>
            <input
              type="checkbox"
              checked={keySet.has(k)}
              disabled={off && !keySet.has(k)}
              onChange={(e) =>
                onChange(e.target.checked ? [...value, k] : value.filter((i) => i !== k))
              }
            />
            {keyNames[k]}
          </label>
        );
      })}
      {unsupported.length > 0 && (
        <small className="muted">
          {unsupported.map((k) => keyNames[k] ?? k).join('、')}：
          {platformNames[platform ?? ''] ?? platform} 上暂不支持
          {stale && '；已勾选的不会触发指令，可以取消勾选'}
        </small>
      )}
    </div>
  );
}
