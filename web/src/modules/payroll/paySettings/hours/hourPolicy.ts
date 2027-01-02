import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { nameKey, nameProblem } from '../../entryName';
import { callDelete, payrollApi } from '../../payrollApi';
import type { HourPolicy, HourPolicyEmployee, HourPolicyInput, HourPolicySaved } from '../../payrollTypes';
import { cleanName, isUnsure, says } from '../items/itemChanges';

// The hour rate policies (T-0285, server: `payroll::hour_policies`). Of the people only what changes is sent: who is placed and who is
// taken out. Sent twice it has the same effect, so a change whose answer was lost can be sent again over the policy of now.

/** Contract `HourPolicyInput`. */
export const MAX_HOUR_NAME = 100;
export const HOURS: readonly number[] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

export interface HourPerson {
  id: string;
  name_ar: string;
  name_en: string;
  /** The policy he is placed in until this is saved, when it is another one. */
  from: HourPolicyEmployee['policy'];
}
export const personOf = ({ employee, policy }: HourPolicyEmployee): HourPerson => ({ id: employee.id, name_ar: employee.full_name_ar, name_en: employee.full_name_en, from: policy });

export type People = ReadonlyMap<string, HourPerson>;
export interface HourDraft {
  nameAr: string;
  nameEn: string;
  /** null = not chosen yet. */
  hours: number | null;
  isDefault: boolean;
  /** Everybody who is active now, in place of `added` and `removed`. */
  all: boolean;
  added: People;
  removed: People;
}

/** Who is still to be placed and to be taken out. */
export type Moves = Pick<HourDraft, 'added' | 'removed'>;

const NOBODY: People = new Map();
/** What the form starts with; null = a new policy. */
export const draftOf = (policy: HourPolicy | null): HourDraft => ({
  nameAr: policy?.name_ar ?? '',
  nameEn: policy?.name_en ?? '',
  hours: policy?.hours ?? null,
  isDefault: policy?.is_default ?? false,
  all: false,
  added: NOBODY,
  removed: NOBODY,
});

const samePolicy = (a: HourDraft, b: HourDraft) => cleanName(a.nameAr) === cleanName(b.nameAr) && cleanName(a.nameEn) === cleanName(b.nameEn) && a.hours === b.hours && a.isDefault === b.isDefault;
const movesPeople = ({ all, added, removed }: HourDraft) => all || added.size > 0 || removed.size > 0;
export const isChanged = (draft: HourDraft, from: HourPolicy | null) => movesPeople(draft) || !samePolicy(draft, draftOf(from));

export type HourField = 'nameAr' | 'nameEn' | 'hours';
/** i18n keys. */
export type HourErrors = Partial<Record<HourField, string>>;

export function checkDraft(draft: HourDraft): HourErrors {
  const errors: HourErrors = {};
  const ar = nameProblem(draft.nameAr, MAX_HOUR_NAME);
  const en = draft.nameEn.trim() ? nameProblem(draft.nameEn, MAX_HOUR_NAME) : null;
  if (ar) errors.nameAr = ar;
  if (en) errors.nameEn = en;
  if (draft.hours === null) errors.hours = 'form.required';
  return errors;
}

/** What somebody else changed meanwhile is his; the rest stays as typed, and so do the people, who are changes and not a list. */
export function rebased(typed: HourDraft, base: HourPolicy, now: HourPolicy) {
  const [before, after] = [draftOf(base), draftOf(now)];
  const taken = (['nameAr', 'nameEn', 'hours', 'isDefault'] as const).filter((field) => before[field] !== after[field]);
  const draft: HourDraft = { ...typed, ...Object.fromEntries(taken.map((field) => [field, after[field]])) };
  return { draft, taken };
}

const valuesOf = (draft: HourDraft): Pick<HourPolicyInput, 'name_ar' | 'name_en' | 'hours' | 'is_default'> => ({ name_ar: cleanName(draft.nameAr), name_en: cleanName(draft.nameEn) || null, hours: draft.hours!, is_default: draft.isDefault });

export type HourOutcome =
  /** `moved` is null when the answer was lost: who left another policy is not known then. */
  | { kind: 'saved'; policy: HourPolicy; moved: HourPolicySaved['moved'] | null }
  /** Somebody else changed it first. Nothing was saved. */
  | { kind: 'stale'; policy: HourPolicy; people: Moves }
  /** No answer came, and the policy is another one now: a part of this change may be in it. `people` = what is left to do. */
  | { kind: 'again'; policy: HourPolicy; people: Moves }
  | { kind: 'gone' }
  | { kind: 'notSaved' }
  | { kind: 'unknown' }
  | { kind: 'fields'; errors: HourErrors }
  /** These are no active employees any more. */
  | { kind: 'departed'; people: readonly HourPerson[] }
  | { kind: 'refused'; failure: ApiFailure };

const PAGE = 200;
/** What is left of the changes of people, by who is in the policy now: nobody is counted or moved twice. Null when it cannot be read. */
async function movesLeft(client: ApiClient, policyId: string, { added, removed }: Moves): Promise<Moves | null> {
  if (added.size + removed.size === 0) return { added, removed };
  const inIt = new Set<string>();
  for (let cursor: string | undefined, more = true; more; ) {
    const outcome = await callApi(() => payrollApi.hourPolicyEmployees(client, { policy_id: policyId, limit: PAGE, cursor }));
    if (!outcome.ok) return null;
    const { items, page } = outcome.data;
    for (const { employee } of items) inIt.add(employee.id);
    cursor = page.next_cursor ?? undefined;
    more = page.has_more && cursor !== undefined;
  }
  return { added: new Map([...added].filter(([id]) => !inIt.has(id))), removed: new Map([...removed].filter(([id]) => inIt.has(id))) };
}
/** After a lost answer: all of it is in the policy of now, or a part is left. */
function afterLost(draft: HourDraft, policy: HourPolicy, people: Moves): HourOutcome {
  const left = { ...draft, ...people };
  return samePolicy(draftOf(policy), left) && !movesPeople(left) ? { kind: 'saved', policy, moved: null } : { kind: 'again', policy, people };
}

