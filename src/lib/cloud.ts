// Team phrases (docs/cloud-phrases.md): display rules for the read-only phrase table synced from the
// phrase server, as pure functions. The components are in ../CloudPhrases.tsx.
import type {
  CloudError,
  CloudMapping,
  CloudMappingEntry,
  CloudRuleEntry,
  CloudState,
} from '../ipc/types';
import { actionLabel, keys as VALID_TERMINATOR_KEYS, newRule, type Rule } from '../model';
import {
  completeRules,
  groupKey,
  isReadableRule,
  summarizeAction,
  type ReadableRule,
} from './rules';
import { isImageAsset, isRecord } from './ruleShape';

/** The engine's rule id of a team phrase is its table id with this prefix (§4). */
export const CLOUD_PREFIX = 'cloud:';
export const CLOUD_MAX_TRIGGER_CHARS = 64;
export const CLOUD_MAX_BODY_CHARS = 20_000;

/** The 自动同步间隔 choices (§2), in minutes; 0 is manual only. */
export const AUTO_SYNC_MINUTES: readonly number[] = [0, 2, 15, 30, 60, 120, 240];
export const DEFAULT_AUTO_SYNC_MINUTES = 2;

export const autoSyncLabel = (minutes: number): string =>
  minutes === 0
    ? '仅手动同步'
    : minutes >= 60 && minutes % 60 === 0
      ? `每 ${minutes / 60} 小时`
      : `每 ${minutes} 分钟`;

/** 状态 column, one per CloudRuleStatus (§4); a newer status reads 「其他（…）」. */
export const cloudStatusNames: Readonly<Record<string, string>> = {
  active: '生效',
  mapped: '已映射',
  disabled_remote: '云端已停用',
  disabled_local: '本机停用',
  invalid: '无法使用',
};

/** CSS class of a status tag: the status itself, `other` for one newer than this frontend. */
export const cloudStatusClass = (status: string): string =>
  Object.hasOwn(cloudStatusNames, status) ? status : 'other';

/** One sentence per sync error code (§3). */
export const cloudErrorNames: Readonly<Record<string, string>> = {
  not_configured:
    '团队话术同步还没有设置完整：请在「设置」中开启订阅，并填写服务器地址和同步密钥。',
  invalid_url:
    '服务器地址无效：只支持 https:// 开头的地址（本机调试可用 http://localhost）。请在「设置」中修改。',
  unauthorized: '同步密钥无效或已被停用，请向管理员获取新的密钥后在「设置」中替换。',
  network: '连不上服务器，请检查网络连接和服务器地址。',
  timeout: '服务器 15 秒内没有响应，请稍后再试。',
  http_status: '服务器返回了错误，请稍后再试；一直失败时请联系管理员。',
  too_large: '团队话术表超过 2 MiB，已拒绝下载，请联系管理员精简。',
  too_many_rules: '团队话术表超过 2000 条上限，未更新，请联系管理员精简。',
  invalid_format: '下载到的内容不是团队话术表，请检查服务器地址是否填错。',
  schema_newer: '团队话术表使用了更新的格式，需要升级 Quicktext 后才能同步。',
  io: '无法读写本机的团队话术缓存文件，请检查数据目录的权限和剩余空间。',
  asset_download: '有图片没能下载，用到它的话术暂时无法使用，将在下次同步时重试。',
};

/** The table itself did update: only the phrases of the pictures that failed are out (§5). */
export const ASSET_DOWNLOAD_ERROR = 'asset_download';

/** Codes fixed in 「团队话术同步」 settings: the error offers a way there. */
export const SETTINGS_ERRORS: readonly string[] = ['not_configured', 'invalid_url', 'unauthorized'];

/**
 * Codes whose backend message is a more precise sentence than ours (the HTTP status and
 * what to check, which cache file failed): it is shown instead of ours.
 */
const DETAILED_ERRORS = new Set(['http_status', 'network', 'io']);

/** The Chinese sentence of a sync error; an unknown code is named, with the backend's message. */
export function cloudErrorText(error: CloudError): string {
  const known = Object.hasOwn(cloudErrorNames, error.code)
    ? cloudErrorNames[error.code]
    : undefined;
  if (known === undefined)
    return `同步失败（错误代码 ${error.code}）${error.message ? `：${error.message}` : '。'}`;
  if (!DETAILED_ERRORS.has(error.code) || !error.message) return known;
  return /[。！？]$/.test(error.message) ? error.message : `${error.message}。`;
}

const pad = (n: number) => String(n).padStart(2, '0');

