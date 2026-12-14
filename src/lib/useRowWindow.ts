import { useEffect, useState, type RefObject } from 'react';

export interface RowWindowOptions {
  rowHeight?: number;
  overscan?: number;
  threshold?: number;
}

export interface RowWindow {
  virtualized: boolean;
  start: number;
  end: number;
  topHeight: number;
  bottomHeight: number;
}

const DEFAULT_ROW_HEIGHT = 34;
const DEFAULT_OVERSCAN = 16;
const DEFAULT_THRESHOLD = 200;
const FALLBACK_VIEWPORT_HEIGHT = 680;

function computeWindow(
  totalRows: number,
  scrollTop: number,
  clientHeight: number,
  rowHeight: number,
  overscan: number,
  threshold: number,
): RowWindow {
  if (totalRows <= threshold) {
    return {
      virtualized: false,
      start: 0,
      end: totalRows,
      topHeight: 0,
      bottomHeight: 0,
    };
  }
  const viewport = clientHeight > 0 ? clientHeight : FALLBACK_VIEWPORT_HEIGHT;
  const visibleCount = Math.max(1, Math.ceil(viewport / rowHeight));
  const firstVisible = Math.floor(Math.max(0, scrollTop) / rowHeight);
  const start = Math.max(0, Math.min(firstVisible - overscan, Math.max(0, totalRows - 1)));
  const end = Math.min(totalRows, firstVisible + visibleCount + overscan);
  return {
    virtualized: true,
    start,
    end,
    topHeight: start * rowHeight,
    bottomHeight: Math.max(0, (totalRows - end) * rowHeight),
  };
}

/**
 * Lightweight table row windowing hook. Renders all rows unchanged when `totalRows <= threshold`
 * (default 200), and slices rows with top/bottom spacer heights when `totalRows > threshold`.
 */
export function useRowWindow(
  totalRows: number,
  scrollContainerRef: RefObject<HTMLElement | null>,
  options: RowWindowOptions = {},
): RowWindow {
  const rowHeight = options.rowHeight ?? DEFAULT_ROW_HEIGHT;
  const overscan = options.overscan ?? DEFAULT_OVERSCAN;
  const threshold = options.threshold ?? DEFAULT_THRESHOLD;

  const [metrics, setMetrics] = useState<{ scrollTop: number; clientHeight: number }>({
    scrollTop: 0,
    clientHeight: FALLBACK_VIEWPORT_HEIGHT,
  });

  useEffect(() => {
    if (totalRows <= threshold) return;
    const el = scrollContainerRef.current;
    if (!el) return;

    const sync = () => {
      setMetrics((prev) =>
        prev.scrollTop === el.scrollTop && prev.clientHeight === el.clientHeight
          ? prev
          : { scrollTop: el.scrollTop, clientHeight: el.clientHeight },
      );
    };
    sync();
    el.addEventListener('scroll', sync, { passive: true });
    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(sync);
      observer.observe(el);
    } else {
      window.addEventListener('resize', sync);
    }
    return () => {
      el.removeEventListener('scroll', sync);
      if (observer) observer.disconnect();
      else window.removeEventListener('resize', sync);
    };
  }, [scrollContainerRef, totalRows, threshold]);

  return computeWindow(
    totalRows,
    metrics.scrollTop,
    metrics.clientHeight,
    rowHeight,
    overscan,
    threshold,
  );
}