/** Reads the policies again and shows them; null when they cannot be read. */
export type ReadHours = () => Promise<readonly HourPolicy[] | null>;

const FIELDS: Readonly<Record<string, HourField>> = { name_ar: 'nameAr', name_en: 'nameEn', hours: 'hours' };
function refusal(failure: ApiFailure, draft: HourDraft): HourOutcome {
  const errors: HourErrors = {};
  for (const { field, code } of failure.details) {
    const mine = FIELDS[field];
    if (mine && code === 'NAME_TAKEN') errors[mine] = 'paySettings.hours.nameTaken';
    if (mine && code === 'HOURS_TAKEN') errors[mine] = 'paySettings.hours.hoursTaken';
  }
  if (Object.keys(errors).length > 0) return { kind: 'fields', errors };
  const added = [...draft.added.values()];
  const departed = failure.details.flatMap(({ field, code }) => {
    const place = code === 'NOT_FOUND' ? /^(?:add_)?employee_ids\[(\d+)\]$/.exec(field) : null;
    return place ? (added[Number(place[1])] ?? []) : [];
  });
  return departed.length > 0 ? { kind: 'departed', people: departed } : { kind: 'refused', failure };
}

/**
 * Adds a policy. `known` = the policies on the screen when the form opened; `doubt` = an earlier try had no answer, so a name or hours
 * that are taken now may be those of that try.
 */
export async function addPolicy(client: ApiClient, draft: HourDraft, known: ReadonlySet<string>, doubt: boolean, read: ReadHours): Promise<HourOutcome> {
  const people = draft.all ? { all_employees: true } : { employee_ids: [...draft.added.keys()] };
  const outcome = await callApi(() => payrollApi.addHourPolicy(client, { ...valuesOf(draft), ...people }));
  if (outcome.ok) return { kind: 'saved', policy: outcome.data.policy, moved: outcome.data.moved };
  const { failure } = outcome;
  const unsure = isUnsure(failure);
  if (!unsure && !(doubt && (says(failure, 'NAME_TAKEN') || says(failure, 'HOURS_TAKEN')))) return refusal(failure, draft);
  const policies = await read();
  if (!policies) return unsure ? { kind: 'unknown' } : refusal(failure, draft);
  const found = policies.find(({ id, name_ar: name }) => !known.has(id) && nameKey(name) === nameKey(draft.nameAr));
  if (found) {
    const people = await movesLeft(client, found.id, draft);
    return people ? afterLost(draft, found, people) : { kind: 'unknown' };
  }
  return unsure ? { kind: 'notSaved' } : refusal(failure, draft);
}

/** Saves the draft over the policy `from`, which it was typed over. */
export async function replacePolicy(client: ApiClient, from: HourPolicy, draft: HourDraft, read: ReadHours): Promise<HourOutcome> {
  const people = draft.all ? { all_employees: true } : { add_employee_ids: [...draft.added.keys()], remove_employee_ids: [...draft.removed.keys()] };
  const outcome = await callApi(() => payrollApi.replaceHourPolicy(client, from.id, { ...valuesOf(draft), ...people, expected_version: from.version }));
  if (outcome.ok) return { kind: 'saved', policy: outcome.data.policy, moved: outcome.data.moved };
  const { failure } = outcome;
  const unsure = isUnsure(failure);
  if (failure.code === 'NOT_FOUND') {
    await read();
    return { kind: 'gone' };
  }
  if (!unsure && !says(failure, 'STALE_VERSION')) return refusal(failure, draft);
  const policies = await read();
  if (!policies) return unsure ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = policies.find(({ id }) => id === from.id);
  if (!now) return { kind: 'gone' };
  if (now.version === from.version) return { kind: 'notSaved' };
  const left = await movesLeft(client, now.id, draft);
  if (!left) return unsure ? { kind: 'unknown' } : { kind: 'refused', failure };
  return unsure ? afterLost(draft, now, left) : { kind: 'stale', policy: now, people: left };
}

export type DeleteOutcome = { kind: 'deleted' } | { kind: 'stale'; policy: HourPolicy } | { kind: 'isDefault' } | { kind: 'notSaved' } | { kind: 'unknown' } | { kind: 'refused'; failure: ApiFailure };

export async function removePolicy(client: ApiClient, policy: HourPolicy, read: ReadHours): Promise<DeleteOutcome> {
  const outcome = await callDelete(() => payrollApi.deleteHourPolicy(client, policy.id, policy.version));
  if (outcome.ok || outcome.failure.code === 'NOT_FOUND') return { kind: 'deleted' };
  const { failure } = outcome;
  const unsure = isUnsure(failure);
  const isDefault = says(failure, 'DEFAULT_POLICY');
  if (!unsure && !isDefault && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const policies = await read();
  if (isDefault) return { kind: 'isDefault' };
  if (!policies) return unsure ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = policies.find(({ id }) => id === policy.id);
  if (!now) return { kind: 'deleted' };
  return now.version === policy.version ? { kind: 'notSaved' } : { kind: 'stale', policy: now };
}
