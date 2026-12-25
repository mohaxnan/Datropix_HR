import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { navigate } from '@/app/router';
import { useApiClient } from '@/lib/api';
import { type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { RequestLeaveDialog } from '@/modules/leave/RequestLeaveDialog';
import { leaveApi } from '@/modules/leave/leaveApi';
import { typesForEmployee } from '@/modules/leave/leaveModel';
import { useLeaveTypes } from '@/modules/leave/leaveUi';
import { peopleApi } from '@/modules/people/peopleApi';
import { TIME_PATHS } from '../paths';
import { CompleteTimeDialog, OpinionDialog, ReasonDialog, type SaveAnswer } from './SheetDialogs';
import { SHEET_MAX, sheetApi } from './sheetApi';
import { type ActionCode, type DecisionFields, REASON_ACTIONS, STALE_CODES, itemKey, toDecision } from './sheetModel';
import type { SheetItem, SheetOpinion, SheetOpinionCode } from './sheetTypes';
import { useSheet, useSheetText } from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

/** Why a row was not saved, and what the reader had chosen. `gone` = the row no longer waits for this. */
export interface RowNote {
  readonly code: string;
  readonly action: ActionCode | null;
  readonly gone: boolean;
}

export type RowNotes = ReadonlyMap<string, RowNote>;

interface Options {
  /** Names this list in `changed()`, so it does not re-read itself. */
  source: string;
  /** A decision was saved or undone, or the day was judged again (`again`: the row may still exist). */
  onSettled: (item: SheetItem, again: boolean) => void;
  /** Puts a row that was read again in its place. */
  onFresh: (item: SheetItem) => void;
  /** The focus goes back to the row after a dialog closes or a save fails. */
  focusRow: (key: string) => void;
}

/** Everything one row can do: decisions, dialogs, the manager's answer. Used by the lists and the side panel. */
export function useItemActions({ source, onSettled, onFresh, focusRow }: Options) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheetKey, say, changed, undo } = useSheet();
  const text = useSheetText();
  const [busy, setBusy] = useState<string | null>(null);
  const [notes, setNotes] = useState<RowNotes>(new Map());
  const [dialog, setDialog] = useState<{ item: SheetItem; action: ActionCode | 'OPINION' } | null>(null);

  const setNote = useCallback((key: string, note: RowNote | null) => {
    setNotes((prev) => {
      if (!note && !prev.has(key)) return prev;
      const next = new Map(prev);
      if (note) next.set(key, note);
      else next.delete(key);
      return next;
    });
  }, []);

  /** The row as the server sees it now; null when it no longer waits for a decision. */
  async function readAgain(item: SheetItem): Promise<SheetItem | null> {
    const outcome = await callApi(() =>
      sheetApi.items(client, sheetKey, { employee_id: item.employee.id, type: item.type, state: item.state, limit: SHEET_MAX }),
    );
    return outcome.ok ? (outcome.data.items.find((row) => row.work_date === item.work_date) ?? null) : null;
  }

  async function decide(item: SheetItem, action: ActionCode, fields: DecisionFields, quietNote: boolean): Promise<SaveAnswer> {
    const key = itemKey(item);
    say(null);
    setNote(key, null);
    setBusy(key);
    const decision = toDecision(item, action, fields);
    const outcome = await callApi(() => sheetApi.decide(client, sheetKey, [decision]));
    if (outcome.ok) {
      setBusy(null);
      const id = outcome.data.results[0]?.decision_id;
      const what = t(`decision.${decision.decision}`, { minutes: text.duration(decision.accepted_minutes ?? 0) });
      say({ tone: 'success', text: t('saved.one', { what, subject: text.subject(item) }), undo: id ? [id] : [] });
      onSettled(item, false);
      changed(source, item.state === 'OPEN' ? -1 : 0);
      return { ok: true };
    }
    const code = outcome.failure.details[0]?.code ?? null;
    const stale = code !== null && STALE_CODES.has(code);
    const fresh = stale ? await readAgain(item) : null;
    setBusy(null);
    // Confirmed by somebody else meanwhile: the whole page turns read only.
    if (code === 'SHEET_CONFIRMED') changed(source);
    if (fresh) onFresh(fresh);
    if (!quietNote || (stale && !fresh)) setNote(key, { code: code ?? 'other', action, gone: stale && !fresh });
    return { ok: false, failure: outcome.failure, code, fresh };
  }

  async function answer(item: SheetItem, opinion: SheetOpinionCode) {
    const key = itemKey(item);
    say(null);
    setNote(key, null);
    setBusy(key);
    const note = item.opinion?.note;
    const outcome = await callApi(() =>
      sheetApi.giveOpinion(client, sheetKey, {
        employee_id: item.employee.id,
        work_date: item.work_date,
        opinion,
        // A second answer replaces the first one: the note he wrote stays with it.
        ...(note ? { note } : {}),
      }),
    );
    setBusy(null);
    if (outcome.ok) answered(item, outcome.data);
    else {
      const code = outcome.failure.details[0]?.code ?? 'other';
      setNote(key, { code, action: null, gone: STALE_CODES.has(code) });
      if (code === 'SHEET_CONFIRMED') changed(source);
    }
    focusRow(key);
  }

  function answered(item: SheetItem, opinion: SheetOpinion) {
    onFresh({ ...item, opinion });
    say({ tone: 'success', text: t('opinion.saved', { subject: text.subject(item) }) });
  }

  async function act(action: ActionCode | 'OPINION', item: SheetItem) {
    const request = item.correction?.approval_request_id ?? item.leave?.approval_request_id;
    if (action === 'OPEN_REQUEST') {
      if (request) navigate(APPROVALS_PATHS.request(request));
    } else if (action === 'SET_PATTERN') {
      navigate(TIME_PATHS.rosterForPerson(item.work_date, item.employee.employee_code));
    } else if (action === 'UNDO') {
      if (item.decision) await undo([item.decision.id]);
    } else if (action === 'OPINION' || action === 'COMPLETE_TIME' || action === 'RECORD_LEAVE' || REASON_ACTIONS.has(action)) {
      setDialog({ item, action });
    } else {
      const saved = await decide(item, action, {}, false);
      if (!saved.ok) focusRow(itemKey(item));
    }
  }

  // Rows are memoised (hundreds of them): they get handlers that never change.
  const latest = useRef({ act, answer });
  useEffect(() => {
    latest.current = { act, answer };
  });
  const run = useCallback((action: ActionCode | 'OPINION', item: SheetItem) => void latest.current.act(action, item), []);
  const giveOpinion = useCallback((item: SheetItem, opinion: SheetOpinionCode) => void latest.current.answer(item, opinion), []);

  function close() {
    if (dialog) focusRow(itemKey(dialog.item));
    setDialog(null);
  }

  let open: ReactNode = null;
  if (dialog) {
    const { item, action } = dialog;
    if (action === 'OPINION') {
      open = (
        <OpinionDialog
          item={item}
          onClose={close}
          onSaved={(opinion) => {
            close();
            answered(item, opinion);
          }}
        />
      );
    } else if (action === 'COMPLETE_TIME') {
      open = (
        <CompleteTimeDialog
          item={item}
          onClose={close}
          onDone={() => {
            setDialog(null);
            say({ tone: 'success', text: t('saved.time', { subject: text.subject(item) }) });
            onSettled(item, true);
            changed(source);
          }}
        />
      );
    } else if (action === 'RECORD_LEAVE') {
      open = (
        <RecordLeave
          item={item}
          onClose={close}
          onDone={() => {
            setDialog(null);
            say({ tone: 'success', text: t('saved.leave', { subject: text.subject(item) }) });
            onSettled(item, true);
            changed(source);
          }}
        />
      );
    } else {
      open = (
        <ReasonDialog
          key={itemKey(item)}
          item={item}
          action={action}
          onClose={close}
          onSave={async (current, fields) => {
            const saved = await decide(current, action, fields, true);
            // Saved, or nothing is left to decide: the row says what happened.
            if (saved.ok) setDialog(null);
            else if (!saved.fresh && saved.code && STALE_CODES.has(saved.code)) close();
            return saved;
          }}
        />
      );
    }
  }

  return { run, giveOpinion, busy, notes, setNote, dialog: open };
}

