import { CircleCheckIcon, CircleMinusIcon, ClockAlertIcon } from 'lucide-react';
import { type DependencyList, createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { isoWeekday, saudiTimeOf } from '../timeModel';
import { useDuration } from '../timeUi';
import { useTimeTranslation } from '../useTimeTranslation';
import type { EntityRow } from './sheetEntities';
import { SHEET_MAX, SHEET_PAGE_SIZE } from './sheetApi';
import { type ActionRights, hasMinutes } from './sheetModel';
import type { SheetDayValue, SheetEmployee, SheetItem, SheetKey, TimeSheet } from './sheetTypes';
import { useSheetTranslation } from './useSheetTranslation';

/** "Pay group · legal entity" for the sheet of a pay group, else the legal entity. */
export function useSheetName() {
  const pick = usePick();
  return ({ name_ar, name_en, group }: Pick<EntityRow, 'name_ar' | 'name_en' | 'group'>) => {
    const entity = pick(name_ar, name_en);
    return group ? `${pick(group.name_ar, group.name_en ?? '')} · ${entity}` : entity;
  };
}

// --- shared state of the page --------------------------------------------------------------------

/** The last message; `undo` = the decisions it can take back. Stays until the next action. */
export interface SheetMessage {
  readonly tone: 'success' | 'warning' | 'danger';
  readonly text: string;
  readonly undo?: readonly string[];
}

/** What the caller may do. Apart from the rest because it never changes: rows do not draw again for a message. */
export interface SheetAccess {
  /** Decides rows: the permission AND an open sheet (a confirmed one is read only). */
  readonly canDecide: boolean;
  /** Gives the manager's answers (and does not decide), on an open sheet. */
  readonly canReview: boolean;
  /** Has the permission to manage sheets, whatever the state of this one: files, history, differences. */
  readonly manages: boolean;
  /** Only reviews his team, whatever the state of this sheet. */
  readonly reviews: boolean;
  /** Confirms and reopens. */
  readonly confirms: boolean;
  /** The numbers shown are the confirmed ones. */
  readonly isConfirmed: boolean;
  readonly isOwner: boolean;
  readonly rights: ActionRights;
}

export const SheetAccessContext = createContext<SheetAccess | null>(null);

export function useSheetAccess(): SheetAccess {
  const value = useContext(SheetAccessContext);
  if (!value) throw new Error('useSheetAccess outside the sheet page');
  return value;
}

/** The parts of the page a message can lead to. */
export const SECTION = { decide: 'sheet-decide', differences: 'sheet-differences' } as const;
export type SectionId = (typeof SECTION)[keyof typeof SECTION];

export interface SheetContextValue {
  readonly sheetKey: SheetKey;
  /** Null when the caller's list of sheets did not name it. */
  readonly entityName: string | null;
  readonly sheet: TimeSheet;
  readonly message: SheetMessage | null;
  readonly say: (message: SheetMessage | null) => void;
  readonly undo: (ids: readonly string[]) => Promise<void>;
  readonly undoing: boolean;
  /** The last change on the page; every list except its `source` re-reads its rows quietly. */
  readonly change: { readonly n: number; readonly source: string };
  /**
   * Something was saved: counts are read again, and the other lists. `openDelta` = how many open rows the
   * change should have added; another result means someone else worked on the sheet too.
   */
  readonly changed: (source: string, openDelta?: number) => void;
  readonly openPerson: (employee: SheetEmployee['employee']) => void;
  /** Opens a part of the page and moves the focus to its title. */
  readonly goTo: (section: SectionId) => void;
  readonly jump: { readonly n: number; readonly section: SectionId } | null;
  /** The page's footer, where a section puts its bar for the selected rows. */
  readonly footer: HTMLElement | null;
}

export const SheetContext = createContext<SheetContextValue | null>(null);

export function useSheet(): SheetContextValue {
  const value = useContext(SheetContext);
  if (!value) throw new Error('useSheet outside the sheet page');
  return value;
}

// --- lists ---------------------------------------------------------------------------------------

type Page<T> = { items: T[]; total?: number; page: { has_more: boolean; next_cursor?: string | null } };
type ListState<T> =
  | { status: 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; rows: T[]; total: number | null; cursor: string | null };

/**
 * A cursor-paged list that can be read again WITHOUT going blank (the rows, the scroll place and the
 * focus stay). New `deps` start over with the loading state.
 */
export function useSheetList<T>(load: (page: { limit: number; cursor?: string }) => Promise<ClientResult<Page<T>>>, deps: DependencyList) {
  const [state, setState] = useState<ListState<T>>({ status: 'loading' });
  const [more, setMore] = useState<{ busy: boolean; failure: ApiFailure | null }>({ busy: false, failure: null });
  const loadRef = useRef(load);
  const stateRef = useRef(state);
  /** Answers of an older run are dropped. */
  const run = useRef(0);
  useEffect(() => {
    loadRef.current = load;
    stateRef.current = state;
  });

  const read = useCallback(async (limit: number, quiet: boolean): Promise<T[] | null> => {
    run.current += 1;
    const mine = run.current;
    if (!quiet) setState({ status: 'loading' });
    setMore({ busy: false, failure: null });
    const outcome = await callApi(() => loadRef.current({ limit }));
    if (mine !== run.current) return null;
    if (!outcome.ok) {
      if (!quiet || stateRef.current.status !== 'ready') setState({ status: 'failed', failure: outcome.failure });
      return null;
    }
    const { items, total, page } = outcome.data;
    setState({ status: 'ready', rows: items, total: total ?? null, cursor: page.has_more ? (page.next_cursor ?? null) : null });
    return items;
  }, []);

  useEffect(() => {
    void read(SHEET_PAGE_SIZE, false);
    return () => {
      run.current += 1;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the caller lists the inputs of `load`
  }, [...deps, read]);

  /** Reads the rows again in place, as many as are shown. */
  const refresh = useCallback(() => {
    const now = stateRef.current;
    const shown = now.status === 'ready' ? now.rows.length : 0;
    return read(Math.min(Math.max(shown, SHEET_PAGE_SIZE), SHEET_MAX), true);
  }, [read]);

  /** Reads as many rows as one call can decide. */
  const readMost = useCallback(() => read(SHEET_MAX, true), [read]);

  const loadMore = useCallback(async () => {
    const now = stateRef.current;
    if (now.status !== 'ready' || !now.cursor) return;
    const mine = run.current;
    setMore({ busy: true, failure: null });
    const outcome = await callApi(() => loadRef.current({ limit: SHEET_PAGE_SIZE, cursor: now.cursor ?? undefined }));
    if (mine !== run.current) return;
    if (!outcome.ok) {
      setMore({ busy: false, failure: outcome.failure });
      return;
    }
    setMore({ busy: false, failure: null });
    const { items, page } = outcome.data;
    setState((prev) =>
      prev.status === 'ready'
        ? { ...prev, rows: [...prev.rows, ...items], cursor: page.has_more ? (page.next_cursor ?? null) : null }
        : prev,
    );
  }, []);

  /** Changes rows in place; rows that go also leave the total. */
  const update = useCallback((map: (rows: T[]) => T[]) => {
    setState((prev) => {
      if (prev.status !== 'ready') return prev;
      const rows = map(prev.rows);
      return { ...prev, rows, total: prev.total === null ? null : Math.max(0, prev.total - (prev.rows.length - rows.length)) };
    });
  }, []);

  const reload = useCallback(() => void read(SHEET_PAGE_SIZE, false), [read]);
  return { state, more, reload, refresh, readMost, loadMore, update };
}

/** Reads a list again when another part of the page changed something. */
export function useFollowChanges(source: string, refresh: () => unknown) {
  const { change } = useSheet();
  const seen = useRef(change.n);
  useEffect(() => {
    if (seen.current === change.n) return;
    seen.current = change.n;
    if (change.source !== source) void refresh();
  }, [change, source, refresh]);
}

// --- words ---------------------------------------------------------------------------------------

export function useSheetText() {
  const { t } = useSheetTranslation();
  const { t: time } = useTimeTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const duration = useDuration();

  const day = (date: string) => t('row.date', { weekday: time(`weekday.${isoWeekday(date)}`), date: dates.civil(date) });
  const name = (person: { full_name_ar: string; full_name_en: string }) => pick(person.full_name_ar, person.full_name_en);
  const subject = (item: Pick<SheetItem, 'employee' | 'work_date'>) =>
    t('row.subject', { name: name(item.employee), date: day(item.work_date) });
  const times = (checkIn: string | null, checkOut: string | null): string[] => [
    ...(checkIn ? [`${t('row.in')} ${saudiTimeOf(checkIn)}`] : []),
    ...(checkOut ? [`${t('row.out')} ${saudiTimeOf(checkOut)}`] : []),
  ];
  const deviations = (item: Pick<SheetItem, 'late_minutes' | 'early_leave_minutes' | 'short_minutes'>): string[] => [
    ...(item.late_minutes > 0 ? [t('row.late', { value: duration(item.late_minutes) })] : []),
    ...(item.early_leave_minutes > 0 ? [t('row.early', { value: duration(item.early_leave_minutes) })] : []),
    ...(item.short_minutes > 0 ? [t('row.short', { value: duration(item.short_minutes) })] : []),
  ];
  /** What the day looks like, in one line: the type, the times, the minutes. */
  const facts = (item: SheetItem): string => {
    const parts: string[] = [];
    if (item.type === 'POLICY') parts.push(...(hasMinutes(item) ? deviations(item) : [t('short.settled')]));
    else parts.push(item.overtime ? `${t(`type.${item.type}`)} ${duration(item.overtime.minutes)}` : t(`type.${item.type}`));
    const shown = times(item.check_in, item.check_out);
    if (item.type === 'ABSENCE' && shown.length > 0) parts.push(`${t('row.outside')} ${shown.join(' · ')}`);
    else parts.push(...shown);
    return parts.join(' · ');
  };
  const decision = (item: SheetItem): string =>
    item.decision
      ? t(`decision.${item.decision.decision}`, { minutes: duration(item.decision.accepted_minutes ?? 0) })
      : '';
  /** One day as a sheet counts it, in one line; null = the person was left out, so nothing was counted. */
  const dayValue = (value: SheetDayValue | null): string => {
    if (!value) return t('diff.nothing');
    const parts = [time(`day.${value.status}`), ...times(value.check_in, value.check_out)];
    if (value.absence_excused) parts.push(t('diff.excused'));
    if (value.missing_punch) parts.push(t('diff.missing'));
    parts.push(...deviations(value));
    if (value.excused_minutes) parts.push(t('short.covered', { value: duration(value.excused_minutes) }));
    if (value.minutes_waived) parts.push(t('diff.waived'));
    if (value.deduction_exempt) parts.push(t('diff.exempt'));
    if (value.overtime_accepted_minutes > 0) parts.push(t('diff.accepted', { value: duration(value.overtime_accepted_minutes) }));
    if (value.overtime_refused_minutes > 0) parts.push(t('diff.refused', { value: duration(value.overtime_refused_minutes) }));
    if (value.overtime_waiting_minutes > 0) parts.push(t('diff.waiting', { value: duration(value.overtime_waiting_minutes) }));
    if (value.overtime_requested_minutes != null) parts.push(t('diff.requested', { value: duration(value.overtime_requested_minutes) }));
    return parts.join(' · ');
  };
  /** Who decided, and when. Only the account owner can have decided his own record, and then it says so (spec §2). */
  const decidedBy = (by: SheetItem['employee'] | null, about: { id: string }, date: string): string => {
    if (!by) return t('row.decisionAt', { date });
    return t(by.id === about.id ? 'row.decisionOwner' : 'row.decisionBy', { name: name(by), date });
  };
  return { decidedBy, day, name, subject, facts, times, duration, decision, deviations, dayValue };
}

// --- small parts ---------------------------------------------------------------------------------

/** A person's state = icon shape + text, never colour alone. */
export function PersonStateBadge({ person }: { person: Pick<SheetEmployee, 'state' | 'open_items'> }) {
  const { t } = useSheetTranslation();
  if (person.state === 'NEEDS_DECISION') {
    return (
      <Badge tone="warning" icon={ClockAlertIcon}>
        {t('people.state.NEEDS_DECISION', { n: person.open_items })}
      </Badge>
    );
  }
  return person.state === 'EXCLUDED' ? (
    <Badge tone="muted" icon={CircleMinusIcon}>
      {t('people.state.EXCLUDED')}
    </Badge>
  ) : (
    <Badge tone="success" icon={CircleCheckIcon}>
      {t('people.state.CLEAR')}
    </Badge>
  );
}

const messageTones = {
  success: 'border-success-border bg-success-bg text-success-fg',
  warning: 'border-warning-border bg-warning-bg text-warning-fg',
  danger: 'border-danger-border bg-danger-bg text-danger-fg',
};

/** The last message with «تراجع». The live region stays mounted, so screen readers announce it. */
export function MessageBar() {
  const { t } = useSheetTranslation();
  const { message, undo, undoing } = useSheet();
  const ids = message?.undo ?? [];
  return (
    <div role="status" aria-live="polite">
      {message ? (
        <div className={`flex flex-wrap items-center gap-x-3 gap-y-1 rounded-input border px-4 py-2 text-sm ${messageTones[message.tone]}`}>
          <span className="min-w-0 grow">{message.text}</span>
          {ids.length > 0 ? (
            <Button type="button" size="sm" variant="outline" className="text-foreground" disabled={undoing} onClick={() => void undo(ids)}>
              {undoing ? t('act.saving') : t('act.UNDO')}
            </Button>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
