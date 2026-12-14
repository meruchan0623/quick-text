import { act, type ReactElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import CandidateHintSection from './CandidateHintSection';
import UpdateTutorial from './UpdateTutorial';
import {
  TUTORIAL_STORAGE_KEY,
  computePopoverPosition,
  readFallbackSeenVersion,
  resolveTutorialSteps,
  shouldAutoOpenTutorial,
  writeFallbackSeenVersion,
} from './lib/tutorial';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const roots: { root: Root; host: HTMLElement }[] = [];

beforeEach(() => {
  window.localStorage.clear();
  HTMLDialogElement.prototype.showModal = function showModal(this: HTMLDialogElement) {
    this.setAttribute('open', '');
  };
  HTMLDialogElement.prototype.close = function close(this: HTMLDialogElement) {
    this.removeAttribute('open');
  };
});

afterEach(() => {
  for (const { root, host } of roots.splice(0)) {
    act(() => root.unmount());
    host.remove();
  }
  vi.restoreAllMocks();
});

function render(element: ReactElement) {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  act(() => root.render(element));
  roots.push({ root, host });
  return host;
}

function typeInto(input: HTMLInputElement, value: string) {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, value);
  input.dispatchEvent(new Event('input', { bubbles: true }));
}

function must<T>(value: T | null | undefined, label = 'element'): T {
  if (value === null || value === undefined) throw new Error(`missing ${label}`);
  return value;
}

function buttonByText(host: HTMLElement, text: string): HTMLButtonElement {
  const btn = Array.from(host.querySelectorAll('button')).find(
    (b) => b.textContent.trim() === text,
  );
  if (!btn) throw new Error(`missing button "${text}"`);
  return btn;
}

describe('tutorial helpers (src/lib/tutorial.ts)', () => {
  it('reads and writes fallback seen version with localStorage key', () => {
    expect(TUTORIAL_STORAGE_KEY).toBe('quicktext.tutorial.seen-version');
    expect(readFallbackSeenVersion()).toBeNull();
    writeFallbackSeenVersion('0.7.3');
    expect(window.localStorage.getItem(TUTORIAL_STORAGE_KEY)).toBe('0.7.3');
    expect(readFallbackSeenVersion()).toBe('0.7.3');
  });

  it('determines auto-open gating and incremental vs full step resolution', () => {
    // First install (null) -> full steps & auto-open
    const firstPlan = resolveTutorialSteps({
      mode: 'auto',
      appVersion: '0.7.3',
      lastSeenVersion: null,
    });
    expect(firstPlan.isIncremental).toBe(false);
    expect(firstPlan.steps.length).toBe(8);

    // Upgrade from 0.7.0 -> 0.7.3 -> incremental What's New steps only
    const upgradePlan = resolveTutorialSteps({
      mode: 'auto',
      appVersion: '0.7.3',
      lastSeenVersion: '0.7.0',
    });
    expect(upgradePlan.isIncremental).toBe(true);
    expect(upgradePlan.steps.length).toBeGreaterThan(0);
    expect(upgradePlan.steps.length).toBeLessThan(firstPlan.steps.length);
    expect(upgradePlan.steps.some((s) => s.id === 'cloud-copy-override')).toBe(true);

    // Patch version with no new UI steps -> empty incremental plan -> no auto-open
    expect(
      shouldAutoOpenTutorial({
        ready: true,
        safeMode: null,
        hasOpenModal: false,
        appVersion: '0.7.4',
        lastSeenVersion: '0.7.3',
      }),
    ).toBe(false);

    // Same version -> no auto-open
    expect(
      shouldAutoOpenTutorial({
        ready: true,
        safeMode: null,
        hasOpenModal: false,
        appVersion: '0.7.3',
        lastSeenVersion: '0.7.3',
      }),
    ).toBe(false);

    // Blocked when not ready, in safeMode, or another modal is open
    expect(
      shouldAutoOpenTutorial({
        ready: false,
        safeMode: null,
        hasOpenModal: false,
        appVersion: '0.7.3',
        lastSeenVersion: null,
      }),
    ).toBe(false);
    expect(
      shouldAutoOpenTutorial({
        ready: true,
        safeMode: { reason: 'corrupt' },
        hasOpenModal: false,
        appVersion: '0.7.3',
        lastSeenVersion: null,
      }),
    ).toBe(false);
    expect(
      shouldAutoOpenTutorial({
        ready: true,
        safeMode: null,
        hasOpenModal: true,
        appVersion: '0.7.3',
        lastSeenVersion: null,
      }),
    ).toBe(false);

    // Fallback to localStorage when backend does not provide lastSeenVersion (undefined)
    writeFallbackSeenVersion('0.7.3');
    expect(
      shouldAutoOpenTutorial({
        ready: true,
        safeMode: null,
        hasOpenModal: false,
        appVersion: '0.7.3',
        lastSeenVersion: undefined,
      }),
    ).toBe(false);
  });

  it('computes popover position avoiding primary + related rects and handles jsdom zero rects', () => {
    const fallback = computePopoverPosition({
      stageRect: { left: 0, top: 0, right: 0, bottom: 0, width: 0, height: 0 },
      primaryRect: { left: 0, top: 0, right: 0, bottom: 0, width: 0, height: 0 },
      popoverSize: { width: 340, height: 200 },
      preferredPlacement: 'bottom',
    });
    expect(fallback.usedFallback).toBe(true);
    expect(fallback.left).toBeGreaterThanOrEqual(12);
    expect(fallback.top).toBe(12);

    // Primary on right side, related on left of primary -> should avoid covering related rect
    const pos = computePopoverPosition({
      stageRect: { left: 0, top: 0, right: 900, bottom: 650, width: 900, height: 650 },
      primaryRect: { left: 760, top: 200, right: 860, bottom: 230, width: 100, height: 30 },
      relatedRects: [{ left: 420, top: 180, right: 740, bottom: 260, width: 320, height: 80 }],
      popoverSize: { width: 320, height: 180 },
      preferredPlacement: 'left',
    });
    expect(pos.usedFallback).toBe(false);
    // Left placement would overlap relatedRects, so it should flip to bottom or top
    expect(pos.placement === 'bottom' || pos.placement === 'top').toBe(true);
    expect(pos.left + 320).toBeLessThanOrEqual(900 - 12);
    expect(pos.arrowOffset).toBeGreaterThanOrEqual(20);
    expect(pos.arrowOffset).toBeLessThanOrEqual(300);
  });
});

