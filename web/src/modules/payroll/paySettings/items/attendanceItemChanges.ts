import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { type FormulaPart, type FormulaProblem, type FormulaProblemCode, sameParts } from '../../formula/formulaModel';
import { payGroupsApi } from '../../payGroups/payGroupsApi';
import { payrollApi } from '../../payrollApi';
import type { AttendanceItem } from '../../payrollTypes';
import { isUnsure, says } from './itemChanges';

// The deductions attendance and leave work out, for the company or one pay group (T-0280 S3d, server: `payroll::attendance_items`).

/** What is stated about an item here; null: nothing, so the company's (or the built-in value) is in force. */
export interface Stated {
  base: readonly FormulaPart[] | null;
  enabled: boolean | null;
}
export const statedOf = (item: AttendanceItem): Stated => ({ base: item.base_inherited ? null : item.base, enabled: item.enabled_inherited ? null : item.enabled });

const sameStated = (a: Stated, b: Stated) => a.enabled === b.enabled && (a.base === null || b.base === null ? a.base === b.base : sameParts(a.base, b.base));

export type AttendanceOutcome =
  | { kind: 'saved'; item: AttendanceItem }
  /** Somebody else was faster; `item` is how it stands now. Nothing was saved. */
  | { kind: 'stale'; item: AttendanceItem }
  | { kind: 'notSaved' }
  /** No answer came, and nobody knows: `doubt` of the next try. */
  | { kind: 'unknown' }
  /** The problems of the base, each at its place. */
  | { kind: 'problems'; problems: FormulaProblem[] }
  /** The pay group is not there any more. */
  | { kind: 'gone' }
  | { kind: 'refused'; failure: ApiFailure };

/** The refusal of a base as its problems; empty when it is about something else. */
const problemsIn = ({ details }: ApiFailure): FormulaProblem[] =>
  details.flatMap(({ field, code }) => {
    const place = /^base(?:\.(\d+))?$/.exec(field);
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
    if (sameStated(statedOf(now), wanted)) return { kind: 'saved', item: now };
    return now.version === item.version ? { kind: 'notSaved' } : { kind: 'stale', item: now };
  };
  if (doubt) {
    const seen = await look();
    if (seen.kind !== 'notSaved') return seen;
  }
  const sent = await callApi(() =>
    payrollApi.setAttendanceItem(client, item.code, group, {
      expected_version: item.version,
      base: wanted.base && [...wanted.base],
      ...(item.may_switch ? { enabled: wanted.enabled } : {}),
    }),
  );
  if (sent.ok) return { kind: 'saved', item: sent.data };
  const { failure } = sent;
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

/** What the company does with each, read while a pay group is shown; undefined: not read, or not needed. */
export function useCompanySwitches(group: string): ((code: string) => boolean | undefined) | undefined {
  const client = useApiClient();
  const { state } = useApiLoad<AttendanceItem[] | null>(async () => {
    if (!group) return { data: null, response: new Response() };
    const { data, ...answer } = await payrollApi.attendanceItems(client, null);
    return { ...answer, data: data?.items };
  }, [client, group]);
  const items = state.status === 'ready' ? state.data : null;
  return items ? (code) => items.find((one) => one.code === code)?.enabled : undefined;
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
