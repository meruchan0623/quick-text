import { describe, expect, it } from 'vitest';
import type { CloudRuleEntry, CloudState } from '../ipc/types';
import {
  actionBody,
  AUTO_SYNC_MINUTES,
  autoSyncLabel,
  canMapPhrase,
  cloudErrorNames,
  cloudErrorText,
  cloudRows,
  cloudRuleName,
  cloudStatusClass,
  cloudStatusNames,
  overriddenIds,
  overridingPhrases,
  phraseCopy,
  planCloudCopy,
  planCloudMapping,
  syncTime,
  triggerText,
  validateMappingDraft,
} from './cloud';
import type { ReadableRule } from './rules';

const rule = (id: string, value: string, extra: Partial<ReadableRule> = {}): ReadableRule => ({
  id,
  enabled: true,
  group: '',
  description: '',
  ignore_case: false,
  match: { kind: 'literal', value },
  trigger_mode: 'terminator',
  terminator: null,
  ime_erasure: null,
  action: { type: 'text', method: 'paste', source: { type: 'inline', value: '正文' } },
  parameter: { type: 'default_match' },
  notification: { enabled: false, message: '' },
  ...extra,
});

function state(rules: CloudRuleEntry[]): CloudState {
  return {
    settings: { enabled: true, base_url: 'https://x', has_key: true, auto_sync_minutes: 30 },
    status: {
      syncing: false,
      last_attempt_at: null,
      last_success_at: null,
      last_error: null,
      revision: 3,
      updated_at: null,
      unreadable_count: 0,
    },
    rules,
  };
}

describe('labels', () => {
  it('names every status of §4 and tags a newer one as other', () => {
    expect(Object.keys(cloudStatusNames)).toEqual([
      'active',
      'mapped',
      'disabled_remote',
      'disabled_local',
      'invalid',
    ]);
    // A phrase that takes a personal rule's place is simply in effect: `shadowed` is gone.
    expect(cloudStatusClass('shadowed')).toBe('other');
    expect(cloudStatusClass('invalid')).toBe('invalid');
    expect(cloudStatusClass('paused_by_admin')).toBe('other');
    expect(cloudStatusClass('constructor')).toBe('other');
  });

  it('offers the §2 intervals in words', () => {
    expect(AUTO_SYNC_MINUTES.map(autoSyncLabel)).toEqual([
      '仅手动同步',
      '每 2 分钟',
      '每 15 分钟',
      '每 30 分钟',
      '每 1 小时',
      '每 2 小时',
      '每 4 小时',
    ]);
    expect(autoSyncLabel(90)).toBe('每 90 分钟');
  });
});

describe('cloudErrorText', () => {
  it('has a sentence for every §3 error code', () => {
    for (const code of [
      'not_configured',
      'invalid_url',
      'unauthorized',
      'network',
      'timeout',
      'http_status',
      'too_large',
      'too_many_rules',
      'invalid_format',
      'schema_newer',
      'io',
    ])
      expect(cloudErrorNames[code], code).toMatch(/[一-鿿]/);
    expect(cloudErrorText({ code: 'schema_newer', message: 'schema 2' })).toMatch(/升级/);
    expect(cloudErrorText({ code: 'unauthorized', message: 'HTTP 401' })).not.toMatch(/HTTP/);
  });

  it('uses the backend message where it tells more, and names an unknown code', () => {
    expect(
      cloudErrorText({
        code: 'http_status',
        message: '服务器上没有团队话术接口（HTTP 404），请检查服务器地址是否填对',
      }),
    ).toBe('服务器上没有团队话术接口（HTTP 404），请检查服务器地址是否填对。');
    expect(cloudErrorText({ code: 'io', message: '缓存无法写入。' })).toBe('缓存无法写入。');
    expect(cloudErrorText({ code: 'http_status', message: '' })).toBe(cloudErrorNames.http_status);
    expect(cloudErrorText({ code: 'asset_download', message: 'x' })).toBe(
      '有图片没能下载，用到它的话术暂时无法使用，将在下次同步时重试。',
    );
    expect(cloudErrorText({ code: 'rate_limited', message: 'slow down' })).toBe(
      '同步失败（错误代码 rate_limited）：slow down',
    );
    expect(cloudErrorText({ code: 'toString', message: '' })).toBe(
      '同步失败（错误代码 toString）。',
    );
  });
});

describe('syncTime', () => {
  const now = new Date(2026, 9, 28, 18, 0).getTime();
  it('says today, a date this year or a date with its year, in local time', () => {
    expect(syncTime(new Date(2026, 9, 28, 9, 5).toISOString(), now)).toBe('今天 09:05');
    expect(syncTime(new Date(2026, 9, 27, 23, 59).toISOString(), now)).toBe('10月27日 23:59');
    expect(syncTime(new Date(2025, 0, 2, 8, 0).toISOString(), now)).toBe('2025年1月2日 08:00');
  });

  it('is null without a time or for one that does not parse', () => {
    expect(syncTime(null, now)).toBeNull();
    expect(syncTime('yesterday', now)).toBeNull();
  });
});

