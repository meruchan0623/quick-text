import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import CloudPhrases from './CloudPhrases';
import Playground, { type PlaygroundEntry } from './Playground';
import { Modal } from './Modal';
import { TerminatorList } from './TerminatorList';
import type { CloudView } from './ipc/events';
import { AUTO_SYNC_MINUTES, autoSyncLabel, type CloudRow } from './lib/cloud';
import {
  TUTORIAL_STEPS,
  buildTutorialCloudState,
  computePopoverPosition,
  computeTutorialOverrides,
  resolveTutorialSteps,
  type PopoverPositionResult,
  type TutorialCloudPhrase,
  type TutorialPersonalRule,
  type TutorialStep,
  type TutorialStepId,
} from './lib/tutorial';
import './UpdateTutorial.css';

export interface UpdateTutorialProps {
  open: boolean;
  mode: 'auto' | 'manual';
  appVersion: string;
  lastSeenVersion: string | null;
  platform?: 'windows' | 'macos' | (string & {}) | undefined;
  cloudSubscribed: boolean;
  onClose: (markSeen: boolean) => void;
}

type TutorialViewTab = 'mine' | 'team' | 'settings';

const DEFAULT_TERMINATORS = ['space', 'tab', 'enter', 'semicolon'];

const INITIAL_PERSONAL_RULES: readonly TutorialPersonalRule[] = [
  {
    id: 'tutorial-rule-wx',
    abbreviation: 'wx',
    ignoreCase: true,
    description: '个人微信回复',
    body: '请添加客服微信号：quicktext-help',
    enabled: true,
    origin: 'personal',
  },
  {
    id: 'tutorial-rule-hello',
    abbreviation: 'hi',
    ignoreCase: true,
    description: '问候语',
    body: '您好，请问有什么可以帮您？',
    enabled: true,
    origin: 'personal',
  },
];

const INITIAL_CLOUD_PHRASES: readonly TutorialCloudPhrase[] = [
  {
    id: 'tutorial-cloud-tkdz',
    abbreviation: 'tkdz',
    ignoreCase: true,
    description: '退款退货地址',
    group: '客服',
    body: '退货地址：上海市浦东新区示例路 88 号售后中心，收件人：售后组。',
    actionType: 'text',
    disabledLocal: false,
    mapped: false,
    mappedAbbreviation: 'tkdz-my',
  },
  {
    id: 'tutorial-cloud-tk',
    abbreviation: 'tk',
    ignoreCase: true,
    description: '退款处理时效',
    group: '客服',
    body: '退款将在 1–3 个工作日内原路退回，请留意账单通知。',
    actionType: 'text',
    disabledLocal: false,
    mapped: false,
    mappedAbbreviation: 'tk-my',
  },
  {
    id: 'tutorial-cloud-fh',
    abbreviation: 'fh',
    ignoreCase: false,
    description: '发货时间说明',
    group: '物流',
    body: '每日 17:00 前订单当天发出，周末正常揽收。',
    actionType: 'html',
    disabledLocal: false,
    mapped: false,
    mappedAbbreviation: 'fh-my',
  },
];

const FALLBACK_STEP: TutorialStep = TUTORIAL_STEPS[0] ?? {
  id: 'listen-status',
  title: '检查监听状态',
  introducedIn: '0.7.0',
  preferredPlacement: 'bottom',
};

const DEFAULT_POPOVER_POS: PopoverPositionResult = {
  left: 16,
  top: 16,
  placement: 'bottom',
  arrowSide: 'top',
  arrowOffset: 160,
  usedFallback: true,
};

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
}

function defaultViewForStep(stepId: TutorialStepId): TutorialViewTab {
  switch (stepId) {
    case 'cloud-sync':
    case 'cloud-map':
    case 'cloud-copy-override':
    case 'cloud-batch':
      return 'team';
    case 'settings':
      return 'settings';
    case 'listen-status':
    case 'personal-save-export':
    case 'playground':
      return 'mine';
  }
}

interface StepCopy {
  body: string;
  note: string;
}