/**
 * When a sync happened, for 「上次同步 …」: 「今天 16:30」, 「10月27日 16:30」 or, in another year,
 * 「2025年10月27日 16:30」, in local time; null for no time or one that does not parse.
 */
export function syncTime(iso: string | null, now: number = Date.now()): string | null {
  if (iso === null) return null;
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return null;
  const today = new Date(now);
  const time = `${pad(at.getHours())}:${pad(at.getMinutes())}`;
  if (at.toDateString() === today.toDateString()) return `今天 ${time}`;
  const day = `${at.getMonth() + 1}月${at.getDate()}日`;
  return at.getFullYear() === today.getFullYear()
    ? `${day} ${time}`
    : `${at.getFullYear()}年${day} ${time}`;
}

export interface CloudRow {
  entry: CloudRuleEntry;
  /** The rule with its serde defaults filled in; null when this UI cannot read it. */
  rule: ReadableRule | null;
}

/** The table's entries in download order, each with its rule read as the list reads 我的指令. */
export function cloudRows(state: CloudState | null): CloudRow[] {
  const entries = state?.rules ?? [];
  const rules = completeRules(entries.map((e) => e.rule));
  return entries.map((entry, i) => {
    const rule = rules[i];
    return { entry, rule: isReadableRule(rule) ? rule : null };
  });
}

/** 缩写 of a team phrase, else its id. */
const phraseName = (row: CloudRow): string => row.rule?.match.value || row.entry.id;

/** The 我的指令 rule ids an active team phrase takes the place of (`overrides`, §4). */
export function overriddenIds(entry: CloudRow['entry']): string[] {
  if (entry.status !== 'active' || !Array.isArray(entry.overrides)) return [];
  return entry.overrides.filter((id): id is string => typeof id === 'string');
}

/**
 * 我的指令 rules that an active team phrase or active mapping takes the place of, by personal rule
 * id: the names of the phrases that cover each one, for 「被团队话术覆盖」.
 */
export function overridingPhrases(state: CloudState | null): Map<string, string[]> {
  const result = new Map<string, string[]>();
  for (const row of cloudRows(state)) {
    for (const id of overriddenIds(row.entry))
      result.set(id, [...(result.get(id) ?? []), phraseName(row)]);
  }
  for (const m of state?.mappings ?? []) {
    if (m.status !== 'active' || !Array.isArray(m.overrides)) continue;
    const name = m.mapping.match_value || m.mapping.cloud_id;
    for (const id of m.overrides) {
      if (typeof id === 'string') result.set(id, [...(result.get(id) ?? []), name]);
    }
  }
  return result;
}

/**
 * The name of an engine rule id `cloud:<id>` in the history: 「缩写（团队映射：说明）」 or
 * 「缩写（团队话术：说明）」. Null for any other id, and for a phrase no longer found.
 */
export function cloudRuleName(id: string, state: CloudState | null): string | null {
  if (!id.startsWith(CLOUD_PREFIX)) return null;
  const raw = id.slice(CLOUD_PREFIX.length);
  const mapping = (state?.mappings ?? []).find((m) => m.mapping.cloud_id === raw);
  if (mapping) {
    const abbr = mapping.mapping.match_value || raw;
    const desc = mapping.mapping.description;
    return `${abbr}（团队映射${desc ? `：${desc}` : ''}）`;
  }
  const row = cloudRows(state).find((r) => r.entry.id === raw);
  if (!row) return null;
  const description = row.rule?.description;
  return `${phraseName(row)}（团队话术${description ? `：${description}` : ''}）`;
}

/** 触发方式 of the detail view. */
export function triggerText(rule: ReadableRule): string {
  const how =
    rule.trigger_mode === 'immediate' ? '缩写输入完成后立即执行' : '输入缩写后，再按触发键执行';
  const notes = [
    rule.match.kind === 'regex' ? '按正则表达式匹配' : null,
    rule.ignore_case ? '英文不区分大小写' : null,
  ].filter((note) => note !== null);
  return notes.length > 0 ? `${how}（${notes.join('，')}）` : how;
}

const str = (value: unknown): string => (typeof value === 'string' ? value : '');

/** 正文 of the detail view: the whole text a text action outputs, else the list's summary. */
export function actionBody(action: unknown): string {
  const a = isRecord(action) ? action : {};
  if (a.type === 'text' || a.type === 'send_keys') {
    const source = isRecord(a.source) ? a.source : {};
    if (source.type === 'file') return `读取文件：${str(source.path) || '（未选择文件）'}`;
    return str(source.value) || '（空文本）';
  }
  if (a.type === 'html') return str(a.html) || str(a.plain_text) || '（空内容）';
  return summarizeAction(action) || '—';
}