describe('cloudRows', () => {
  it('reads each entry as the list reads 我的指令, defaults filled in', () => {
    const partial = { id: 'b', match: { kind: 'literal', value: 'tb' } };
    const rows = cloudRows(
      state([
        { id: 'a', rule: rule('a', 'ta'), status: 'active', disabled_local: false },
        { id: 'b', rule: partial, status: 'active', disabled_local: false },
        {
          id: 'c',
          rule: { id: 'c', action: { type: 'from_0_9' } },
          status: 'invalid',
          disabled_local: false,
        },
      ]),
    );
    expect(rows.map((r) => r.rule?.match.value ?? null)).toEqual(['ta', 'tb', null]);
    expect(rows[1]?.rule?.action).toEqual({ type: 'none' });
    expect(rows[1]?.rule?.trigger_mode).toBe('terminator');
    expect(cloudRows(null)).toEqual([]);
  });
});

describe('overridingPhrases and cloudRuleName', () => {
  const s = state([
    {
      id: 'a',
      rule: rule('a', 'ta', { description: '开场' }),
      status: 'active',
      disabled_local: false,
    },
    {
      id: 'b',
      rule: rule('b', 'tb'),
      status: 'active',
      disabled_local: false,
      overrides: ['mine-1'],
    },
    {
      id: 'c',
      rule: rule('c', 'tc'),
      status: 'active',
      disabled_local: false,
      overrides: ['mine-1', 'mine-2'],
    },
    // Only a phrase that is in effect takes anything's place.
    {
      id: 'd',
      rule: rule('d', 'td'),
      status: 'disabled_local',
      disabled_local: true,
      overrides: ['mine-3'],
    },
    { id: 'e', rule: rule('e', 'te'), status: 'active', disabled_local: false, overrides: [] },
  ]);

  it('lists the phrases that take the place of each personal rule', () => {
    expect([...overridingPhrases(s)]).toEqual([
      ['mine-1', ['tb', 'tc']],
      ['mine-2', ['tc']],
    ]);
    expect(overridingPhrases(null).size).toBe(0);
  });

  it('reads the replaced ids of an active phrase, and nothing malformed', () => {
    const entry = (extra: Partial<CloudRuleEntry>): CloudRuleEntry => ({
      id: 'x',
      rule: rule('x', 'tx'),
      status: 'active',
      disabled_local: false,
      ...extra,
    });
    expect(overriddenIds(entry({ overrides: ['a', 'b'] }))).toEqual(['a', 'b']);
    expect(overriddenIds(entry({}))).toEqual([]);
    expect(overriddenIds(entry({ status: 'invalid', overrides: ['a'] }))).toEqual([]);
    expect(overriddenIds(entry({ overrides: 'a' as unknown as string[] }))).toEqual([]);
    expect(overriddenIds(entry({ overrides: ['a', 3] as unknown as string[] }))).toEqual(['a']);
  });

  it('names a cloud: id from the table, and nothing else', () => {
    expect(cloudRuleName('cloud:a', s)).toBe('ta（团队话术：开场）');
    expect(cloudRuleName('cloud:b', s)).toBe('tb（团队话术）');
    expect(cloudRuleName('cloud:gone', s)).toBeNull();
    expect(cloudRuleName('a', s)).toBeNull();
    expect(cloudRuleName('cloud:a', null)).toBeNull();
  });
});

describe('detail texts', () => {
  it('describes the trigger with regex and case notes', () => {
    expect(triggerText(rule('a', 'x'))).toBe('输入缩写后，再按触发键执行');
    expect(
      triggerText(
        rule('a', 'x', {
          trigger_mode: 'immediate',
          ignore_case: true,
          match: { kind: 'regex', value: 'x+' },
        }),
      ),
    ).toBe('缩写输入完成后立即执行（按正则表达式匹配，英文不区分大小写）');
  });

  it('shows the whole text of a text action and the summary of others', () => {
    expect(
      actionBody({ type: 'text', method: 'keys', source: { type: 'inline', value: '一\n二' } }),
    ).toBe('一\n二');
    expect(actionBody({ type: 'send_keys', source: { type: 'file', path: 'a.txt' } })).toBe(
      '读取文件：a.txt',
    );
    expect(actionBody({ type: 'html', html: '', plain_text: '纯文本' })).toBe('纯文本');
    expect(actionBody({ type: 'html', html: '<b>粗</b>', plain_text: '粗' })).toBe('<b>粗</b>');
    expect(actionBody({ type: 'image', asset: 'x.png', name: '二维码.png' })).toBe('二维码.png');
    expect(actionBody({ type: 'image', asset: 'x.png', name: '' })).toBe('（未选择图片）');
    expect(actionBody({ type: 'open', target: 'https://example.com' })).toBe('https://example.com');
    expect(actionBody({ type: 'none' })).toBe('—');
    expect(actionBody(null)).toBe('—');
  });
});

