#!/usr/bin/env node
// Picks the next release version from the Conventional Commits since the last v<X.Y.Z> tag
// (used by the release-meta job in .github/workflows/ci.yml).
//
//   node scripts/release-version.mjs [--bump auto|patch|minor|major|none] [--apply]
//
// auto (the default):
//   - the manifests already hold a version greater than the last tag (bumped by hand): keep it
//   - a breaking change (`type!:` or a `BREAKING CHANGE:` footer): major, or minor while the major is 0
//   - feat: minor
//   - fix, perf, refactor, revert, or a subject that is not a Conventional Commit: patch
//   - only docs/ci/chore/test/style/build commits, or no commits: no release
// --apply rewrites every manifest through scripts/version.mjs and, when release-notes/<version>.txt does
// not exist yet, writes it from the commit subjects. Nothing is committed or tagged here.
//
// Prints key=value lines (for $GITHUB_OUTPUT): previous, version, kind, bumped.
import { spawnSync } from 'node:child_process';
import { existsSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { bump, compare, parse } from './version.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const HEADER = /^(\w+)(?:\([^)]*\))?(!)?:\s*(.+)$/;
const PATCH_TYPES = new Set(['fix', 'perf', 'refactor', 'revert']);
const NOTE_TYPES = new Set(['feat', 'fix', 'perf', 'revert']);
const QUIET_TYPES = new Set(['docs', 'ci', 'chore', 'test', 'style', 'build']);
const KINDS = ['auto', 'patch', 'minor', 'major', 'none'];
const RANK = { none: 0, patch: 1, minor: 2, major: 3 };
const NOTES_LIMIT = 4000;

/** commits: [{ subject, body }] since the last tag, oldest or newest first. */
export function classify(commits, major) {
  let kind = 'none';
  const notes = [];
  for (const { subject, body = '' } of commits) {
    if (/^chore\(release\)/.test(subject)) continue;
    const m = HEADER.exec(subject);
    const type = m ? m[1].toLowerCase() : null;
    const breaking = Boolean(m?.[2]) || /^BREAKING[ -]CHANGE:/m.test(body);
    let k;
    if (breaking) k = major >= 1 ? 'major' : 'minor';
    else if (type === 'feat') k = 'minor';
    else if (type === null || PATCH_TYPES.has(type)) k = 'patch';
    else if (QUIET_TYPES.has(type)) k = 'none';
    else k = 'patch';
    if (RANK[k] > RANK[kind]) kind = k;
    if (type === null || breaking || NOTE_TYPES.has(type)) {
      const text = (m ? m[3] : subject).trim();
      if (text && !notes.includes(text)) notes.push(text);
    }
  }
  return { kind, notes };
}

export function plan({ current, lastVersion, commits, override = 'auto' }) {
  if (!parse(current)) throw new Error(`not a SemVer version: ${current}`);
  if (!KINDS.includes(override)) throw new Error(`--bump must be one of ${KINDS.join('|')}`);
  const { kind: auto, notes } = classify(commits, parse(current).major);
  if (override === 'auto' && lastVersion && compare(current, lastVersion) > 0)
    return { version: current, kind: 'manual', bumped: false, notes };
  if (override === 'auto' && !lastVersion) return { version: current, kind: 'none', bumped: false, notes };
  const kind = override === 'auto' ? auto : override;
  if (kind === 'none') return { version: current, kind, bumped: false, notes };
  return { version: bump(current, kind), kind, bumped: true, notes };
}

export function notesText(notes) {
  const lines = notes.length ? notes : ['内部改进，功能与用法不变。'];
  let out = '';
  for (const [i, line] of lines.entries()) {
    const next = `${out}${i + 1}. ${line}\n`;
    if (next.length > NOTES_LIMIT) break;
    out = next;
  }
  return out;
}

function git(...args) {
  const r = spawnSync('git', args, { cwd: ROOT, encoding: 'utf8' });
  return r.status === 0 ? r.stdout.trim() : null;
}

function run(...args) {
  const r = spawnSync(process.execPath, args, { cwd: ROOT, encoding: 'utf8' });
  if (r.status !== 0) throw new Error((r.stderr || r.stdout).trim());
  return r.stdout.trim();
}

function main(argv) {
  let override = 'auto';
  const i = argv.indexOf('--bump');
  if (i >= 0) override = argv[i + 1] || '';
  const apply = argv.includes('--apply');

  const current = /^version (\S+)/.exec(run('scripts/version.mjs', 'check'))[1];
  const lastTag = git('describe', '--tags', '--abbrev=0', '--match', 'v[0-9]*');
  const lastVersion = lastTag && parse(lastTag.slice(1)) ? lastTag.slice(1) : null;
  const log = git('log', '--no-merges', '--format=%s%x1f%b%x1e', ...(lastTag ? [`${lastTag}..HEAD`] : ['HEAD'])) ?? '';
  const commits = log
    .split('\x1e')
    .map((c) => c.trim())
    .filter(Boolean)
    .map((c) => {
      const [subject, body] = c.split('\x1f');
      return { subject: subject.trim(), body: body ?? '' };
    })
    .reverse();

  const p = plan({ current, lastVersion, commits, override });
  if (apply && p.bumped) run('scripts/version.mjs', 'bump', p.version);
  const notesFile = join(ROOT, 'release-notes', `${p.version}.txt`);
  if (apply && p.bumped && !existsSync(notesFile)) writeFileSync(notesFile, notesText(p.notes));

  console.log(`previous=${current}`);
  console.log(`version=${p.version}`);
  console.log(`kind=${p.kind}`);
  console.log(`bumped=${p.bumped}`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`release-version: ${error.message}`);
    process.exit(1);
  }
}