function getStepCopy(
  stepId: TutorialStepId,
  platform: string | undefined,
  cloudSubscribed: boolean,
): StepCopy {
  const isMac = platform === 'macos';
  const isWin = platform === 'windows';
  const noServer =
    '你还没连上团队话术服务器。先点顶部的「设置」，填好服务器地址和同步密钥，就能在这里自动同步团队话术了。';

  switch (stepId) {
    case 'listen-status':
      return {
        body: '左上角显示绿色，说明软件正在后台帮你监听打字，随时可以用缩写；想临时停用，点「暂停监听」就行。点窗口右上角关闭时，软件只是收进角落图标里，不会退出。',
        note: isMac
          ? 'Mac 首次使用或重装后，如果顶部出现「去授权」，点它去系统设置里打开权限就行。关掉主窗口后程序坞图标会隐藏，彻底退出要从顶部菜单栏图标里点退出。'
          : isWin
            ? '用管理员身份打开的软件里，Quicktext 没法自动替你打字。关掉主窗口后软件会留在右下角托盘里，彻底退出要右键托盘图标。'
            : '你可以现在点一下「暂停监听」，看看圆点颜色和文字的变化。',
      };
    case 'playground':
      return {
        body: '点顶部的「Playground」随时可以打开这个练习框。试着在框里输入 tkdz，再按一下空格，看看它怎么自动变成完整回复。输入 2 个字以上时，右边还会自动列出可能想用的缩写。',
        note: isWin
          ? '在 Windows 上，打完缩写后按空格或分号就能展开。用中文输入法正在选字时，建议先切到英文再打缩写。软件自己的搜索框里不会触发展开。'
          : '打完缩写按空格、Tab、回车或分号都能展开。中文输入法正在选字时，建议先切到英文再打缩写。软件自己的窗口和密码框里不会触发展开。',
      };
    case 'cloud-sync':
      return {
        body: '顶部可以选多久自动拉一次最新的团队话术（默认每 2 分钟，也可以改成更长或只手动更新）。想马上拿到最新版，直接点「立即同步」。',
        note: cloudSubscribed
          ? '列表上方会显示当前同步到了第几版、上次是什么时候更新的。断网时，之前同步下来的话术也能照常使用。'
          : noServer,
      };
    case 'cloud-map':
      return {
        body: '团队话术的内容是统一的，但你可以点这一行的「映射」，把它放到「我的指令」里，改成自己习惯的缩写或分组。想撤销时，再点一下「取消映射」就行。',
        note: '映射出来的话术，正文还是跟着团队自动更新，导出个人备份时不会把团队内容带出去。',
      };
    case 'cloud-copy-override':
      return {
        body: '如果你想把某条团队话术改成自己的版本，点「复制」就会在「我的指令」里多出一条完全独立的副本，正文随便改。如果缩写和原来那条团队话术一样，软件会优先用团队的，你这条旁边会标着「被团队话术覆盖」。',
        note: '遇到重名有两种办法：只想换缩写、内容仍跟团队走，用上一步的「映射」；想用自己改过的内容，把原团队话术这一行的「本机停用」勾上，你复制的那条就会立刻生效。',
      };
    case 'cloud-batch':
      return {
        body: '勾上表头的全选框，或者分别勾几条话术，就能用上方的按钮一次性完成映射、取消映射、复制，或者在本机批量启用、停用。',
        note: '批量点「复制」时，能复制的会一起加进「我的指令」，不支持复制的条目会自动跳过。',
      };
    case 'personal-save-export':
      return {
        body: '在「我的指令」里新建、修改、开关或复制话术，改完马上就生效，不用再点保存。只有在「设置」里改通用选项后，顶部会提示「参数有未保存修改」，记得点保存才会生效。',
        note: '换电脑完整备份选 ZIP（图片会一起打包）；想用表格批量改文字选 Excel；也支持导入旧版 Quicker 的 JSON 文件。团队话术和映射只存在本机，不会跟着个人备份导出去。',
      };
    case 'settings':
      return {
        body: '点顶部的「设置」，可以调整开机自动开始、哪些软件里不要触发展开、候选提示显示几秒、团队话术地址、软件更新和运行记录。',
        note: cloudSubscribed
          ? '以后想再看一遍教程，打开「设置」，在「新手提示」里点「查看交互教程」就行。'
          : '你还没配置团队话术服务器，打开「设置」就能填写。以后想再看本教程，也在「设置」的「新手提示」里点「查看交互教程」。',
      };
  }
}

function setDynamicRole(el: Element | null | undefined, role: 'primary' | 'related') {
  if (!el) return;
  el.setAttribute('data-tutorial-role', role);
  el.setAttribute('data-tutorial-dynamic', 'true');
}