// ---- 「映射到我的指令」 ----
// Mapping creates a 1:1 link by `cloud_id` without copying the action/body. All cloud-allowed
// action types (including disabled_remote / disabled_local phrases) may be mapped as long as they
// satisfy the same security & format admission checks as merge_cloud.

/** Placeholders the engine fills from this computer: the clipboard, the selection, a parameter. */
export const LOCAL_INPUT_PLACEHOLDERS: readonly string[] = ['{cliptext}', '{selection}', '{param:'];

const ALLOWED_CLOUD_ACTIONS = new Set([
  'text',
  'send_keys',
  'html',
  'hotkey',
  'image',
  'open',
  'steps',
  'replay',
]);

export type MapCheck = { mappable: true; reason: null } | { mappable: false; reason: string };

const refuseMap = (reason: string): MapCheck => ({ mappable: false, reason });

function checkCloudAction(action: ReadableRule['action']): string | null {
  const a: Record<string, unknown> = isRecord(action) ? action : {};
  const type = typeof a.type === 'string' ? a.type : '';
  if (!ALLOWED_CLOUD_ACTIONS.has(type)) {
    return `「${actionLabel(action)}」不通过团队话术同步运行，不能映射。`;
  }
  const texts: string[] = [];
  if (type === 'text' || type === 'send_keys') {
    const source = isRecord(a.source) ? a.source : {};
    if (source.type !== 'inline' || typeof source.value !== 'string') {
      return '团队话术只能使用自带的内容，不能读取本机文件或变量。';
    }
    if (
      type === 'send_keys' &&
      Array.isArray(a.syntax_variables) &&
      a.syntax_variables.length > 0
    ) {
      return '团队话术只能使用自带的内容，不能读取本机文件或变量。';
    }
    texts.push(source.value);
  } else if (type === 'html') {
    texts.push(str(a.html), str(a.plain_text));
  } else if (type === 'image') {
    if (!isImageAsset(a.asset)) return '图片资源名无效。';
  } else if (type === 'steps' || type === 'replay') {
    const plan = isRecord(a.plan) ? a.plan : {};
    const steps = Array.isArray(plan.steps) ? plan.steps : [];
    for (const step of steps) {
      const op = isRecord(step) && isRecord(step.operation) ? step.operation : {};
      const opType = typeof op.type === 'string' ? op.type : '';
      if (opType === 'common' || opType === 'reusable') {
        return '步骤中含不通过团队话术同步运行的操作，不能映射。';
      }
      if (opType === 'paste_files' || opType === 'paste_image') {
        return '团队话术只能使用自带的内容，不能粘贴本机文件或剪贴板图片。';
      }
      if (opType === 'text') texts.push(str(op.text));
      else if (opType === 'html') texts.push(str(op.html), str(op.plain_text));
    }
  }
  if (texts.some((t) => Array.from(t).length > CLOUD_MAX_BODY_CHARS)) {
    return `正文超过 ${CLOUD_MAX_BODY_CHARS} 个字符。`;
  }
  if (texts.some((t) => LOCAL_INPUT_PLACEHOLDERS.some((p) => t.includes(p)))) {
    return '正文含 {cliptext}、{selection} 或 {param:…}，团队话术只输出固定文字。';
  }
  return null;
}

/** Whether a team phrase can be mapped into 我的指令, or why not. */
export function canMapPhrase(row: CloudRow): MapCheck {
  const { entry, rule } = row;
  if (rule === null) return refuseMap('当前版本无法读取这条团队话术，不能映射。');
  if (entry.status === 'invalid')
    return refuseMap(entry.problem || '这条团队话术无法使用，不能映射。');
  if (entry.map_problem) return refuseMap(entry.map_problem);
  if (rule.match.kind !== 'literal') return refuseMap('团队话术只支持普通缩写，不支持正则。');
  if (rule.match.value === '') return refuseMap('这条团队话术没有缩写，不能映射。');
  if (Array.from(rule.match.value).length > CLOUD_MAX_TRIGGER_CHARS) {
    return refuseMap(`缩写超过 ${CLOUD_MAX_TRIGGER_CHARS} 个字符。`);
  }
  if (
    rule.terminator !== null &&
    (rule.terminator.keys.length === 0 || rule.terminator.keys.some((k) => k === ''))
  ) {
    return refuseMap('结束键设置无效。');
  }
  const actionProblem = checkCloudAction(rule.action);
  if (actionProblem !== null) return refuseMap(actionProblem);
  return { mappable: true, reason: null };
}