/** «تسجيل إجازة له»: the leave request form with the person and the day filled in. */
function RecordLeave({ item, onDone, onClose }: { item: SheetItem; onDone: () => void; onClose: () => void }) {
  const client = useApiClient();
  const text = useSheetText();
  const { types, list } = useLeaveTypes();
  const balances = useApiLoad(() => leaveApi.balances(client, item.employee.id), [client, item.employee.id]);
  // His gender decides maternity, Iddah, paternity (u645-12); the sheet row carries no gender, so his record is read.
  const mayReadPerson = usePermissions().can(PERMISSION.employeeRead);
  const person = useApiLoad<{ gender: string | null } | null>(
    (): Promise<ClientResult<{ gender: string | null } | null>> =>
      mayReadPerson ? peopleApi.getEmployee(client, item.employee.id) : Promise.resolve({ data: null, response: new Response() }),
    [client, item.employee.id, mayReadPerson],
  );
  // The form opens once all answered; without balances it only lacks the "available" line.
  if (types.state.status === 'loading' || balances.state.status === 'loading' || person.state.status === 'loading') return null;
  const gender = person.state.status === 'ready' && person.state.data ? person.state.data.gender : undefined;
  return (
    <RequestLeaveDialog
      types={typesForEmployee(list, gender)}
      balances={balances.state.status === 'ready' ? balances.state.data.items : []}
      employeeId={item.employee.id}
      employeeName={text.name(item.employee)}
      initialDate={item.work_date}
      onClose={onClose}
      onSubmitted={onDone}
    />
  );
}