describe('UpdateTutorial component', () => {
  it('renders nothing when open is false', () => {
    const host = render(
      <UpdateTutorial
        open={false}
        mode="manual"
        appVersion="0.7.3"
        lastSeenVersion={null}
        cloudSubscribed={true}
        onClose={() => {}}
      />,
    );
    expect(host.innerHTML).toBe('');
  });

  it('walks through interactive steps with embedded popover, dual spotlight and no auto-advance', () => {
    const onClose = vi.fn();
    const host = render(
      <UpdateTutorial
        open={true}
        mode="manual"
        appVersion="0.7.3"
        lastSeenVersion={null}
        platform="macos"
        cloudSubscribed={true}
        onClose={onClose}
      />,
    );

    const dialog = host.querySelector('dialog.overlay.tutorial-fullscreen');
    expect(dialog).not.toBeNull();
    expect(host.querySelector('.tutorial-modal')).toBeNull();
    expect(host.querySelector('.app.tutorial-stage')).not.toBeNull();
    expect(host.querySelector('header .header-status')).not.toBeNull();
    expect(host.querySelector('header .header-sync')).not.toBeNull();
    expect(host.querySelector('header .settings-toggle')).not.toBeNull();
    expect(host.querySelector('header .startup-toggle')).not.toBeNull();
    expect(host.querySelector('header .theme-toggle')).not.toBeNull();
    expect(host.querySelector('footer')).not.toBeNull();

    const settingsBtn = must(host.querySelector('header .settings-toggle'), 'settings toggle');
    expect(settingsBtn.nextElementSibling?.className).toBe('playground-anchor');
    expect(
      settingsBtn.nextElementSibling?.querySelector('.playground-toggle')?.textContent.trim(),
    ).toBe('Playground');
    const themeBtn = must(host.querySelector('header .theme-toggle'), 'theme toggle');
    expect(themeBtn.textContent.trim()).toBe('');
    expect(themeBtn.hasAttribute('title')).toBe(false);

    const popover = host.querySelector('.tutorial-popover');
    expect(popover).not.toBeNull();
    expect(popover?.querySelector('.tutorial-arrow')).not.toBeNull();
    expect(host.querySelector('[data-tutorial-role="primary"]')).not.toBeNull();
    expect(host.querySelector('[data-tutorial-role="related"]')).not.toBeNull();

    // Step 1: toggle pause/resume -> updates status & feedback without jumping to step 2
    expect(popover?.textContent).toContain('第 1 / 8 步');
    expect(popover?.textContent).toContain('Mac 首次使用或重装后');
    expect(host.querySelectorAll('table thead th').length).toBe(9);
    act(() => buttonByText(host, '暂停监听').click());
    expect(host.textContent).toContain('引擎已暂停');
    expect(host.textContent).not.toContain('试炼场');
    expect(popover?.textContent).toContain('第 1 / 8 步');

    // Step 2: Change polling interval & trigger sync now on real <CloudPhrases />
    act(() => buttonByText(host, '下一步').click());
    expect(popover?.textContent).toContain('第 2 / 8 步');
    expect(host.querySelector('table.cloud-table')).not.toBeNull();
    expect(host.querySelectorAll('table.cloud-table thead th').length).toBe(10);
    const select = must(
      host.querySelector<HTMLSelectElement>('select[aria-label="选择同步间隔"]'),
      'sync interval select',
    );
    act(() => {
      select.value = '15';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    expect(popover?.textContent).toContain('每 15 分钟');
    act(() => buttonByText(host, '立即同步').click());
    expect(host.querySelector('.cloud-source')?.textContent).toContain('v13');

    // Step 3: Map & unmap tkdz row directly inside real <CloudPhrases /> without confirmation dialog
    act(() => buttonByText(host, '下一步').click());
    expect(popover?.textContent).toContain('第 3 / 8 步');
    const tkdzRow = must(
      host.querySelector<HTMLInputElement>('input[aria-label="本机停用 tkdz"]')?.closest('tr'),
      'tkdz row',
    );
    const tkdzMapBtn = () =>
      must(
        tkdzRow.querySelectorAll<HTMLButtonElement>('.row-tools button')[1],
        'tkdz map/unmap button',
      );
    expect(tkdzMapBtn().textContent).toBe('映射');
    expect(tkdzMapBtn().getAttribute('data-tutorial-role')).toBe('primary');
    act(() => tkdzMapBtn().click());
    expect(tkdzMapBtn().textContent).toBe('取消映射');
    act(() => tkdzMapBtn().click());
    expect(tkdzMapBtn().textContent).toBe('映射');

    // Step 4: Copy creates personal rule marked 「被团队话术覆盖」; checking 本机停用 clears it
    act(() => buttonByText(host, '下一步').click());
    expect(popover?.textContent).toContain('第 4 / 8 步');
    const tkdzCopyBtn = must(
      Array.from(tkdzRow.querySelectorAll<HTMLButtonElement>('.row-tools button')).find(
        (b) => b.textContent.trim() === '复制',
      ),
      'tkdz copy button',
    );
    act(() => tkdzCopyBtn.click());
    expect(host.querySelector('.cloud-overridden')?.textContent).toBe('被团队话术覆盖');
    const disableCheckbox = must(
      host.querySelector<HTMLInputElement>('input[aria-label="本机停用 tkdz"]'),
      'disable checkbox',
    );
    act(() => disableCheckbox.click());
    expect(host.querySelector('.cloud-overridden')).toBeNull();

    // Step 5: Batch select all & batch map inside real <CloudPhrases />
    act(() => buttonByText(host, '下一步').click());
    expect(popover?.textContent).toContain('第 5 / 8 步');
    const selectAll = must(
      host.querySelector<HTMLInputElement>('input[aria-label="全选团队话术"]'),
      'select all checkbox',
    );
    act(() => selectAll.click());
    expect(host.querySelector('.batch.cloud-batch')?.textContent).toContain('已选 3 条');
    const batchMapBtn = must(
      Array.from(host.querySelectorAll<HTMLButtonElement>('.batch.cloud-batch button')).find(
        (b) => b.textContent.trim() === '映射',
      ),
      'batch map button',
    );
    act(() => batchMapBtn.click());
    expect(popover?.textContent).toContain('已批量映射');

    // Step 6: Personal save vs settings unsaved & export formats
    act(() => buttonByText(host, '下一步').click());
    expect(popover?.textContent).toContain('第 6 / 8 步');
    expect(popover?.textContent).toContain('ZIP');

    // Step 7: Settings
    act(() => buttonByText(host, '下一步').click());
    expect(popover?.textContent).toContain('第 7 / 8 步');
    expect(host.querySelector('section.settings')).not.toBeNull();

    // Step 8 (last): Playground & hint preview + pause ArrowLeft while input is focused
    act(() => buttonByText(host, '下一步').click());
    expect(popover?.textContent).toContain('第 8 / 8 步');
    const pgInput = must(
      host.querySelector<HTMLInputElement>('[data-tutorial-playground="true"]'),
      'playground input',
    );
    act(() => {
      pgInput.focus();
      typeInto(pgInput, 'tk');
    });
    expect(host.querySelector('.tutorial-hint-preview')?.textContent).toContain('tkdz');
    // ArrowLeft while input focused must NOT go back to step 7
    act(() => {
      pgInput.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    });
    expect(popover?.textContent).toContain('第 8 / 8 步');

    // Trigger expansion with space
    act(() => typeInto(pgInput, 'tkdz '));
    expect(host.querySelector('.tutorial-playground-result')?.textContent).toContain('已展开');

    // Blur input -> ArrowLeft goes to step 7, ArrowRight returns to step 8
    act(() => {
      pgInput.blur();
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    });
    expect(popover?.textContent).toContain('第 7 / 8 步');
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    });
    expect(popover?.textContent).toContain('第 8 / 8 步');

    act(() => buttonByText(host, '完成').click());
    expect(onClose).toHaveBeenCalledWith(true);
  });

  it('supports incremental What’s New mode switching to full tutorial, Windows copy, and unsubscribed hint', () => {
    const onClose = vi.fn();
    const host = render(
      <UpdateTutorial
        open={true}
        mode="auto"
        appVersion="0.7.3"
        lastSeenVersion="0.7.0"
        platform="windows"
        cloudSubscribed={false}
        onClose={onClose}
      />,
    );

    const popover = must(host.querySelector('.tutorial-popover'), 'popover');
    expect(popover.textContent).toContain('v0.7.3 新功能');
    // Incremental starts at cloud-sync -> unsubscribed hint
    expect(popover.textContent).toContain('你还没连上团队话术服务器');

    // Switch to full tutorial
    act(() => buttonByText(host, '查看完整教程').click());
    expect(popover.textContent).toContain('第 1 / 8 步');
    expect(popover.textContent).toContain('右下角托盘');

    // Jump to cloud-sync step (Step 2) -> unsubscribed hint
    act(() => buttonByText(host, '下一步').click());
    expect(popover.textContent).toContain('第 2 / 8 步');
    expect(popover.textContent).toContain('你还没连上团队话术服务器');

    // Advance to last step (Step 8: Playground) -> Windows copy omits Tab/回车
    for (let i = 0; i < 6; i += 1) {
      act(() => buttonByText(host, '下一步').click());
    }
    expect(popover.textContent).toContain('第 8 / 8 步');
    expect(popover.textContent).toContain('在 Windows 上');

    // Skip calls onClose(true)
    act(() => buttonByText(host, '跳过').click());
    expect(onClose).toHaveBeenCalledWith(true);
  });

  it('does not render 「查看交互教程」 button inside CandidateHintSection', () => {
    const host = render(
      <CandidateHintSection stored={{ enabled: true, duration_ms: 3000 }} disabled={false} />,
    );
    const buttons = [...host.querySelectorAll('button')].map((b) => b.textContent.trim());
    expect(buttons).not.toContain('查看交互教程');
  });
});
