import type { CloudMappingEntry, CloudRuleEntry, CloudState } from '../ipc/types';
import { overridingPhrases } from './cloud';
import { compareSemver, parseSemver } from './update';

export const TUTORIAL_STORAGE_KEY = 'quicktext.tutorial.seen-version';

export type TutorialMode = 'auto' | 'manual';

export type TutorialStepId =
  | 'listen-status'
  | 'playground'
  | 'cloud-sync'
  | 'cloud-map'
  | 'cloud-copy-override'
  | 'cloud-batch'
  | 'personal-save-export'
  | 'settings';

export type PopoverPlacement = 'bottom' | 'top' | 'left' | 'right';

export interface TutorialStep {
  id: TutorialStepId;
  title: string;
  introducedIn: string;
  preferredPlacement: PopoverPlacement;
}

export interface ResolveTutorialStepsOptions {
  mode: TutorialMode;
  appVersion: string;
  lastSeenVersion: string | null | undefined;
  forceFull?: boolean;
}

export interface ResolvedTutorialPlan {
  steps: TutorialStep[];
  isIncremental: boolean;
  fullSteps: TutorialStep[];
}

export interface ShouldAutoOpenTutorialOptions {
  ready: boolean;
  safeMode: unknown;
  hasOpenModal?: boolean;
  appVersion: string | null | undefined;
  lastSeenVersion: string | null | undefined;
}