describe('canMapPhrase and planCloudMapping (「映射到我的指令」)', () => {
  const row = (r: unknown, status: CloudRuleEntry['status'] = 'active', id = 'x') => {
    const [only] = cloudRows(state([{ id, rule: r, status, disabled_local: false }]));
    if (!only) throw new Error('no row');
    return only;
  };
  const text = (value: string, method = 'paste') => ({
    type: 'text',
    method,
    source: { type: 'inline', value },
  });

  it('admits all cloud-allowed action types regardless of active/disabled status', () => {
    for (const status of ['active', 'disabled_remote', 'disabled_local'] as const)
      expect(canMapPhrase(row(rule('x', 'a'), status)).reason, status).toBeNull();
    for (const action of [
      { type: 'open', target: 'https://example.com', args: [], working_directory: null },
      { type: 'html', html: '<b>a</b>', plain_text: 'a' },
      { type: 'hotkey', keys: [{ type: 'named', name: 'Enter' }] },
      { type: 'send_keys', source: { type: 'inline', value: '^a' }, syntax_variables: [] },
      {
        type: 'steps',
        plan: { steps: [{ operation: { type: 'text', text: 'ok', method: 'paste' } }] },
      },
      { type: 'image', asset: `${'0123456789abcdef'.repeat(4)}.webp`, name: '图.webp' },
    ]) {
      expect(canMapPhrase(row({ ...rule('x', 'a'), action })).mappable).toBe(true);
    }
    expect(canMapPhrase(row(rule('x', 'a'), 'invalid')).reason).toMatch(/无法使用/);
  });

  it('refuses disallowed actions, placeholders, regex, empty trigger, and unreadable rows', () => {
    const refused = (r: unknown, status: CloudRuleEntry['status'] = 'active') =>
      canMapPhrase(row(r, status)).reason;
    expect(refused({ ...rule('x', 'a'), action: { type: 'common', function: 'f' } })).toMatch(
      /不通过团队话术同步运行/,
    );
    expect(
      refused({
        ...rule('x', 'a'),
        action: { type: 'text', method: 'paste', source: { type: 'file', path: 'C:/secret.txt' } },
      }),
    ).toMatch(/不能读取本机文件或变量/);
    expect(
      refused({
        ...rule('x', 'a'),
        action: {
          type: 'send_keys',
          source: { type: 'inline', value: '^a' },
          syntax_variables: ['v'],
        },
      }),
    ).toMatch(/不能读取本机文件或变量/);
    expect(refused(rule('x', 'a', { match: { kind: 'regex', value: 'a+' } }))).toMatch(/正则/);
    expect(refused(rule('x', ''))).toMatch(/没有缩写/);
    expect(refused({ id: 'x', action: { type: 'from_0_9' } })).toMatch(/无法读取/);
    for (const value of ['订单 {cliptext}', '{selection}', '你好 {param:name}'])
      expect(refused({ ...rule('x', 'a'), action: text(value) }), value).toMatch(
        /团队话术只输出固定文字/,
      );
    expect(refused({ ...rule('x', 'a'), action: text('{0:HH:mm} 见') })).toBeNull();
  });

  it('plans batch mapping with deduplication, mapped skips, and ineligible reasons', () => {
    const r1 = row(rule('c1', 'a'), 'active', 'c1');
    const r2 = row(rule('c2', 'b'), 'mapped', 'c2');
    const r3 = row(rule('c3', 'c', { match: { kind: 'regex', value: '(c' } }), 'invalid', 'c3');
    const plan = planCloudMapping([r1, r1, r2, r3]);
    expect(plan.toMap.map((r) => r.entry.id)).toEqual(['c1']);
    expect(plan.alreadyMapped.map((r) => r.entry.id)).toEqual(['c2']);
    expect(plan.ineligible.map((i) => i.row.entry.id)).toEqual(['c3']);
  });

  it('validates mapping draft trigger and terminators', () => {
    const base = {
      cloud_id: 'c1',
      enabled: true,
      group: '',
      description: '',
      ignore_case: false,
      match_value: 'tk',
      trigger_mode: 'terminator' as const,
      terminator: null,
    };
    expect(validateMappingDraft(base)).toEqual([]);
    expect(validateMappingDraft({ ...base, match_value: '' })[0]?.message).toContain('不能为空');
    expect(validateMappingDraft({ ...base, match_value: 'a'.repeat(65) })[0]?.message).toContain(
      '64',
    );
    expect(
      validateMappingDraft({ ...base, terminator: { keys: [], consume: true } })[0]?.message,
    ).toContain('触发键');
  });
});

