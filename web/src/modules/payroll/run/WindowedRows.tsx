import { Fragment, type ReactNode, type SyntheticEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { flushSync } from 'react-dom';

declare module 'react' {
  interface CSSProperties {
    '--row-room'?: string;
  }
}

/** Up to here every row is on the page; a longer table has only those around the ones in view (T-0278 S8). */
export const ALL_ROWS = 60;
/** Rows ready above and below the frame, and how many come and go at once. */
const SPARE = 8;
const STEP = 4;
/** The height of a row until one is measured. */
const FIRST_GUESS = 65;

export interface RowProps {
  /** The place of the row among all of them, for a screen reader; only when some are left out. */
  'aria-rowindex'?: number;
  'data-row'?: string;
}

/**
 * The body of a table that scrolls inside a frame (`data-bounded`). With more than {@link ALL_ROWS} rows, each with some
 * fifty cells, only the rows near the ones in view are made; the space of the others is kept, so the scroll bar tells the
 * truth. The row that has, or last had, the focus always stays, and on paper all of them are there. Column widths only
 * grow while the rows change, so that nothing moves sideways under the hand.
 */
export function WindowedRows<Row>({
  rows,
  idOf,
  start,
  headRows,
  columnKey,
  children,
}: {
  rows: readonly Row[];
  idOf: (row: Row) => string;
  /** The first row to have in view. */
  start: number;
  /** Rows of the head, which count for a screen reader too. */
  headRows: number;
  /** Another set of columns: their widths start afresh. */
  columnKey: string;
  children: (row: Row, props: RowProps) => ReactNode;
}) {
  const body = useRef<HTMLTableSectionElement>(null);
  const height = useRef(FIRST_GUESS);
  const [range, setRange] = useState(() => ({ from: Math.max(0, start - SPARE), to: Math.max(0, start) + ALL_ROWS / 2 }));
  const [printing, setPrinting] = useState(false);
  const [held, setHeld] = useState<string | null>(null);
  const cut = rows.length > ALL_ROWS && !printing;

  useLayoutEffect(() => {
    const frame = body.current?.closest<HTMLElement>('[data-bounded]');
    if (!cut || !frame) return;
    const follow = () => {
      height.current = body.current?.querySelector<HTMLElement>('tr[data-row]')?.offsetHeight || height.current;
      if (frame.clientHeight === 0) return;
      const first = Math.min(rows.length - 1, Math.floor(frame.scrollTop / height.current));
      const from = Math.max(0, Math.floor((first - SPARE) / STEP) * STEP);
      const to = Math.ceil((first + frame.clientHeight / height.current + SPARE) / STEP) * STEP;
      setRange((prev) => (prev.from === from && prev.to === to ? prev : { from, to }));
    };
    // Somebody comes back to a row: it is brought into view first, by the table itself.
    if (frame.scrollTop > 0) follow();
    frame.addEventListener('scroll', follow, { passive: true });
    window.addEventListener('resize', follow);
    return () => {
      frame.removeEventListener('scroll', follow);
      window.removeEventListener('resize', follow);
    };
  }, [cut, rows.length]);

  useEffect(() => {
    const before = () => flushSync(() => setPrinting(true));
    const after = () => setPrinting(false);
    window.addEventListener('beforeprint', before);
    window.addEventListener('afterprint', after);
    return () => {
      window.removeEventListener('beforeprint', before);
      window.removeEventListener('afterprint', after);
    };
  }, []);

  const widths = useRef<{ key: string; frame: number }>({ key: '', frame: 0 });
  useLayoutEffect(() => {
    const table = body.current?.closest('table');
    const heads = [...(table?.tHead?.rows[headRows - 1]?.cells ?? [])];
    const frame = body.current?.closest<HTMLElement>('[data-bounded]')?.clientWidth ?? 0;
    if (!cut || widths.current.key !== columnKey || widths.current.frame !== frame) heads.forEach((head) => head.style.removeProperty('min-width'));
    widths.current = { key: columnKey, frame };
    if (!cut || !table || table.offsetWidth <= frame) return;
    // Read all, then write all.
    const now = heads.map((head) => head.getBoundingClientRect().width);
    heads.forEach((head, index) => (head.style.minWidth = `${now[index]}px`));
  }, [cut, columnKey, headRows, range]);

  /** While only the place changes (scrolling), a row that stays is not made again. */
  // eslint-disable-next-line react-hooks/exhaustive-deps -- another table is made of other rows
  const made = useMemo(() => new Map<string, ReactNode>(), [children, rows]);

  if (!cut) return <tbody ref={body}>{rows.map((row) => <Fragment key={idOf(row)}>{children(row, {})}</Fragment>)}</tbody>;

  const from = Math.min(range.from, Math.max(0, rows.length - STEP));
  const to = Math.min(rows.length, Math.max(range.to, from + STEP));
  const kept = held === null ? -1 : rows.findIndex((row) => idOf(row) === held);
  const places = Array.from({ length: to - from }, (_, index) => from + index);
  if (kept >= 0 && kept < from) places.unshift(kept);
  if (kept >= to) places.push(kept);
  const onFocusCapture = (event: SyntheticEvent) => setHeld((event.target as HTMLElement).closest('tr')?.dataset.row ?? null);
  return (
    <tbody ref={body} onFocusCapture={onFocusCapture}>
      {places.map((place, index) => {
        const row = rows[place]!;
        const id = idOf(row);
        if (!made.has(id)) made.set(id, children(row, { 'aria-rowindex': place + headRows + 1, 'data-row': id }));
        return (
          <Fragment key={id}>
            <Space rows={place - (index === 0 ? 0 : places[index - 1]! + 1)} height={height.current} />
            {made.get(id)}
          </Fragment>
        );
      })}
      <Space rows={rows.length - 1 - places.at(-1)!} height={height.current} />
    </tbody>
  );
}

/** The room of rows that are not made now. */
function Space({ rows, height }: { rows: number; height: number }) {
  if (rows <= 0) return null;
  return (
    <tr aria-hidden="true">
      <td className="h-(--row-room)" style={{ '--row-room': `${rows * height}px` }} />
    </tr>
  );
}