export interface RectLike {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export interface ComputePopoverPositionInput {
  stageRect: RectLike;
  primaryRect: RectLike;
  relatedRects?: readonly RectLike[];
  popoverSize: { width: number; height: number };
  preferredPlacement?: PopoverPlacement;
  gap?: number;
  padding?: number;
}

export interface PopoverPositionResult {
  left: number;
  top: number;
  placement: PopoverPlacement;
  arrowSide: PopoverPlacement;
  arrowOffset: number;
  usedFallback: boolean;
}

export const TUTORIAL_STEPS: readonly TutorialStep[] = [
  {
    id: 'listen-status',
    title: '看左上角，确认是不是开着',
    introducedIn: '0.7.0',
    preferredPlacement: 'bottom',
  },
  {
    id: 'cloud-sync',
    title: '让团队话术自动更新',
    introducedIn: '0.7.3',
    preferredPlacement: 'bottom',
  },
  {
    id: 'cloud-map',
    title: '用「映射」换一个自己顺手的缩写',
    introducedIn: '0.7.3',
    preferredPlacement: 'left',
  },
  {
    id: 'cloud-copy-override',
    title: '想改内容就「复制」，重名了怎么办',
    introducedIn: '0.7.3',
    preferredPlacement: 'left',
  },
  {
    id: 'cloud-batch',
    title: '一次处理多条话术',
    introducedIn: '0.7.3',
    preferredPlacement: 'bottom',
  },
  {
    id: 'personal-save-export',
    title: '改完什么时候生效，以及怎么备份',
    introducedIn: '0.7.3',
    preferredPlacement: 'bottom',
  },
  {
    id: 'settings',
    title: '常用选项和重看教程都在「设置」里',
    introducedIn: '0.7.0',
    preferredPlacement: 'left',
  },
  {
    id: 'playground',
    title: '在 Playground 里试打一次',
    introducedIn: '0.7.3',
    preferredPlacement: 'bottom',
  },
];

export function readFallbackSeenVersion(): string | null {
  try {
    if (typeof window === 'undefined') return null;
    const raw = window.localStorage.getItem(TUTORIAL_STORAGE_KEY);
    const trimmed = raw?.trim() ?? '';
    return trimmed === '' ? null : trimmed;
  } catch {
    return null;
  }
}

export function writeFallbackSeenVersion(version: string): void {
  const trimmed = version.trim();
  if (!trimmed) return;
  try {
    if (typeof window === 'undefined') return;
    window.localStorage.setItem(TUTORIAL_STORAGE_KEY, trimmed);
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

export function resolveTutorialSteps(options: ResolveTutorialStepsOptions): ResolvedTutorialPlan {
  const fullSteps = [...TUTORIAL_STEPS];
  const seen = options.lastSeenVersion?.trim() ?? '';
  const current = options.appVersion.trim();

  if (options.mode === 'manual' || options.forceFull || !seen || !parseSemver(seen)) {
    return { steps: fullSteps, isIncremental: false, fullSteps };
  }

  if (!current || !parseSemver(current) || compareSemver(seen, current) >= 0) {
    return { steps: [], isIncremental: true, fullSteps };
  }

  const seenIds = new Set<TutorialStepId>();
  const incremental: TutorialStep[] = [];
  for (const step of fullSteps) {
    if (
      !seenIds.has(step.id) &&
      compareSemver(step.introducedIn, seen) > 0 &&
      compareSemver(step.introducedIn, current) <= 0
    ) {
      seenIds.add(step.id);
      incremental.push(step);
    }
  }
  return { steps: incremental, isIncremental: true, fullSteps };
}

export function shouldAutoOpenTutorial(options: ShouldAutoOpenTutorialOptions): boolean {
  if (!options.ready || options.safeMode !== null || options.hasOpenModal) return false;
  const current = options.appVersion?.trim() ?? '';
  if (!current) return false;
  const effectiveSeen =
    options.lastSeenVersion !== undefined ? options.lastSeenVersion : readFallbackSeenVersion();
  if (effectiveSeen === current) return false;
  const plan = resolveTutorialSteps({
    mode: 'auto',
    appVersion: current,
    lastSeenVersion: effectiveSeen,
  });
  return plan.steps.length > 0;
}

const ALL_PLACEMENTS: readonly PopoverPlacement[] = ['bottom', 'top', 'left', 'right'];

function oppositePlacement(placement: PopoverPlacement): PopoverPlacement {
  switch (placement) {
    case 'bottom':
      return 'top';
    case 'top':
      return 'bottom';
    case 'left':
      return 'right';
    case 'right':
      return 'left';
  }
}

function clamp(value: number, min: number, max: number): number {
  if (max <= min) return min;
  return Math.min(Math.max(value, min), max);
}

function overlapArea(a: RectLike, b: RectLike): number {
  const x = Math.max(0, Math.min(a.right, b.right) - Math.max(a.left, b.left));
  const y = Math.max(0, Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top));
  return x * y;
}

function toStageRelative(rect: RectLike, stageRect: RectLike): RectLike {
  const left = rect.left - stageRect.left;
  const top = rect.top - stageRect.top;
  return {
    left,
    top,
    right: left + rect.width,
    bottom: top + rect.height,
    width: rect.width,
    height: rect.height,
  };
}

function isZeroRect(rect: RectLike): boolean {
  return rect.width <= 0 && rect.height <= 0;
}

export function computePopoverPosition(input: ComputePopoverPositionInput): PopoverPositionResult {
  const gap = input.gap ?? 12;
  const padding = input.padding ?? 12;
  const preferred = input.preferredPlacement ?? 'bottom';
  const popW = Math.max(160, input.popoverSize.width);
  const popH = Math.max(100, input.popoverSize.height);

  if (input.stageRect.width <= 0 || input.stageRect.height <= 0 || isZeroRect(input.primaryRect)) {
    const safeWidth = Math.max(input.stageRect.width, popW + padding * 2);
    const left = Math.max(padding, Math.round((safeWidth - popW) / 2));
    const top = padding;
    return {
      left,
      top,
      placement: preferred,
      arrowSide: oppositePlacement(preferred),
      arrowOffset: Math.round(popW / 2),
      usedFallback: true,
    };
  }

  const stageW = input.stageRect.width;
  const stageH = input.stageRect.height;
  const primary = toStageRelative(input.primaryRect, input.stageRect);
  const related = (input.relatedRects ?? [])
    .filter((r) => !isZeroRect(r))
    .map((r) => toStageRelative(r, input.stageRect));

  const primaryCenterX = primary.left + primary.width / 2;
  const primaryCenterY = primary.top + primary.height / 2;
  const maxLeft = Math.max(padding, stageW - popW - padding);
  const maxTop = Math.max(padding, stageH - popH - padding);

  const candidates = [preferred, ...ALL_PLACEMENTS.filter((p) => p !== preferred)];
  let best: {
    placement: PopoverPlacement;
    left: number;
    top: number;
    score: number;
  } | null = null;

  for (const placement of candidates) {
    let rawLeft = padding;
    let rawTop = padding;
    switch (placement) {
      case 'bottom':
        rawLeft = primaryCenterX - popW / 2;
        rawTop = primary.bottom + gap;
        break;
      case 'top':
        rawLeft = primaryCenterX - popW / 2;
        rawTop = primary.top - popH - gap;
        break;
      case 'left':
        rawLeft = primary.left - popW - gap;
        rawTop = primaryCenterY - popH / 2;
        break;
      case 'right':
        rawLeft = primary.right + gap;
        rawTop = primaryCenterY - popH / 2;
        break;
    }

    const left = Math.round(clamp(rawLeft, padding, maxLeft));
    const top = Math.round(clamp(rawTop, padding, maxTop));
    const popRect: RectLike = {
      left,
      top,
      right: left + popW,
      bottom: top + popH,
      width: popW,
      height: popH,
    };

    const primaryOverlap = overlapArea(popRect, primary);
    const relatedOverlap = related.reduce((sum, r) => sum + overlapArea(popRect, r), 0);
    const clampDistance = Math.abs(left - rawLeft) + Math.abs(top - rawTop);
    const preferencePenalty = placement === preferred ? 0 : 12;
    const score = primaryOverlap * 10000 + relatedOverlap * 100 + clampDistance + preferencePenalty;

    if (!best || score < best.score) {
      best = { placement, left, top, score };
    }
  }

  const chosen = best ?? { placement: preferred, left: padding, top: padding, score: 0 };
  const arrowSide = oppositePlacement(chosen.placement);
  const arrowOffset =
    chosen.placement === 'bottom' || chosen.placement === 'top'
      ? Math.round(clamp(primaryCenterX - chosen.left, 20, popW - 20))
      : Math.round(clamp(primaryCenterY - chosen.top, 20, popH - 20));

  return {
    left: chosen.left,
    top: chosen.top,
    placement: chosen.placement,
    arrowSide,
    arrowOffset,
    usedFallback: false,
  };
}

export interface TutorialPersonalRule {
  id: string;
  abbreviation: string;
  ignoreCase: boolean;
  description: string;
  body: string;
  enabled: boolean;
  origin: 'personal' | 'copied';
}

export interface TutorialCloudPhrase {
  id: string;
  abbreviation: string;
  ignoreCase: boolean;
  description: string;
  group?: string;
  body: string;
  actionType: 'text' | 'html';
  disabledLocal: boolean;
  mapped: boolean;
  mappedAbbreviation: string;
}

export interface BuildTutorialCloudStateOptions {
  enabled?: boolean;
  baseUrl?: string;
  autoSyncMinutes?: number;
  revision?: number;
  lastSuccessAt?: string | null;
}

/**
 * Builds a complete `CloudState` from the tutorial sandbox data so the real `<CloudPhrases />`
 * component and `overridingPhrases` helper can run directly against it.
 */
export function buildTutorialCloudState(
  personalRules: readonly TutorialPersonalRule[],
  cloudPhrases: readonly TutorialCloudPhrase[],
  options: BuildTutorialCloudStateOptions = {},
): CloudState {
  const norm = (abbr: string, ignoreCase: boolean) => (ignoreCase ? abbr.toLowerCase() : abbr);

  const findOverriddenIds = (abbr: string, ignoreCase: boolean): string[] => {
    const key = norm(abbr, ignoreCase);
    return personalRules
      .filter((r) => r.enabled && norm(r.abbreviation, r.ignoreCase || ignoreCase) === key)
      .map((r) => r.id);
  };

  const rules: CloudRuleEntry[] = cloudPhrases.map((p) => {
    const status = p.disabledLocal ? 'disabled_local' : p.mapped ? 'mapped' : 'active';
    return {
      id: p.id,
      status,
      disabled_local: p.disabledLocal,
      mapped: p.mapped,
      overrides: status === 'active' ? findOverriddenIds(p.abbreviation, p.ignoreCase) : [],
      rule: {
        id: `cloud:${p.id}`,
        enabled: true,
        group: p.group ?? '客服',
        description: p.description,
        ignore_case: p.ignoreCase,
        match: { kind: 'literal', value: p.abbreviation },
        trigger_mode: 'terminator',
        terminator: null,
        ime_erasure: null,
        action:
          p.actionType === 'html'
            ? { type: 'html', html: p.body, plain_text: p.body }
            : { type: 'text', method: 'paste', source: { type: 'inline', value: p.body } },
        parameter: { type: 'default_match' },
        notification: { enabled: false, message: '' },
      },
    };
  });

  const mappings: CloudMappingEntry[] = cloudPhrases
    .filter((p) => p.mapped)
    .map((p) => {
      const effectiveAbbr = p.mappedAbbreviation || p.abbreviation;
      const status = p.disabledLocal ? 'disabled' : 'active';
      return {
        status,
        overrides: status === 'active' ? findOverriddenIds(effectiveAbbr, p.ignoreCase) : [],
        mapping: {
          cloud_id: p.id,
          enabled: !p.disabledLocal,
          group: '团队映射',
          description: p.description,
          ignore_case: p.ignoreCase,
          match_value: effectiveAbbr,
          trigger_mode: 'terminator',
          terminator: null,
          ime_erasure: null,
          notification: { enabled: false, message: '' },
        },
      };
    });

  return {
    settings: {
      enabled: options.enabled ?? true,
      base_url: options.baseUrl ?? 'https://phrases.example.com',
      has_key: true,
      auto_sync_minutes: options.autoSyncMinutes ?? 2,
    },
    status: {
      syncing: false,
      last_attempt_at: null,
      last_success_at: options.lastSuccessAt ?? null,
      last_error: null,
      revision: options.revision ?? 12,
      updated_at: null,
      unreadable_count: 0,
    },
    rules,
    mappings,
  };
}

/**
 * Reuses `overridingPhrases` from `src/lib/cloud.ts` to compute which personal rules in the
 * tutorial sandbox are currently suppressed by active team phrases or mappings.
 */
export function computeTutorialOverrides(
  personalRules: readonly TutorialPersonalRule[],
  cloudPhrases: readonly TutorialCloudPhrase[],
): Map<string, string[]> {
  return overridingPhrases(buildTutorialCloudState(personalRules, cloudPhrases));
}
