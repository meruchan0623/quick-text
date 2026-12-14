import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import BlacklistPicker from './BlacklistPicker';
import { MockBackend, createMockTransport } from './ipc/mock';
import { setTransport } from './ipc/transport';
import type { RunningApp } from './ipc/types';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

interface MountedPicker {
  container: HTMLElement;
  rerender: (props: Partial<React.ComponentProps<typeof BlacklistPicker>>) => Promise<void>;
  unmount: () => Promise<void>;
}

const cleanups: (() => Promise<void>)[] = [];

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(async () => {
  for (const cleanup of cleanups.splice(0)) await cleanup();
  setTransport(null);
  vi.useRealTimers();
});

async function mountPicker(
  initialProps: Partial<React.ComponentProps<typeof BlacklistPicker>> = {},
): Promise<MountedPicker> {
  const container = document.createElement('div');
  document.body.append(container);
  const root = createRoot(container);
  let currentProps: React.ComponentProps<typeof BlacklistPicker> = {
    blacklist: [],
    disabled: false,
    onToggle: vi.fn(),
    pollIntervalMs: 2000,
    ...initialProps,
  };

  const render = async (props: React.ComponentProps<typeof BlacklistPicker>) => {
    await act(async () => {
      root.render(<BlacklistPicker {...props} />);
      await Promise.resolve();
    });
  };

  await render(currentProps);

  const unmount = async () => {
    await act(async () => {
      root.unmount();
      await Promise.resolve();
    });
    container.remove();
  };
  cleanups.push(unmount);

  return {
    container,
    rerender: async (next) => {
      currentProps = { ...currentProps, ...next };
      await render(currentProps);
    },
    unmount,
  };
}

function itemRows(container: HTMLElement): HTMLLabelElement[] {
  return [...container.querySelectorAll<HTMLLabelElement>('.blacklist-picker-item')];
}

function checkboxOf(row: HTMLLabelElement | undefined): HTMLInputElement {
  const box = row?.querySelector<HTMLInputElement>('input[type="checkbox"]');
  if (!box) throw new Error('missing checkbox');
  return box;
}

