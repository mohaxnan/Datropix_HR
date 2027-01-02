import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { type FormulaPart, type FormulaProblem, type FormulaWords, type FormulaProblemCode, sameParts } from '../../formula/formulaModel';
import { payGroupsApi } from '../../payGroups/payGroupsApi';
import { payrollApi } from '../../payrollApi';
import type { AttendanceItem } from '../../payrollTypes';
import { type AdditionWays, sameWays, statedWays, waysInput } from './additionWays';
import { isUnsure, says } from './itemChanges';

// What attendance, leave and violations work out, for the company or one pay group (T-0280 S3d, server: `payroll::attendance_items`).

/** What is stated about an item here; null: nothing, so the company's (or the built-in value) is in force. */
export interface Stated {
  base: readonly FormulaPart[] | null;
  /** The whole formula in place of a base: overtime alone. */
  formula?: readonly FormulaPart[] | null;
  enabled: boolean | null;
  /** The words of the company, empty: none. Left out they stay as they are; a pay group has none of its own. */
  description?: string;
  /** How overtime is paid; null: as the company. Left out it stays as it is. */
  paid?: AdditionWays | null;
}
export const statedOf = (item: AttendanceItem): Stated => ({
  base: item.base_inherited || item.whole_formula ? null : item.base,
  formula: !item.base_inherited && item.whole_formula ? item.formula.parts : null,
  enabled: item.enabled_inherited ? null : item.enabled,
});

/** What is priced is the same: a whole formula that only is the frame around a base is kept as that base. */
function samePrice(now: AttendanceItem, { base, formula }: Stated): boolean {
  if (formula) return !now.base_inherited && sameParts(now.formula.parts, formula);
  if (base) return !now.base_inherited && !now.whole_formula && sameParts(now.base, base);
  return now.base_inherited;
}
const sameStated = (now: AttendanceItem, wanted: Stated) =>
  (wanted.paid === undefined || sameWays(statedWays(now), wanted.paid)) &&
  (wanted.description === undefined || wanted.description === (now.description ?? '')) && statedOf(now).enabled === wanted.enabled && samePrice(now, wanted);

/** What a base and a whole formula may be made of now; `whole` null: none can be written. */
export interface Words {
  base: FormulaWords;
  whole: FormulaWords | null;
}

export type AttendanceOutcome =
  | { kind: 'saved'; item: AttendanceItem }
  /** Somebody else was faster; `item` is how it stands now. Nothing was saved. */
  | { kind: 'stale'; item: AttendanceItem; words: Words }
  | { kind: 'notSaved' }
  /** No answer came, and nobody knows: `doubt` of the next try. */
  | { kind: 'unknown' }
  /** The problems of the base, each at its place. */
  | { kind: 'problems'; problems: FormulaProblem[] }
  /** Whole formulas cannot be written any more: the company switched it off meanwhile. Nothing was saved; `item` is how it stands now, or how it was last read. */
  | { kind: 'closed'; item: AttendanceItem; words?: Words }
  /** The pay group is not there any more. */
  | { kind: 'gone' }
  | { kind: 'refused'; failure: ApiFailure };

/** The refusal of a base or a whole formula as its problems; empty when it is about something else. */
const problemsIn = ({ details }: ApiFailure): FormulaProblem[] =>
  details.flatMap(({ field, code }) => {
    const place = /^(?:base|formula)(?:\.(\d+))?$/.exec(field);
    return place ? [{ code: code as FormulaProblemCode, at: place[1] === undefined ? null : Number(place[1]) }] : [];
  });

/** States `wanted` about the item in place of what is stated now. `doubt`: an earlier try had no answer, so the server is asked first. */
export async function changeAttendanceItem(client: ApiClient, item: AttendanceItem, wanted: Stated, doubt: boolean): Promise<AttendanceOutcome> {
  const group = item.pay_group_id;
  const look = async (): Promise<AttendanceOutcome> => {
    const read = await callApi(() => payrollApi.attendanceItems(client, group));
    if (!read.ok) return read.failure.code === 'NOT_FOUND' ? { kind: 'gone' } : { kind: 'unknown' };
    const now = read.data.items.find(({ code }) => code === item.code);
    if (!now) return { kind: 'unknown' };
    if (sameStated(now, wanted)) return { kind: 'saved', item: now };
    return now.version === item.version ? { kind: 'notSaved' } : { kind: 'stale', item: now, words: { base: read.data.base_words, whole: read.data.formula_words ?? null } };
  };
  if (doubt) {
    const seen = await look();
    if (seen.kind !== 'notSaved') return seen;
  }
  const sent = await callApi(() =>
    payrollApi.setAttendanceItem(client, item.code, group, {
      expected_version: item.version,
      base: wanted.base && [...wanted.base],
      // Always said of overtime: the server refuses a statement that would remove a whole formula without saying so.
      ...(item.code === 'OVERTIME' ? { formula: wanted.formula ? [...wanted.formula] : null } : {}),
      ...(item.may_switch ? { enabled: wanted.enabled } : {}),
      ...(wanted.description === undefined ? {} : { description: wanted.description }),
      ...(wanted.paid === undefined ? {} : waysInput(wanted.paid)),
    }),
  );
  if (sent.ok) return { kind: 'saved', item: sent.data };
  const { failure } = sent;
  if (failure.details.some(({ field, code }) => field === 'formula' && code === 'NOT_OFFERED')) {
    const seen = await look();
    if (seen.kind === 'stale') return { ...seen, kind: 'closed' };
    // The refusal is sure, also when nothing can be read after it.
    return seen.kind === 'notSaved' || seen.kind === 'unknown' ? { kind: 'closed', item: { ...item, may_write_formula: false } } : seen;
  }
  const problems = problemsIn(failure);
  if (problems.length > 0) return { kind: 'problems', problems };
  if (failure.code === 'NOT_FOUND') return { kind: 'gone' };
  return isUnsure(failure) || says(failure, 'STALE_VERSION') ? look() : { kind: 'refused', failure };
}

/** All of them as they are for the company (`group` empty) or one pay group. */
export function useAttendanceItems(group: string) {
  const client = useApiClient();
  return useApiLoad(() => payrollApi.attendanceItems(client, group || null), [client, group]);
}

/** Where the runs of the group take attendance from: what it chose, else what the company did. Undefined while it is not known. */
export function useGroupSource(group: string): string | undefined {
  const client = useApiClient();
  const { state } = useApiLoad<string>(async () => {
    if (!group) return { data: '', response: new Response() };
    const { data, ...answer } = await payGroupsApi.settings(client, group);
    return { ...answer, data: data && (data.attendance_source ?? data.company_attendance_source) };
  }, [client, group]);
  return state.status === 'ready' && state.data ? state.data : undefined;
}