function TutorialDialog({
  mode,
  appVersion,
  lastSeenVersion,
  platform,
  cloudSubscribed,
  onClose,
}: Omit<UpdateTutorialProps, 'open'>) {
  const [forceFull, setForceFull] = useState(false);
  const plan = useMemo(
    () => resolveTutorialSteps({ mode, appVersion, lastSeenVersion, forceFull }),
    [mode, appVersion, lastSeenVersion, forceFull],
  );
  const steps = plan.steps.length > 0 ? plan.steps : plan.fullSteps;
  const isIncrementalMode = plan.isIncremental && !forceFull && plan.steps.length > 0;

  const [stepIndex, setStepIndex] = useState(0);
  const safeIndex = Math.min(stepIndex, Math.max(0, steps.length - 1));
  const currentStep = steps[safeIndex] ?? FALLBACK_STEP;

  const [viewTab, setViewTab] = useState<TutorialViewTab>(() => defaultViewForStep(currentStep.id));
  const [playgroundOpen, setPlaygroundOpen] = useState(() => currentStep.id === 'playground');
  const [theme, setTheme] = useState<'light' | 'dark'>(() =>
    typeof document !== 'undefined' && document.documentElement.dataset.theme === 'dark'
      ? 'dark'
      : 'light',
  );

  // Sandbox interactive state
  const [paused, setPaused] = useState(false);
  const [autostart, setAutostart] = useState(true);
  const [globalEnabled, setGlobalEnabled] = useState(true);
  const [autoListenOnStart, setAutoListenOnStart] = useState(true);
  const [syncMinutes, setSyncMinutes] = useState(2);
  const [syncRevision, setSyncRevision] = useState(12);
  const [lastSuccessAt, setLastSuccessAt] = useState<string | null>(() => new Date().toISOString());
  const [personalRules, setPersonalRules] = useState<TutorialPersonalRule[]>(() => [
    ...INITIAL_PERSONAL_RULES,
  ]);
  const [cloudPhrases, setCloudPhrases] = useState<TutorialCloudPhrase[]>(() => [
    ...INITIAL_CLOUD_PHRASES,
  ]);
  const [mineSearch, setMineSearch] = useState('');
  const [mineGroup, setMineGroup] = useState('全部');
  const [mineSelected, setMineSelected] = useState<string[]>([]);
  const [settingsUnsaved, setSettingsUnsaved] = useState(false);
  const [feedback, setFeedback] = useState('');
  const [domTick, setDomTick] = useState(0);

  const stageRef = useRef<HTMLDivElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const playgroundAnchorRef = useRef<HTMLDivElement>(null);
  const [popoverPos, setPopoverPos] = useState<PopoverPositionResult>(DEFAULT_POPOVER_POS);

  const overridesMap = useMemo(
    () => computeTutorialOverrides(personalRules, cloudPhrases),
    [personalRules, cloudPhrases],
  );

  const sandboxCloudState = useMemo(
    () =>
      buildTutorialCloudState(personalRules, cloudPhrases, {
        enabled: true,
        baseUrl: 'https://phrases.example.com',
        autoSyncMinutes: syncMinutes,
        revision: syncRevision,
        lastSuccessAt,
      }),
    [personalRules, cloudPhrases, syncMinutes, syncRevision, lastSuccessAt],
  );

  const sandboxCloudView = useMemo<CloudView>(
    () => ({
      status: 'ready',
      state: sandboxCloudState,
      loadError: null,
      pending: null,
    }),
    [sandboxCloudState],
  );

  const goStep = useCallback(
    (nextIndex: number) => {
      const clamped = Math.min(Math.max(0, nextIndex), steps.length - 1);
      const target = steps[clamped] ?? FALLBACK_STEP;
      setStepIndex(clamped);
      setViewTab(defaultViewForStep(target.id));
      setPlaygroundOpen(target.id === 'playground');
      setFeedback('');
    },
    [steps],
  );

  // Keyboard navigation: pause ArrowLeft/ArrowRight when an input/textarea/select is focused.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
      if (isEditableTarget(document.activeElement)) return;
      if (e.key === 'ArrowLeft' && safeIndex > 0) {
        e.preventDefault();
        goStep(safeIndex - 1);
      } else if (e.key === 'ArrowRight' && safeIndex < steps.length - 1) {
        e.preventDefault();
        goStep(safeIndex + 1);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [goStep, safeIndex, steps.length]);

  const recalcPopover = useCallback(() => {
    const stage = stageRef.current;
    const popover = popoverRef.current;
    if (!stage || !popover) return;
    const primary = stage.querySelector<HTMLElement>('[data-tutorial-role="primary"]');
    const related = Array.from(
      stage.querySelectorAll<HTMLElement>('[data-tutorial-role="related"]'),
    );
    const stageRect = stage.getBoundingClientRect();
    const primaryRect = primary?.getBoundingClientRect() ?? {
      left: 0,
      top: 0,
      right: 0,
      bottom: 0,
      width: 0,
      height: 0,
    };
    const popRect = popover.getBoundingClientRect();
    const next = computePopoverPosition({
      stageRect,
      primaryRect,
      relatedRects: related.map((el) => el.getBoundingClientRect()),
      popoverSize: {
        width: popRect.width > 0 ? popRect.width : 344,
        height: popRect.height > 0 ? popRect.height : 220,
      },
      preferredPlacement: currentStep.preferredPlacement,
    });
    setPopoverPos((prev) =>
      prev.left === next.left &&
      prev.top === next.top &&
      prev.placement === next.placement &&
      prev.arrowSide === next.arrowSide &&
      prev.arrowOffset === next.arrowOffset &&
      prev.usedFallback === next.usedFallback
        ? prev
        : next,
    );
  }, [currentStep.preferredPlacement]);

  // Synchronously tag spotlight targets inside real child components (e.g. <CloudPhrases />),
  // then compute the floating popover position.
  useLayoutEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;

    for (const el of Array.from(stage.querySelectorAll('[data-tutorial-dynamic="true"]'))) {
      el.removeAttribute('data-tutorial-role');
      el.removeAttribute('data-tutorial-dynamic');
    }

    if (viewTab === 'team') {
      const tkdzRow = stage
        .querySelector<HTMLInputElement>('input[aria-label="本机停用 tkdz"]')
        ?.closest('tr');
      if (currentStep.id === 'cloud-sync') {
        setDynamicRole(stage.querySelector('.view-switch'), 'related');
        setDynamicRole(stage.querySelector('.cloud-source'), 'related');
      } else if (currentStep.id === 'cloud-map') {
        setDynamicRole(stage.querySelector('.view-switch'), 'related');
        if (tkdzRow) {
          const rowTools = tkdzRow.querySelector('.row-tools');
          const mapBtn = rowTools?.querySelectorAll('button')[1];
          const statusCell = tkdzRow.querySelectorAll('td')[8];
          setDynamicRole(mapBtn, 'primary');
          setDynamicRole(statusCell, 'related');
        }
      } else if (currentStep.id === 'cloud-copy-override') {
        if (tkdzRow) {
          const copyBtn = Array.from(tkdzRow.querySelectorAll('.row-tools button')).find(
            (b) => b.textContent.trim() === '复制',
          );
          const disableBox = tkdzRow.querySelector('input[aria-label="本机停用 tkdz"]');
          const statusCell = tkdzRow.querySelectorAll('td')[8];
          setDynamicRole(copyBtn, 'primary');
          setDynamicRole(disableBox, 'primary');
          setDynamicRole(statusCell, 'related');
        }
      } else if (currentStep.id === 'cloud-batch') {
        const selectAll = stage.querySelector('table.cloud-table thead input[type="checkbox"]');
        const batchBar = stage.querySelector('.batch.cloud-batch');
        const countLabel = batchBar?.querySelector(':scope > span:first-child');
        setDynamicRole(selectAll, 'primary');
        setDynamicRole(batchBar, 'primary');
        setDynamicRole(countLabel, 'related');
        for (const tr of Array.from(stage.querySelectorAll('table.cloud-table tbody tr'))) {
          const cb = tr.querySelector<HTMLInputElement>('td:first-child input[type="checkbox"]');
          if (cb?.checked) setDynamicRole(tr, 'related');
        }
      }
    }

    recalcPopover();
    const ro =
      typeof ResizeObserver !== 'undefined' ? new ResizeObserver(() => recalcPopover()) : null;
    if (ro) ro.observe(stage);
    window.addEventListener('resize', recalcPopover);
    return () => {
      ro?.disconnect();
      window.removeEventListener('resize', recalcPopover);
    };
  }, [
    recalcPopover,
    currentStep.id,
    viewTab,
    playgroundOpen,
    personalRules.length,
    cloudPhrases,
    settingsUnsaved,
    feedback,
    domTick,
  ]);

  const activePersonalCount = personalRules.filter((r) => r.enabled).length;
  const activeCloudCount = cloudPhrases.filter((p) => !p.disabledLocal).length;

  const mapRowsInSandbox = (rows: CloudRow[]): boolean => {
    const ids = new Set(rows.map((r) => r.entry.id));
    const newlyMapped = cloudPhrases.filter((p) => ids.has(p.id) && !p.mapped);
    if (newlyMapped.length === 0) return false;
    setCloudPhrases((prev) => prev.map((p) => (ids.has(p.id) ? { ...p, mapped: true } : p)));
    if (newlyMapped.length === 1) {
      const target = newlyMapped[0];
      if (target) {
        setFeedback(`已把「${target.abbreviation}」放进「我的指令」，右边「状态」那一列变了。`);
      }
    } else {
      setFeedback(`已批量映射 ${newlyMapped.length} 条团队话术到「我的指令」。`);
    }
    return true;
  };

  const unmapIdsInSandbox = (cloudIds: string[]): boolean => {
    const ids = new Set(cloudIds);
    const toUnmap = cloudPhrases.filter((p) => ids.has(p.id) && p.mapped);
    if (toUnmap.length === 0) return false;
    setCloudPhrases((prev) => prev.map((p) => (ids.has(p.id) ? { ...p, mapped: false } : p)));
    if (toUnmap.length === 1) {
      const target = toUnmap[0];
      if (target) setFeedback(`已取消「${target.abbreviation}」的映射，不会再弹确认。`);
    } else {
      setFeedback(`已批量取消 ${toUnmap.length} 条映射。`);
    }
    return true;
  };

  const copyRowsInSandbox = (rows: CloudRow[]): boolean => {
    const ids = new Set(rows.map((r) => r.entry.id));
    const targets = cloudPhrases.filter((p) => ids.has(p.id));
    if (targets.length === 0) return false;
    setPersonalRules((prev) => [
      ...targets.map((t, idx) => ({
        id: `tutorial-copy-${t.id}-${prev.length + idx + 1}`,
        abbreviation: t.abbreviation,
        ignoreCase: t.ignoreCase,
        description: `${t.description}（个人副本）`,
        body: t.body,
        enabled: true,
        origin: 'copied' as const,
      })),
      ...prev,
    ]);
    if (targets.length === 1) {
      const target = targets[0];
      if (target) {
        setFeedback(
          `已复制「${target.abbreviation}」，「我的指令」里多了一条自己的副本；缩写和团队话术一样，所以标出了「被团队话术覆盖」。`,
        );
      }
    } else {
      setFeedback(`已批量复制 ${targets.length} 条团队话术到「我的指令」。`);
    }
    return true;
  };

  const setDisabledInSandbox = (cloudIds: string[], disabled: boolean) => {
    const ids = new Set(cloudIds);
    const affected = cloudPhrases.filter((p) => ids.has(p.id));
    setCloudPhrases((prev) =>
      prev.map((p) => (ids.has(p.id) ? { ...p, disabledLocal: disabled } : p)),
    );
    if (affected.length === 1 && affected[0]) {
      setFeedback(
        disabled
          ? `已在本机停用「${affected[0].abbreviation}」，你复制的同名副本不再被覆盖。`
          : `已恢复本机启用「${affected[0].abbreviation}」。`,
      );
    } else if (affected.length > 1) {
      setFeedback(
        disabled
          ? `已在本机停用 ${affected.length} 条团队话术。`
          : `已恢复本机启用 ${affected.length} 条团队话术。`,
      );
    }
  };

  const triggerSyncInSandbox = () => {
    setSyncRevision((r) => r + 1);
    setLastSuccessAt(new Date().toISOString());
    setFeedback(`已同步，现在是第 ${syncRevision + 1} 版。`);
  };

  const playgroundEntries = useMemo<PlaygroundEntry[]>(() => {
    const list: PlaygroundEntry[] = [];
    for (const p of cloudPhrases) {
      if (p.disabledLocal) continue;
      list.push({
        id: `tutorial-team-${p.id}`,
        abbreviation: p.mapped ? p.mappedAbbreviation : p.abbreviation,
        ignoreCase: p.ignoreCase,
        triggerMode: 'terminator',
        description: p.description,
        previewText: p.body,
        sourceLabel: p.mapped ? '团队映射' : '团队话术',
      });
    }
    for (const r of personalRules) {
      if (!r.enabled || overridesMap.has(r.id)) continue;
      list.push({
        id: `tutorial-mine-${r.id}`,
        abbreviation: r.abbreviation,
        ignoreCase: r.ignoreCase,
        triggerMode: 'terminator',
        description: r.description,
        previewText: r.body,
        sourceLabel: '我的指令',
      });
    }
    return list;
  }, [cloudPhrases, personalRules, overridesMap]);

  const roleFor = (stepIds: readonly TutorialStepId[], role: 'primary' | 'related') =>
    stepIds.includes(currentStep.id) ? role : undefined;

  const stepCopy = getStepCopy(currentStep.id, platform, cloudSubscribed);
  const isLastStep = safeIndex === steps.length - 1;
  const arrowStyle =
    popoverPos.arrowSide === 'top' || popoverPos.arrowSide === 'bottom'
      ? { left: `${popoverPos.arrowOffset}px` }
      : { top: `${popoverPos.arrowOffset}px` };

  const mappedList = cloudPhrases.filter((p) => p.mapped);
  const mineTotalCount = personalRules.length + mappedList.length;
  const mineGroups = ['全部', '默认', ...(mappedList.length > 0 ? ['团队映射'] : [])];
  const mineNeedle = mineSearch.trim().toLowerCase();
  const filteredPersonal = personalRules.filter(
    (r) =>
      (mineGroup === '全部' || mineGroup === '默认') &&
      (!mineNeedle ||
        r.abbreviation.toLowerCase().includes(mineNeedle) ||
        r.description.toLowerCase().includes(mineNeedle)),
  );
  const filteredMappings = mappedList.filter(
    (m) =>
      (mineGroup === '全部' || mineGroup === '团队映射') &&
      (!mineNeedle ||
        m.mappedAbbreviation.toLowerCase().includes(mineNeedle) ||
        m.description.toLowerCase().includes(mineNeedle)),
  );
  const mineRowKeys = [
    ...filteredMappings.map((m) => `map:${m.id}`),
    ...filteredPersonal.map((r) => `rule:${r.id}`),
  ];

  const viewSwitch = (
    <div
      className="view-switch"
      role="tablist"
      aria-label="指令列表"
      data-tutorial-role={roleFor(['cloud-sync'], 'related')}
    >
      <button
        type="button"
        role="tab"
        aria-selected={viewTab === 'mine'}
        className={viewTab === 'mine' ? 'active' : ''}
        onClick={() => setViewTab('mine')}
      >
        我的指令 <small>{mineTotalCount}</small>
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={viewTab === 'team'}
        className={viewTab === 'team' ? 'active' : ''}
        onClick={() => setViewTab('team')}
      >
        团队话术 <small>{cloudPhrases.length}</small>
      </button>
    </div>
  );

  return (
    <Modal
      className="overlay tutorial-fullscreen"
      onClose={() => onClose(true)}
      title="交互式使用教程"
    >
      <div
        ref={stageRef}
        className="app tutorial-stage has-spotlight"
        data-step-id={currentStep.id}
        data-theme={theme}
      >
        {/* Real Main Window Header (1:1 aligned with src/App.tsx) */}
        <header>
          <div className="header-status">
            <span role="status" data-tutorial-role={roleFor(['listen-status'], 'related')}>
              <span aria-hidden="true" className={`dot ${paused ? 'paused' : ''}`} />
              {paused ? '引擎已暂停' : '引擎运行中'}
            </span>
            <button
              type="button"
              data-tutorial-role={roleFor(['listen-status'], 'primary')}
              onClick={() => {
                setPaused((prev) => !prev);
                setFeedback(
                  paused
                    ? '已恢复监听：圆点变回绿色，显示「引擎运行中」。'
                    : '已暂停监听：圆点变成黄色，显示「引擎已暂停」。',
                );
              }}
            >
              {paused ? '恢复监听' : '暂停监听'}
            </button>
          </div>
          {settingsUnsaved && viewTab !== 'settings' && (
            <span
              className="revision"
              data-tutorial-role={roleFor(['personal-save-export'], 'related')}
            >
              参数有未保存修改
            </span>
          )}
          <div className="header-sync" data-tutorial-role={roleFor(['cloud-sync'], 'primary')}>
            <select
              className="header-sync-interval"
              aria-label="选择同步间隔"
              title="选择同步间隔"
              value={syncMinutes}
              onChange={(e) => {
                const next = Number(e.target.value);
                setSyncMinutes(next);
                setFeedback(`同步频率已改成「${autoSyncLabel(next)}」。`);
              }}
            >
              {AUTO_SYNC_MINUTES.map((m) => (
                <option key={m} value={m}>
                  {autoSyncLabel(m)}
                </option>
              ))}
            </select>
            <button type="button" className="header-sync-button" onClick={triggerSyncInSandbox}>
              立即同步
            </button>
          </div>
          <button
            type="button"
            className={`settings-toggle${viewTab === 'settings' ? ' active' : ''}`}
            aria-pressed={viewTab === 'settings'}
            data-tutorial-role={roleFor(['settings'], 'primary')}
            onClick={() => {
              setViewTab((prev) => (prev === 'settings' ? 'mine' : 'settings'));
              setFeedback('这里就是「设置」，教程可以在「新手提示」里重看。');
            }}
          >
            <span aria-hidden="true" className="settings-icon" />
            设置
          </button>
          <div className="playground-anchor" ref={playgroundAnchorRef}>
            <button
              type="button"
              className={`playground-toggle${playgroundOpen ? ' active' : ''}`}
              aria-expanded={playgroundOpen}
              data-tutorial-role={roleFor(['playground'], 'related')}
              onClick={() => setPlaygroundOpen((v) => !v)}
            >
              <span aria-hidden="true" className="playground-icon" />
              Playground
            </button>
            {playgroundOpen && (
              <Playground
                entries={playgroundEntries}
                platform={platform}
                paused={paused}
                anchorRef={playgroundAnchorRef}
                onClose={() => setPlaygroundOpen(false)}
                onExpand={(entry) =>
                  setFeedback(
                    `成功了：输入「${entry.abbreviation}」再按触发键，就自动变成了完整内容。`,
                  )
                }
                inputTutorialRole={roleFor(['playground'], 'primary')}
                hintTutorialRole={roleFor(['playground'], 'related')}
              />
            )}
          </div>
          <span
            className="header-summary"
            data-tutorial-role={roleFor(['listen-status'], 'related')}
          >
            已启用 {activePersonalCount + activeCloudCount} /{' '}
            {personalRules.length + cloudPhrases.length} 条指令
          </span>
          <label className="switch startup-toggle">
            <input
              type="checkbox"
              checked={autostart}
              onChange={(e) => {
                setAutostart(e.target.checked);
                setFeedback(
                  e.target.checked
                    ? '已开启「开机时启动」（练习，不会真的改）。'
                    : '已关闭「开机时启动」（练习，不会真的改）。',
                );
              }}
            />
            <span />
            开机时启动
          </label>
          <button
            type="button"
            className={`theme-toggle ${theme}`}
            onClick={() => setTheme((prev) => (prev === 'dark' ? 'light' : 'dark'))}
            aria-label={theme === 'dark' ? '切换到白天模式' : '切换到暗黑模式'}
          >
            <span aria-hidden="true" className="theme-icon" />
          </button>
        </header>

        {/* Real Team Phrases View (<CloudPhrases />) */}
        {viewTab === 'team' && (
          <div
            className="workspace"
            onChange={() => {
              setDomTick((n) => n + 1);
            }}
          >
            {viewSwitch}
            <CloudPhrases
              view={sandboxCloudView}
              platform={platform}
              terminators={DEFAULT_TERMINATORS}
              ruleName={(id) => personalRules.find((r) => r.id === id)?.abbreviation ?? id}
              canMap={true}
              canCopy={true}
              onMap={mapRowsInSandbox}
              onUnmap={unmapIdsInSandbox}
              onCopy={copyRowsInSandbox}
              onSync={triggerSyncInSandbox}
              onSetDisabled={setDisabledInSandbox}
              onRetry={() => setFeedback('已重新读取。')}
              onOpenSettings={() => setViewTab('settings')}
            />
            {currentStep.id === 'cloud-copy-override' && (
              <div
                className="tutorial-mine-sync-strip"
                data-tutorial-role={roleFor(['cloud-copy-override'], 'related')}
              >
                <div className="tutorial-mine-sync-head">
                  <span>「我的指令」实时联动预览（共 {mineTotalCount} 条）</span>
                  <small className="muted">
                    复制生成的个人副本可自由编辑正文；若与团队话术同名将标出覆盖提示
                  </small>
                </div>
                <div className="tutorial-mine-sync-items">
                  {personalRules.map((rule) => {
                    const overriddenBy = overridesMap.get(rule.id);
                    return (
                      <div key={rule.id} className="tutorial-mine-sync-row">
                        <strong>{rule.abbreviation}</strong>
                        <span className="markers">
                          {rule.ignoreCase && <i>Aa</i>}
                          {rule.origin === 'copied' && <i>个人副本</i>}
                          {overriddenBy && overriddenBy.length > 0 && (
                            <i className="cloud-overridden">被团队话术覆盖</i>
                          )}
                        </span>
                        <span className="muted">{rule.description}</span>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}
          </div>
        )}

        {/* Real Personal Rules View (1:1 aligned with src/App.tsx) */}
        {viewTab === 'mine' && (
          <div className="workspace">
            {viewSwitch}
            <div className="panel">
              <div
                className="toolbar"
                data-tutorial-role={roleFor(['personal-save-export'], 'primary')}
              >
                <label className="switch">
                  <input
                    type="checkbox"
                    checked={globalEnabled}
                    onChange={(e) => {
                      setGlobalEnabled(e.target.checked);
                      setFeedback(
                        e.target.checked
                          ? '总开关已立即生效。'
                          : '已关闭总开关（练习，不会真的改）。',
                      );
                    }}
                  />
                  <span />
                  启用文本指令
                </label>
                <input
                  className="search"
                  aria-label="搜索指令"
                  placeholder="搜索缩写、说明或分组…"
                  value={mineSearch}
                  onChange={(e) => setMineSearch(e.target.value)}
                />
                <button
                  type="button"
                  className="primary"
                  onClick={() => setFeedback('新建的指令保存后马上就能用，不用再点别的。')}
                >
                  ＋ 添加指令
                </button>
                <button
                  type="button"
                  onClick={() =>
                    setFeedback('可以导入 ZIP 备份包（含图片）、Excel 表格和旧版 Quicker 的 JSON。')
                  }
                >
                  导入
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setSettingsUnsaved((v) => !v);
                    setFeedback(
                      settingsUnsaved
                        ? '已保存设置。'
                        : '改了设置还没保存，顶部出现了「参数有未保存修改」。',
                    );
                  }}
                >
                  导出 ▾
                </button>
              </div>
              <div className="list-bar">
                <div className="group-tabs">
                  {mineGroups.map((g) => (
                    <button
                      key={g}
                      type="button"
                      className={mineGroup === g ? 'active' : ''}
                      onClick={() => setMineGroup(g)}
                    >
                      {g}
                      <small>
                        {g === '全部'
                          ? mineTotalCount
                          : g === '团队映射'
                            ? mappedList.length
                            : personalRules.length}
                      </small>
                    </button>
                  ))}
                </div>
                <div className="batch">
                  <span>
                    共 {mineTotalCount} 条 · 已选 {mineSelected.length} 条
                  </span>
                  <button type="button" disabled={mineSelected.length === 0}>
                    启用
                  </button>
                  <button type="button" disabled={mineSelected.length === 0}>
                    停用
                  </button>
                  <button type="button" disabled={mineSelected.length === 0}>
                    移至分组
                  </button>
                  <button type="button" className="danger" disabled={mineSelected.length === 0}>
                    删除
                  </button>
                </div>
              </div>
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>
                        <input
                          aria-label="全选"
                          type="checkbox"
                          checked={
                            mineRowKeys.length > 0 &&
                            mineRowKeys.every((k) => mineSelected.includes(k))
                          }
                          onChange={(e) => setMineSelected(e.target.checked ? mineRowKeys : [])}
                        />
                      </th>
                      <th>缩写词</th>
                      <th>触发字符</th>
                      <th>说明</th>
                      <th>分组</th>
                      <th>操作类型</th>
                      <th>摘要</th>
                      <th>停用</th>
                      <th>操作</th>
                    </tr>
                  </thead>
                  <tbody>
                    {filteredMappings.map((m) => {
                      const key = `map:${m.id}`;
                      return (
                        <tr key={key} className={m.disabledLocal ? 'disabled-row' : ''}>
                          <td>
                            <input
                              type="checkbox"
                              aria-label={`选择 ${m.mappedAbbreviation}`}
                              checked={mineSelected.includes(key)}
                              onChange={(e) =>
                                setMineSelected((prev) =>
                                  e.target.checked ? [...prev, key] : prev.filter((x) => x !== key),
                                )
                              }
                            />
                          </td>
                          <td>
                            <strong>{m.mappedAbbreviation}</strong>
                            <span className="markers">
                              {m.ignoreCase && <i>Aa</i>}
                              <i className="cloud-mapped">团队映射</i>
                            </span>
                          </td>
                          <td>
                            <TerminatorList keys={DEFAULT_TERMINATORS} platform={platform} />
                            <small className="muted inline-note">继承</small>
                          </td>
                          <td>{m.description}</td>
                          <td>团队映射</td>
                          <td>发送文本</td>
                          <td className="summary">{m.body}</td>
                          <td>
                            <input
                              type="checkbox"
                              aria-label={`停用 ${m.mappedAbbreviation}`}
                              checked={m.disabledLocal}
                              onChange={() => setDisabledInSandbox([m.id], !m.disabledLocal)}
                            />
                          </td>
                          <td className="row-tools">
                            <button type="button">编辑</button>
                            <button
                              type="button"
                              className="danger"
                              onClick={() => unmapIdsInSandbox([m.id])}
                            >
                              取消映射
                            </button>
                          </td>
                        </tr>
                      );
                    })}
                    {filteredPersonal.map((rule) => {
                      const key = `rule:${rule.id}`;
                      const overriddenBy = overridesMap.get(rule.id);
                      return (
                        <tr key={key} className={!rule.enabled ? 'disabled-row' : ''}>
                          <td>
                            <input
                              type="checkbox"
                              aria-label={`选择 ${rule.abbreviation}`}
                              checked={mineSelected.includes(key)}
                              onChange={(e) =>
                                setMineSelected((prev) =>
                                  e.target.checked ? [...prev, key] : prev.filter((x) => x !== key),
                                )
                              }
                            />
                          </td>
                          <td>
                            <strong>{rule.abbreviation}</strong>
                            <span className="markers">
                              {rule.ignoreCase && <i>Aa</i>}
                              {overriddenBy && overriddenBy.length > 0 && (
                                <i className="cloud-overridden">被团队话术覆盖</i>
                              )}
                            </span>
                          </td>
                          <td>
                            <TerminatorList keys={DEFAULT_TERMINATORS} platform={platform} />
                            <small className="muted inline-note">继承</small>
                          </td>
                          <td>{rule.description}</td>
                          <td>默认</td>
                          <td>发送文本</td>
                          <td className="summary">{rule.body}</td>
                          <td>
                            <input
                              type="checkbox"
                              aria-label={`停用 ${rule.abbreviation}`}
                              checked={!rule.enabled}
                              onChange={() =>
                                setPersonalRules((prev) =>
                                  prev.map((r) =>
                                    r.id === rule.id ? { ...r, enabled: !r.enabled } : r,
                                  ),
                                )
                              }
                            />
                          </td>
                          <td className="row-tools">
                            <button type="button">编辑</button>
                            <button type="button" className="danger">
                              删除
                            </button>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        )}

        {/* Real Settings View (1:1 aligned with src/App.tsx) */}
        {viewTab === 'settings' && (
          <section className="settings">
            <div className="settings-head">
              <button type="button" className="back" onClick={() => setViewTab('mine')}>
                返回
              </button>
              <h2>设置</h2>
              {settingsUnsaved && <span className="revision">参数有未保存修改</span>}
            </div>
            <h3>参数</h3>
            <fieldset
              className="settings-fields"
              data-tutorial-role={roleFor(['settings'], 'related')}
            >
              <label className="field">
                <span>黑名单程序</span>
                <textarea rows={2} readOnly value={'1password.exe\nkeepassxc.exe'} />
              </label>
            </fieldset>
            <div className="section-line">
              <label>
                <input
                  type="checkbox"
                  checked={autoListenOnStart}
                  onChange={(e) => setAutoListenOnStart(e.target.checked)}
                />
                启动时自动开始监听
              </label>
            </div>
            <button
              type="button"
              className="primary"
              onClick={() => {
                setSettingsUnsaved(false);
                setFeedback('设置已保存并马上生效');
              }}
            >
              保存参数设置
            </button>
            <div className="update-card" data-tutorial-role={roleFor(['settings'], 'related')}>
              <div className="update-head">
                <strong>新手提示 &amp; 交互教程</strong>
                <button type="button" onClick={() => setFeedback('随时可以在这里重看教程。')}>
                  查看交互教程
                </button>
              </div>
              <p className="muted">
                候选提示默认停留 3 秒；团队话术默认每 2 分钟同步一次，可在顶栏快捷切换。
              </p>
            </div>
            <div className="update-card" data-tutorial-role={roleFor(['settings'], 'related')}>
              <div className="update-head">
                <strong>团队话术服务器与同步</strong>
                <span>{cloudSubscribed ? '已开启订阅' : '未订阅（可在此配置）'}</span>
              </div>
              <p className="muted">
                服务器：https://phrases.example.com · 自动更新频率：
                {autoSyncLabel(syncMinutes)}
              </p>
            </div>
          </section>
        )}

        {/* Real Footer (1:1 aligned with src/App.tsx) */}
        <footer>
          <span className="status-text" aria-live="polite">
            {feedback || '练习模式：这里随便点，都不会改动你自己的话术'}
          </span>
        </footer>

        {/* Floating Popover with Embedded Navigation Controls */}
        <aside
          ref={popoverRef}
          className="tutorial-popover"
          aria-live="polite"
          style={{ left: `${popoverPos.left}px`, top: `${popoverPos.top}px` }}
        >
          <span
            className="tutorial-arrow"
            data-side={popoverPos.arrowSide}
            style={arrowStyle}
            aria-hidden="true"
          />
          <div className="tutorial-popover-meta">
            <div className="tutorial-popover-badges">
              <span className="tutorial-mode-badge">
                {isIncrementalMode ? `v${appVersion} 新功能` : '新手教程'}
              </span>
              <span>
                第 {safeIndex + 1} / {steps.length} 步
              </span>
            </div>
            <div className="tutorial-popover-meta-right">
              {isIncrementalMode && (
                <button
                  type="button"
                  className="tutorial-full-switch"
                  onClick={() => {
                    setForceFull(true);
                    setStepIndex(0);
                    setViewTab(defaultViewForStep(plan.fullSteps[0]?.id ?? 'listen-status'));
                    setFeedback('');
                  }}
                >
                  查看完整教程
                </button>
              )}
              <button
                type="button"
                className="tutorial-close-x"
                aria-label="关闭教程"
                onClick={() => onClose(true)}
              >
                ×
              </button>
            </div>
          </div>
          <h4 className="tutorial-popover-title">{currentStep.title}</h4>
          <p className="tutorial-popover-body">{stepCopy.body}</p>
          <p className="tutorial-popover-note">{stepCopy.note}</p>
          {feedback && <p className="tutorial-feedback">{feedback}</p>}
          <div className="tutorial-popover-actions">
            <button type="button" onClick={() => onClose(true)}>
              跳过
            </button>
            <div className="tutorial-popover-nav">
              <button
                type="button"
                disabled={safeIndex === 0}
                onClick={() => goStep(safeIndex - 1)}
              >
                上一步
              </button>
              {isLastStep ? (
                <button type="button" className="primary" onClick={() => onClose(true)}>
                  完成
                </button>
              ) : (
                <button type="button" className="primary" onClick={() => goStep(safeIndex + 1)}>
                  下一步
                </button>
              )}
            </div>
          </div>
        </aside>
      </div>
    </Modal>
  );
}

export default function UpdateTutorial(props: UpdateTutorialProps) {
  if (!props.open) return null;
  return <TutorialDialog {...props} />;
}