describe('BlacklistPicker', () => {
  it('pins checked items at top in blacklist order and shows running/stopped tags', async () => {
    const backend = new MockBackend({ platform: 'windows' });
    setTransport(createMockTransport(backend));

    const { container } = await mountPicker({
      blacklist: ['offline.exe', 'Code.exe'],
    });

    const rows = itemRows(container);
    expect(rows.map((r) => r.textContent)).toEqual([
      expect.stringContaining('offline.exe未运行'),
      expect.stringContaining('Visual Studio CodeCode.exe运行中'),
      expect.stringContaining('Notepadnotepad.exe运行中'),
      expect.stringContaining('WeChatWeChat.exe运行中'),
    ]);

    const checkboxes = rows.map((r) => checkboxOf(r));
    expect(checkboxes.map((c) => c.checked)).toEqual([true, true, false, false]);
  });

  it('updates dynamically when apps open/close across poll, focus, visibilitychange and refresh', async () => {
    const backend = new MockBackend({ platform: 'windows' });
    setTransport(createMockTransport(backend));

    const { container } = await mountPicker({
      blacklist: ['Code.exe'],
      pollIntervalMs: 2000,
    });

    expect(itemRows(container)[0]?.textContent).toContain('运行中');

    // Close Code.exe and open chrome.exe before next poll
    backend.runningApps = [
      { id: 'notepad.exe', name: 'Notepad', platform: 'windows' },
      { id: 'chrome.exe', name: 'Google Chrome', platform: 'windows' },
    ];
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });

    let rows = itemRows(container);
    expect(rows[0]?.textContent).toContain('Code.exe');
    expect(rows[0]?.textContent).toContain('未运行');
    expect(rows.some((r) => r.textContent.includes('Google Chrome'))).toBe(true);

    // Window focus triggers refresh
    backend.runningApps = [
      { id: 'Code.exe', name: 'Visual Studio Code', platform: 'windows' },
    ];
    await act(async () => {
      window.dispatchEvent(new Event('focus'));
      await Promise.resolve();
    });
    rows = itemRows(container);
    expect(rows[0]?.textContent).toContain('Visual Studio Code');
    expect(rows[0]?.textContent).toContain('运行中');

    // Visibilitychange (visible) triggers refresh
    backend.runningApps = [
      { id: 'Code.exe', name: 'Visual Studio Code', platform: 'windows' },
      { id: 'Slack.exe', name: 'Slack', platform: 'windows' },
    ];
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      value: 'visible',
    });
    await act(async () => {
      document.dispatchEvent(new Event('visibilitychange'));
      await Promise.resolve();
    });
    expect(itemRows(container).some((r) => r.textContent.includes('Slack'))).toBe(true);

    // Manual 「刷新」 click triggers refresh
    backend.runningApps = [
      { id: 'Code.exe', name: 'Visual Studio Code', platform: 'windows' },
      { id: 'Figma.exe', name: 'Figma', platform: 'windows' },
    ];
    const refreshBtn = container.querySelector<HTMLButtonElement>('.blacklist-picker-refresh');
    if (!refreshBtn) throw new Error('missing refresh button');
    await act(async () => {
      refreshBtn.click();
      await Promise.resolve();
    });
    expect(itemRows(container).some((r) => r.textContent.includes('Figma'))).toBe(true);
  });

  it('calls onToggle with id and next checked state', async () => {
    const backend = new MockBackend({ platform: 'windows' });
    setTransport(createMockTransport(backend));
    const onToggle = vi.fn();

    const { container } = await mountPicker({
      blacklist: ['notepad.exe'],
      onToggle,
    });

    const rows = itemRows(container);
    const firstCheckbox = checkboxOf(rows[0]);
    const secondCheckbox = checkboxOf(rows[1]);

    await act(async () => {
      firstCheckbox.click();
      await Promise.resolve();
    });
    expect(onToggle).toHaveBeenCalledWith('notepad.exe', false);

    await act(async () => {
      secondCheckbox.click();
      await Promise.resolve();
    });
    expect(onToggle).toHaveBeenCalledWith('Code.exe', true);
  });

  it('shows unsupported notice and stops polling on missing command error', async () => {
    let calls = 0;
    setTransport({
      kind: 'mock',
      invoke: () => {
        calls += 1;
        return Promise.reject(new Error('Command list_running_apps not found'));
      },
      listen: () => Promise.resolve(() => {}),
    });

    const { container } = await mountPicker({ pollIntervalMs: 1000 });
    expect(calls).toBe(1);
    expect(container.textContent).toContain('不支持');

    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
      window.dispatchEvent(new Event('focus'));
    });
    expect(calls).toBe(1);
  });

  it('guards against overlapping requests and cleans up on unmount', async () => {
    let resolvePending: ((apps: RunningApp[]) => void) | null = null;
    let calls = 0;
    setTransport({
      kind: 'mock',
      invoke: () => {
        calls += 1;
        return new Promise<RunningApp[]>((resolve) => {
          resolvePending = resolve;
        }) as Promise<never>;
      },
      listen: () => Promise.resolve(() => {}),
    });

    const { container, unmount } = await mountPicker({ pollIntervalMs: 1000 });
    expect(calls).toBe(1);

    // While first request is in flight, refresh/poll/focus should not start another.
    const refreshBtn = container.querySelector<HTMLButtonElement>('.blacklist-picker-refresh');
    if (!refreshBtn) throw new Error('missing refresh button');
    await act(async () => {
      refreshBtn.click();
      window.dispatchEvent(new Event('focus'));
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(calls).toBe(1);

    // Unmount before pending request settles: no state update / no further polling.
    await unmount();
    await act(async () => {
      resolvePending?.([{ id: 'notepad.exe', name: 'Notepad', platform: 'windows' }]);
      await vi.advanceTimersByTimeAsync(5000);
    });
    expect(calls).toBe(1);
  });
});