export interface MappingPlan {
  toMap: CloudRow[];
  alreadyMapped: CloudRow[];
  ineligible: Array<{ row: CloudRow; reason: string }>;
}

/**
 * Classifies selected team phrases into new mappings, already-mapped (idempotent skip), and
 * ineligible rows (with Chinese reasons), deduplicated by `entry.id`.
 */
export function planCloudMapping(
  rows: readonly CloudRow[],
  mappedIds?: ReadonlySet<string>,
): MappingPlan {
  const seen = new Set<string>();
  const toMap: CloudRow[] = [];
  const alreadyMapped: CloudRow[] = [];
  const ineligible: Array<{ row: CloudRow; reason: string }> = [];
  for (const row of rows) {
    const id = row.entry.id;
    if (seen.has(id)) continue;
    seen.add(id);
    const isMapped =
      row.entry.mapped === true || row.entry.status === 'mapped' || mappedIds?.has(id);
    if (isMapped) {
      alreadyMapped.push(row);
      continue;
    }
    const check = canMapPhrase(row);
    if (check.mappable) {
      toMap.push(row);
    } else {
      ineligible.push({ row, reason: check.reason });
    }
  }
  return { toMap, alreadyMapped, ineligible };
}

export interface CloudMappingRow {
  entry: CloudMappingEntry;
  sourceRule: ReadableRule | null;
}

/** Mapped phrases from `CloudState.mappings`, each paired with its parsed `source_rule` (if any). */
export function cloudMappings(state: CloudState | null): CloudMappingRow[] {
  const entries = state?.mappings ?? [];
  const parsed = completeRules(entries.map((e) => e.source_rule ?? null));
  return entries.map((entry, i) => {
    const rule = entry.source_rule ? parsed[i] : null;
    return { entry, sourceRule: isReadableRule(rule) ? rule : null };
  });
}

/** Search text for a mapped entry in 我的指令. */
export function mappingSearchText(row: CloudMappingRow): string {
  const { mapping } = row.entry;
  const summary = row.sourceRule ? summarizeAction(row.sourceRule.action) : '';
  return `${mapping.match_value} ${mapping.description} ${groupKey(mapping.group)} ${summary}`;
}

/** Client-side pre-flight validation of a `CloudMapping` edit form. */
export function validateMappingDraft(
  mapping: CloudMapping,
): Array<{ path: string; message: string }> {
  const errors: Array<{ path: string; message: string }> = [];
  if (mapping.match_value === '') {
    errors.push({ path: 'mapping.match_value', message: '缩写词不能为空' });
  } else if (Array.from(mapping.match_value).length > CLOUD_MAX_TRIGGER_CHARS) {
    errors.push({
      path: 'mapping.match_value',
      message: `缩写词超过 ${CLOUD_MAX_TRIGGER_CHARS} 个字符`,
    });
  }
  if (
    mapping.terminator !== null &&
    (mapping.terminator.keys.length === 0 || mapping.terminator.keys.some((k) => k === ''))
  ) {
    errors.push({
      path: 'mapping.terminator',
      message: '自定义触发键不能为空，请至少选择 1 个触发键或改用默认触发键',
    });
  }
  return errors;
}

// ---- 「复制到我的指令」 ----

export type PhraseCopyCheck = { rule: Rule; reason: null } | { rule: null; reason: string };

const refuseCopy = (reason: string): PhraseCopyCheck => ({ rule: null, reason });
const VALID_TERMINATOR_KEY_SET = new Set<string>(VALID_TERMINATOR_KEYS);

function checkCopyText(value: string): string | null {
  if (Array.from(value).length > CLOUD_MAX_BODY_CHARS) {
    return `正文超过 ${CLOUD_MAX_BODY_CHARS} 个字符。`;
  }
  if (LOCAL_INPUT_PLACEHOLDERS.some((p) => value.includes(p))) {
    return '正文含 {cliptext}、{selection} 或 {param:…}，不能复制为固定话术。';
  }
  return null;
}

