// @vitest-environment jsdom
import { act, useRef } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import { useRowWindow } from './useRowWindow';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function Harness({ total }: { total: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const win = useRowWindow(total, ref, { rowHeight: 34, overscan: 16, threshold: 200 });
  return (
    <div ref={ref} style={{ height: 340, overflow: 'auto' }}>
      <table>
        <tbody>
          {win.topHeight > 0 && (
            <tr aria-hidden="true" className="virtual-spacer">
              <td style={{ height: win.topHeight }} />
            </tr>
          )}
          {Array.from({ length: win.end - win.start }, (_, idx) => (
            <tr key={win.start + idx}>
              <td>{win.start + idx}</td>
            </tr>
          ))}
          {win.bottomHeight > 0 && (
            <tr aria-hidden="true" className="virtual-spacer">
              <td style={{ height: win.bottomHeight }} />
            </tr>
          )}
        </tbody>
      </table>
    </div>
  );
}

describe('useRowWindow', () => {
  it('renders all rows unchanged when totalRows <= 200', () => {
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => {
      root.render(<Harness total={200} />);
    });
    expect(host.querySelectorAll('tbody tr')).toHaveLength(200);
    expect(host.querySelector('.virtual-spacer')).toBeNull();
    act(() => root.unmount());
  });

  it('slices rows with virtual-spacer when totalRows > 200', () => {
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => {
      root.render(<Harness total={2000} />);
    });
    const rows = host.querySelectorAll('tbody tr');
    expect(rows.length).toBeLessThan(60);
    expect(host.querySelectorAll('.virtual-spacer')).toHaveLength(1);
    act(() => root.unmount());
  });
});
