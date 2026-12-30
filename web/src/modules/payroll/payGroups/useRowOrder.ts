import { type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from 'react';

/** Less than this is a press of the button, not a pull. */
const PULL_PX = 6;

/**
 * Pulling a row of a list to another place, with a mouse or a finger. The list stays as it is until the row is let go
 * (`to` = where it would stand), so nothing jumps under the finger; Escape puts it back.
 */
export function useRowOrder(onMove: (from: number, to: number) => void) {
  const list = useRef<HTMLUListElement>(null);
  const [pull, setPull] = useState<{ from: number; to: number } | null>(null);
  const stop = useRef<(() => void) | null>(null);
  /** The press that follows a pull is part of it. */
  const pulled = useRef(false);

  useEffect(() => () => stop.current?.(), []);

  function start(event: ReactPointerEvent, from: number) {
    if (event.button !== 0) return;
    const { pointerId, clientY: startY } = event;
    pulled.current = false;
    let to = from;
    const placeAt = (y: number) =>
      [...(list.current?.children ?? [])].filter((row, index) => {
        const box = row.getBoundingClientRect();
        return index !== from && box.top + box.height / 2 < y;
      }).length;
    const move = (next: PointerEvent) => {
      if (next.pointerId !== pointerId || (!pulled.current && Math.abs(next.clientY - startY) < PULL_PX)) return;
      pulled.current = true;
      to = placeAt(next.clientY);
      setPull({ from, to });
    };
    const end = () => {
      stop.current?.();
      if (pulled.current && to !== from) onMove(from, to);
    };
    const cancel = () => stop.current?.();
    const key = (next: KeyboardEvent) => (next.key === 'Escape' ? cancel() : undefined);
    stop.current?.();
    stop.current = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', end);
      window.removeEventListener('pointercancel', cancel);
      window.removeEventListener('keydown', key);
      stop.current = null;
      setPull(null);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', end);
    window.addEventListener('pointercancel', cancel);
    window.addEventListener('keydown', key);
  }

  /** Where the pulled row would come in, seen from the row at `index`. */
  const lineAt = (index: number): 'before' | 'after' | null =>
    !pull || pull.to === pull.from || index !== pull.to ? null : pull.to < pull.from ? 'before' : 'after';

  return { list, start, pulling: pull?.from ?? null, lineAt, wasPulled: () => pulled.current };
}