describe('phraseCopy / planCloudCopy', () => {
  const row = (
    r: ReadableRule | null,
    status: CloudRuleEntry['status'] = 'active',
    id = 'c1',
    extra: Partial<CloudRuleEntry> = {},
  ): { entry: CloudRuleEntry; rule: ReadableRule | null } => ({
    entry: { id, rule: r, status, disabled_local: false, ...extra },
    rule: r,
  });

  it('rebuilds text, image, html and variable-free inline send_keys into fresh personal rules', () => {
    const textRow = row({
      ...rule('x', 't1'),
      group: '客服',
      description: '问候',
      ignore_case: true,
      terminator: { keys: ['space', 'unknown_key', 'semicolon', 'space'], consume: false },
      action: {
        type: 'text',
        method: 'paste',
        source: { type: 'inline', value: '你好' },
        extraKey: 1,
      },
    });
    const textCopy = phraseCopy(textRow, 'windows');
    expect(textCopy.reason).toBeNull();
    expect(textCopy.rule?.id).toMatch(/^[0-9a-f-]{36}$/i);
    expect(textCopy.rule?.terminator).toEqual({ keys: ['space', 'semicolon'], consume: false });
    expect(textCopy.rule?.action).toEqual({
      type: 'text',
      method: 'paste',
      source: { type: 'inline', value: '你好' },
    });

    const asset = `${'b'.repeat(64)}.png`;
    const imageCopy = phraseCopy(
      row({ ...rule('x', 't2'), action: { type: 'image', asset, name: '图.png', extra: 1 } }),
    );
    expect(imageCopy.rule?.action).toEqual({ type: 'image', asset, name: '图.png' });

    const htmlCopy = phraseCopy(
      row({
        ...rule('x', 't3'),
        action: { type: 'html', html: '<b>hi</b>', plain_text: 'hi', extra: 1 },
      }),
    );
    expect(htmlCopy.rule?.action).toEqual({ type: 'html', html: '<b>hi</b>', plain_text: 'hi' });

    const keysCopy = phraseCopy(
      row({
        ...rule('x', 't4'),
        action: {
          type: 'send_keys',
          source: { type: 'inline', value: 'abc{ENTER}' },
          syntax_variables: [],
        },
      }),
    );
    expect(keysCopy.rule?.action).toEqual({
      type: 'send_keys',
      source: { type: 'inline', value: 'abc{ENTER}' },
      syntax_variables: [],
    });
  });

  it('rejects unsupported actions, syntax_variables, local placeholders, >20000 chars and invalid rows', () => {
    expect(phraseCopy(row(null)).reason).toMatch(/无法读取/);
    expect(phraseCopy(row(rule('x', 'a'), 'invalid')).reason).toMatch(/无法使用/);
    expect(
      phraseCopy(row({ ...rule('x', 'a'), match: { kind: 'regex', value: 'a+' } })).reason,
    ).toMatch(/正则/);
    expect(
      phraseCopy(
        row({
          ...rule('x', 'a'),
          action: {
            type: 'send_keys',
            source: { type: 'inline', value: '{name}' },
            syntax_variables: ['name'],
          },
        }),
      ).reason,
    ).toMatch(/语法变量/);
    expect(
      phraseCopy(
        row({
          ...rule('x', 'a'),
          action: {
            type: 'text',
            method: 'paste',
            source: { type: 'inline', value: '{cliptext}' },
          },
        }),
      ).reason,
    ).toMatch(/\{cliptext\}/);
    expect(
      phraseCopy(
        row({
          ...rule('x', 'a'),
          action: {
            type: 'text',
            method: 'paste',
            source: { type: 'inline', value: 'x'.repeat(20_001) },
          },
        }),
      ).reason,
    ).toMatch(/20000/);
    expect(
      phraseCopy(
        row({ ...rule('x', 'a'), action: { type: 'open', target: 'https://example.com' } }),
      ).reason,
    ).toMatch(/不支持复制为本地副本/);
  });

  it('plans batch copy with deduplication and ineligible filtering', () => {
    const ok = row(rule('c1', 't1'), 'mapped', 'c1', { mapped: true });
    const bad = row(
      { ...rule('c2', 't2'), action: { type: 'hotkey', keys: 'Ctrl+A' } },
      'active',
      'c2',
    );
    const plan = planCloudCopy([ok, ok, bad], 'windows');
    expect(plan.toCopy.map((c) => c.row.entry.id)).toEqual(['c1']);
    expect(plan.ineligible.map((i) => i.row.entry.id)).toEqual(['c2']);
  });
});
