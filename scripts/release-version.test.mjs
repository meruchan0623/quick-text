import { test } from 'node:test';
import assert from 'node:assert/strict';
import { classify, notesText, plan } from './release-version.mjs';

const c = (subject, body = '') => ({ subject, body });

test('feat is minor, fix is patch, quiet types release nothing', () => {
  assert.equal(classify([c('feat(update): x')], 0).kind, 'minor');
  assert.equal(classify([c('fix: x'), c('docs: y')], 0).kind, 'patch');
  assert.equal(classify([c('docs: x'), c('ci: y'), c('chore: z'), c('build: w')], 0).kind, 'none');
  assert.equal(classify([], 0).kind, 'none');
});

test('a subject that is not a Conventional Commit counts as a patch', () => {
  assert.equal(classify([c('修复保存按钮')], 0).kind, 'patch');
});

test('breaking changes: minor while the major is 0, major afterwards', () => {
  assert.equal(classify([c('feat!: x')], 0).kind, 'minor');
  assert.equal(classify([c('refactor: x', 'BREAKING CHANGE: y')], 1).kind, 'major');
});

test('release commits are ignored', () => {
  assert.deepEqual(classify([c('chore(release): v0.5.4')], 0), { kind: 'none', notes: [] });
});

test('notes keep user-facing subjects without the type prefix, once each', () => {
  const { notes } = classify([c('feat(a): 新功能'), c('ci: x'), c('fix: 修复'), c('fix: 修复'), c('refactor: r')], 0);
  assert.deepEqual(notes, ['新功能', '修复']);
  assert.equal(notesText(notes), '1. 新功能\n2. 修复\n');
  assert.equal(notesText([]), '1. 内部改进，功能与用法不变。\n');
});

test('plan bumps from the last tag', () => {
  assert.deepEqual(
    plan({ current: '0.5.3', lastVersion: '0.5.3', commits: [c('feat: x')] }),
    { version: '0.6.0', kind: 'minor', bumped: true, notes: ['x'] },
  );
  assert.equal(plan({ current: '0.5.3', lastVersion: '0.5.3', commits: [c('fix: x')] }).version, '0.5.4');
  assert.equal(plan({ current: '0.5.3', lastVersion: '0.5.3', commits: [c('ci: x')] }).bumped, false);
});

test('a version already bumped by hand is kept', () => {
  const p = plan({ current: '0.6.0', lastVersion: '0.5.3', commits: [c('feat: x')] });
  assert.equal(p.version, '0.6.0');
  assert.equal(p.kind, 'manual');
  assert.equal(p.bumped, false);
});

test('an explicit --bump wins over the commits', () => {
  assert.equal(plan({ current: '0.5.3', lastVersion: '0.5.3', commits: [], override: 'patch' }).version, '0.5.4');
  assert.equal(plan({ current: '0.5.3', lastVersion: '0.5.3', commits: [c('feat: x')], override: 'none' }).bumped, false);
  assert.throws(() => plan({ current: '0.5.3', lastVersion: '0.5.3', commits: [], override: 'huge' }));
});

test('no tag yet: nothing is bumped automatically', () => {
  assert.equal(plan({ current: '0.1.0', lastVersion: null, commits: [c('feat: x')] }).bumped, false);
});
