import { useState } from 'react';
import { PhraseImage } from './CloudPhrases';
import { diagnosticText, errorText as describe, parseCommandError } from './ipc/errors';
import type { CloudMapping } from './ipc/types';
import { actionBody, validateMappingDraft, type CloudMappingRow } from './lib/cloud';
import { isImageAsset } from './lib/ruleShape';
import { actionLabel } from './model';
import { Modal } from './Modal';
import { EndKeys } from './TerminatorList';
import { WindowFrame } from './WindowFrame';

export default function MappingEditor({
  row,
  groups,
  defaultTerminators,
  platform,
  busy,
  confirmDiscard,
  onSave,
  onUnmap,
  onClose,
}: {
  row: CloudMappingRow;
  groups: string[];
  defaultTerminators: string[];
  platform: string | undefined;
  busy: boolean;
  confirmDiscard: () => Promise<boolean>;
  onSave: (mapping: CloudMapping) => Promise<void>;
  onUnmap: (cloudId: string) => Promise<void>;
  onClose: () => void;
}) {
  const [draft, setDraft] = useState<CloudMapping>(() => structuredClone(row.entry.mapping));
  const [errors, setErrors] = useState<Array<{ path: string; message: string }>>([]);
  const dirty = JSON.stringify(draft) !== JSON.stringify(row.entry.mapping);

  const tryClose = async () => {
    if (dirty && !(await confirmDiscard())) return;
    onClose();
  };

  const handleSave = async () => {
    const local = validateMappingDraft(draft);
    if (local.length > 0) {
      setErrors(local);
      return;
    }
    setErrors([]);
    try {
      await onSave(draft);
      onClose();
    } catch (e) {
      const parsed = parseCommandError(e);
      if (parsed.code === 'validation' && parsed.detail.diagnostics.length > 0) {
        setErrors(
          parsed.detail.diagnostics.map((d) => ({
            path: d.path,
            message: diagnosticText(d),
          })),
        );
        return;
      }
      setErrors([{ path: '', message: describe(e) ?? '保存映射失败' }]);
    }
  };

  const { entry, sourceRule } = row;

  return (
    <Modal title="编辑团队映射" className="overlay windowed" onClose={() => void tryClose()}>
      <WindowFrame
        className="editor"
        storageKey="quicker-text.editor-window"
        title="编辑团队映射"
        closeLabel="关闭编辑"
        onClose={() => void tryClose()}
      >
        <div className="edit-grid">
          <div className="trigger-panel">
            {errors.length > 0 && (
              <div className="field-errors" role="alert">
                <strong>需要修改的设置</strong>
                <ul>
                  {errors.map((err, i) => (
                    <li key={i}>{err.message}</li>
                  ))}
                </ul>
              </div>
            )}
            {(entry.status === 'source_unavailable' || entry.status === 'invalid') &&
              entry.problem && (
                <div className="alert error mapping-status-banner" role="status">
                  {entry.problem}
                </div>
              )}
            <h3>什么时候执行</h3>
            <label className="field">
              <span>缩写词</span>
              <input
                autoFocus
                placeholder="例如 /hello"
                value={draft.match_value}
                onChange={(e) => setDraft({ ...draft, match_value: e.target.value })}
              />
            </label>
            <div className="inline">
              <label>
                <input
                  type="checkbox"
                  checked={draft.enabled}
                  onChange={(e) => setDraft({ ...draft, enabled: e.target.checked })}
                />
                启用
              </label>
              <label>
                <input
                  type="checkbox"
                  checked={draft.ignore_case}
                  onChange={(e) => setDraft({ ...draft, ignore_case: e.target.checked })}
                />
                不区分大小写
              </label>
            </div>
            <label className="field">
              <span>说明</span>
              <input
                value={draft.description}
                onChange={(e) => setDraft({ ...draft, description: e.target.value })}
              />
            </label>
            <label className="field">
              <span>分组</span>
              <input
                list="mapping-groups"
                value={draft.group}
                onChange={(e) => setDraft({ ...draft, group: e.target.value })}
              />
              <datalist id="mapping-groups">
                {groups
                  .filter((g) => g !== '全部')
                  .map((g) => (
                    <option key={g}>{g}</option>
                  ))}
              </datalist>
            </label>
            <label className="field">
              <span>什么时候执行</span>
              <select
                value={draft.trigger_mode}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    trigger_mode: e.target.value === 'immediate' ? 'immediate' : 'terminator',
                  })
                }
              >
                <option value="terminator">输入缩写后，再按空格、分号等指定键执行</option>
                <option value="immediate">缩写输入完成后立即执行</option>
              </select>
            </label>
            {draft.trigger_mode === 'terminator' && (
              <>
                <label>
                  <input
                    type="checkbox"
                    checked={!draft.terminator}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        terminator: e.target.checked
                          ? null
                          : { keys: defaultTerminators, consume: true },
                      })
                    }
                  />
                  默认触发键
                </label>
                <EndKeys
                  platform={platform}
                  value={draft.terminator?.keys ?? defaultTerminators}
                  onChange={(v) =>
                    setDraft({
                      ...draft,
                      terminator: {
                        keys: v,
                        consume: draft.terminator?.consume ?? true,
                      },
                    })
                  }
                />
                {draft.terminator && (
                  <label>
                    <input
                      type="checkbox"
                      checked={draft.terminator.consume}
                      onChange={(e) => {
                        const term = draft.terminator;
                        if (!term) return;
                        setDraft({
                          ...draft,
                          terminator: {
                            ...term,
                            consume: e.target.checked,
                          },
                        });
                      }}
                    />
                    执行时去掉刚按下的触发键（如空格）
                  </label>
                )}
              </>
            )}
          </div>
          <div className="action-panel">
            <h3>操作内容（来自团队话术，只读）</h3>
            <p className="muted mapping-readonly-note">
              操作内容随团队话术同步更新，不复制到本地；原缩写触发已由本映射接管。
            </p>
            {sourceRule ? (
              <div className="cloud-detail-body mapping-source-body">
                <dl>
                  <dt>来源编号</dt>
                  <dd>
                    <code>{draft.cloud_id}</code>
                  </dd>
                  <dt>原缩写词</dt>
                  <dd>
                    <strong className="abbr">{sourceRule.match.value || '—'}</strong>
                  </dd>
                  <dt>操作类型</dt>
                  <dd>{actionLabel(sourceRule.action)}</dd>
                </dl>
                <h3>正文</h3>
                <pre>{actionBody(sourceRule.action)}</pre>
                {sourceRule.action.type === 'image' && isImageAsset(sourceRule.action.asset) && (
                  <PhraseImage asset={sourceRule.action.asset} />
                )}
              </div>
            ) : (
              <div className="empty">
                <strong>来源失效</strong>
                <p>{entry.problem ?? '当前无法读取来源团队话术，暂停触发。'}</p>
              </div>
            )}
          </div>
        </div>
        <div className="modal-footer">
          <button
            className="danger"
            disabled={busy}
            onClick={() => {
              void onUnmap(draft.cloud_id);
            }}
          >
            取消映射
          </button>
          <button onClick={() => void tryClose()}>取消</button>
          <button disabled={busy} className="primary" onClick={() => void handleSave()}>
            保存
          </button>
        </div>
      </WindowFrame>
    </Modal>
  );
}
