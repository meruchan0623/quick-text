import type { RunningApp } from '../ipc/types';

export interface BlacklistItem {
  id: string;
  name: string;
  running: boolean;
  checked: boolean;
}

export interface BlacklistView {
  checked: BlacklistItem[];
  unchecked: BlacklistItem[];
}

export function normalizeBlacklistId(id: string): string {
  return id.trim().toLowerCase();
}

export function toggleBlacklistEntry(
  blacklist: readonly string[],
  id: string,
  checked: boolean,
): string[] {
  const trimmed = id.trim();
  const target = normalizeBlacklistId(trimmed);
  const seen = new Set<string>();
  const result: string[] = [];
  for (const entry of blacklist) {
    const clean = entry.trim();
    const key = normalizeBlacklistId(clean);
    if (!key || seen.has(key)) continue;
    if (!checked && key === target) continue;
    seen.add(key);
    result.push(clean);
  }
  if (checked && target && !seen.has(target)) {
    result.push(trimmed);
  }
  return result;
}

export function buildBlacklistView(
  blacklist: readonly string[],
  runningApps: readonly RunningApp[],
): BlacklistView {
  const runningByKey = new Map<string, RunningApp>();
  for (const app of runningApps) {
    const cleanId = app.id.trim();
    const key = normalizeBlacklistId(cleanId);
    if (!key || runningByKey.has(key)) continue;
    runningByKey.set(key, { ...app, id: cleanId });
  }

  const checkedKeys = new Set<string>();
  const checked: BlacklistItem[] = [];
  for (const entry of blacklist) {
    const clean = entry.trim();
    const key = normalizeBlacklistId(clean);
    if (!key || checkedKeys.has(key)) continue;
    checkedKeys.add(key);
    const match = runningByKey.get(key);
    checked.push({
      id: clean,
      name: match?.name.trim() || clean,
      running: match !== undefined,
      checked: true,
    });
  }

  const unchecked: BlacklistItem[] = [];
  for (const [key, app] of runningByKey) {
    if (checkedKeys.has(key)) continue;
    unchecked.push({
      id: app.id,
      name: app.name.trim() || app.id,
      running: true,
      checked: false,
    });
  }

  return { checked, unchecked };
}