function rebuildCopyAction(action: ReadableRule['action']): Record<string, unknown> | string {
  const a: Record<string, unknown> = isRecord(action) ? action : {};
  const type = typeof a.type === 'string' ? a.type : '';
  if (type === 'text') {
    const method = a.method === 'paste' || a.method === 'keys' ? a.method : null;
    const source = isRecord(a.source) ? a.source : {};
    if (method === null || source.type !== 'inline' || typeof source.value !== 'string') {
      return '这条团队话术只能使用自带文本，不能读取本机文件或变量。';
    }
    const problem = checkCopyText(source.value);
    if (problem !== null) return problem;
    return { type: 'text', method, source: { type: 'inline', value: source.value } };
  }
  if (type === 'image') {
    if (!isImageAsset(a.asset)) return '图片资源名无效。';
    return { type: 'image', asset: a.asset, name: str(a.name) };
  }
  if (type === 'html') {
    if (typeof a.html !== 'string' || typeof a.plain_text !== 'string') {
      return '这条带格式话术内容不完整，不能复制。';
    }
    const htmlProblem = checkCopyText(a.html) ?? checkCopyText(a.plain_text);
    if (htmlProblem !== null) return htmlProblem;
    return { type: 'html', html: a.html, plain_text: a.plain_text };
  }
  if (type === 'send_keys') {
    const source = isRecord(a.source) ? a.source : {};
    if (source.type !== 'inline' || typeof source.value !== 'string') {
      return '这条按键组合话术只能使用自带内容，不能读取本机文件。';
    }
    if (Array.isArray(a.syntax_variables) && a.syntax_variables.length > 0) {
      return '含语法变量的按键组合暂不支持复制为本地副本，请使用「映射」。';
    }
    const problem = checkCopyText(source.value);
    if (problem !== null) return problem;
    return {
      type: 'send_keys',
      source: { type: 'inline', value: source.value },
      syntax_variables: [],
    };
  }
  return `「${actionLabel(action)}」不支持复制为本地副本，请使用「映射」。`;
}

/**
 * Validates and rebuilds a team phrase as a standalone personal `Rule` copy (with a fresh UUID),
 * or returns a Chinese reason why it cannot be copied.
 */
export function phraseCopy(row: CloudRow, platform?: string): PhraseCopyCheck {
  const { entry, rule } = row;
  if (rule === null) return refuseCopy('当前版本无法读取这条团队话术，不能复制。');
  if (entry.status === 'invalid') {
    return refuseCopy(entry.problem || '这条团队话术无法使用，不能复制。');
  }
  if (entry.map_problem) return refuseCopy(entry.map_problem);
  if (rule.match.kind !== 'literal') return refuseCopy('团队话术只支持普通缩写，不支持正则。');
  if (rule.match.value === '') return refuseCopy('这条团队话术没有缩写，不能复制。');
  if (Array.from(rule.match.value).length > CLOUD_MAX_TRIGGER_CHARS) {
    return refuseCopy(`缩写超过 ${CLOUD_MAX_TRIGGER_CHARS} 个字符。`);
  }
  const action = rebuildCopyAction(rule.action);
  if (typeof action === 'string') return refuseCopy(action);

  const terminatorKeys = [...new Set(rule.terminator?.keys ?? [])].filter((k) =>
    VALID_TERMINATOR_KEY_SET.has(k),
  );
  const base = newRule(platform);
  return {
    rule: {
      ...base,
      group: rule.group,
      description: rule.description,
      ignore_case: rule.ignore_case,
      match: { kind: 'literal', value: rule.match.value },
      trigger_mode: rule.trigger_mode,
      terminator:
        rule.trigger_mode === 'terminator' && rule.terminator && terminatorKeys.length > 0
          ? { keys: terminatorKeys, consume: rule.terminator.consume }
          : null,
      action,
    },
    reason: null,
  };
}

export interface CopyPlan {
  toCopy: Array<{ row: CloudRow; rule: Rule }>;
  ineligible: Array<{ row: CloudRow; reason: string }>;
}

/**
 * Classifies selected team phrases into copyable standalone rules and ineligible rows (with
 * Chinese reasons), deduplicated by `entry.id`.
 */
export function planCloudCopy(rows: readonly CloudRow[], platform?: string): CopyPlan {
  const seen = new Set<string>();
  const toCopy: Array<{ row: CloudRow; rule: Rule }> = [];
  const ineligible: Array<{ row: CloudRow; reason: string }> = [];
  for (const row of rows) {
    const id = row.entry.id;
    if (seen.has(id)) continue;
    seen.add(id);
    const check = phraseCopy(row, platform);
    if (check.rule !== null) {
      toCopy.push({ row, rule: check.rule });
    } else {
      ineligible.push({ row, reason: check.reason });
    }
  }
  return { toCopy, ineligible };
}
