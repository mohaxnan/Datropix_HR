import { type RefObject, useEffect, useLayoutEffect, useRef } from 'react';

const headsIn = (frame: HTMLElement) => [...frame.querySelectorAll<HTMLElement>('th[data-column]')];
/** How far a head stands from the edge of its frame. */
const offsetIn = (frame: HTMLElement, head: HTMLElement) => head.getBoundingClientRect().left - frame.getBoundingClientRect().left;

/**
 * While columns of a table are still to come (`waiting`), remembers the one in the middle of its frame, and puts it back
 * there when they stand before it: what somebody is reading does not move sideways. A table nobody scrolled stays at its start.
 */
export function useKeptPlace(frameRef: RefObject<HTMLElement | null>, columnKey: string, waiting: boolean): void {
  const place = useRef<{ column: string; offset: number } | null>(null);

  useLayoutEffect(() => {
    const frame = frameRef.current;
    const kept = place.current;
    place.current = null;
    const head = frame && kept ? headsIn(frame).find((one) => one.dataset.column === kept.column) : null;
    if (frame && kept && head) frame.scrollLeft += offsetIn(frame, head) - kept.offset;
  }, [frameRef, columnKey]);

  useEffect(() => {
    const frame = frameRef.current;
    if (!waiting || !frame) return;
    const remember = () => {
      const middle = frame.clientWidth / 2;
      const head = frame.scrollLeft === 0 ? undefined : headsIn(frame).find((one) => offsetIn(frame, one) <= middle && middle < offsetIn(frame, one) + one.offsetWidth);
      place.current = head ? { column: head.dataset.column!, offset: offsetIn(frame, head) } : null;
    };
    remember();
    frame.addEventListener('scroll', remember, { passive: true });
    return () => frame.removeEventListener('scroll', remember);
  }, [frameRef, columnKey, waiting]);
}
