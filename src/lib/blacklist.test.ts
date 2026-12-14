import { describe, expect, it } from 'vitest';
import type { RunningApp } from '../ipc/types';
import { buildBlacklistView, normalizeBlacklistId, toggleBlacklistEntry } from './blacklist';

describe('normalizeBlacklistId', () => {
  it('trims whitespace and lowercases', () => {
    expect(normalizeBlacklistId('  Code.EXE \n')).toBe('code.exe');
    expect(normalizeBlacklistId(' com.apple.Safari ')).toBe('com.apple.safari');
    expect(normalizeBlacklistId('   ')).toBe('');
  });
});

describe('toggleBlacklistEntry', () => {
  it('adds a new entry trimmed and avoids case-insensitive duplicates', () => {
    expect(toggleBlacklistEntry(['notepad.exe'], ' Code.exe ', true)).toEqual([
      'notepad.exe',
      'Code.exe',
    ]);
    expect(toggleBlacklistEntry(['Notepad.exe', 'notepad.exe'], 'NOTEPAD.EXE', true)).toEqual([
      'Notepad.exe',
    ]);
  });

  it('ignores blank id when adding', () => {
    expect(toggleBlacklistEntry(['notepad.exe', '  '], '   ', true)).toEqual(['notepad.exe']);
  });

  it('removes matching entries case-insensitively and preserves order of others', () => {
    expect(
      toggleBlacklistEntry(
        ['notepad.exe', 'Code.exe', 'CODE.EXE', 'WeChat.exe'],
        'code.exe',
        false,
      ),
    ).toEqual(['notepad.exe', 'WeChat.exe']);
  });
});

describe('buildBlacklistView', () => {
  const apps: RunningApp[] = [
    { id: 'notepad.exe', name: 'Notepad', platform: 'windows' },
    { id: 'Code.exe', name: 'Visual Studio Code', platform: 'windows' },
    { id: 'WeChat.exe', name: 'WeChat', platform: 'windows' },
  ];

  it('pins checked items in blacklist order and enriches running ones', () => {
    const view = buildBlacklistView(
      ['offline.exe', ' code.exe ', 'OFFLINE.EXE', 'notepad.exe'],
      apps,
    );
    expect(view.checked).toEqual([
      { id: 'offline.exe', name: 'offline.exe', running: false, checked: true },
      { id: 'code.exe', name: 'Visual Studio Code', running: true, checked: true },
      { id: 'notepad.exe', name: 'Notepad', running: true, checked: true },
    ]);
    expect(view.unchecked).toEqual([
      { id: 'WeChat.exe', name: 'WeChat', running: true, checked: false },
    ]);
  });

  it('skips blank blacklist entries and deduplicates running apps case-insensitively', () => {
    const view = buildBlacklistView(
      ['', '  '],
      [
        { id: 'Code.exe', name: 'Visual Studio Code', platform: 'windows' },
        { id: 'code.exe', name: 'VS Code Duplicate', platform: 'windows' },
      ],
    );
    expect(view.checked).toEqual([]);
    expect(view.unchecked).toEqual([
      { id: 'Code.exe', name: 'Visual Studio Code', running: true, checked: false },
    ]);
  });

  it('falls back to id when running app name is empty', () => {
    const view = buildBlacklistView(
      ['foo.exe'],
      [{ id: 'foo.exe', name: '  ', platform: 'windows' }],
    );
    expect(view.checked).toEqual([
      { id: 'foo.exe', name: 'foo.exe', running: true, checked: true },
    ]);
  });
});
