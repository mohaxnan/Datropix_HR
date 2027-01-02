import type { ApiClient } from '@datropix/api-client';
import { addDays } from '@datropix/date-utils';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { DIRECTORY_LIMIT, type DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { peopleApi } from '@/modules/people/peopleApi';
import { scheduleApi } from '@/modules/time/scheduleApi';
import { refusalOf } from '@/modules/time/scheduleModel';
import type { EmployeeRule, EmployeeRuleInput } from '@/modules/time/scheduleTypes';
import { callNoContent } from '@/modules/time/scheduleUi';
import { isUnsure } from '../items/itemChanges';

/** An exemption that runs now or begins later, with whose it is; null = the reader may not see his record. */
export interface Exemption {
  rule: EmployeeRule;
  person: DirectoryEmployee | null;
}

/** Ended ones are history: the page of special cases has them. */
export const isCurrent = (rule: EmployeeRule, today: string): boolean => rule.punch_exempt && (rule.effective_to === null || rule.effective_to >= today);

/** Pages of the company's list that are read to name them; who comes after them stands without his details. */
const MAX_PAGES = 15;

/** The exemptions with the people's names, departments and places: the rules carry the ids alone. */
export async function loadExemptions(client: ApiClient, today: string, mayReadCompany: boolean): Promise<ClientResult<Exemption[]>> {
  const rules = await scheduleApi.listRules(client);
  if (!rules.data) return { data: undefined, error: rules.error, response: rules.response };
  const current = rules.data.items.filter((rule) => isCurrent(rule, today));
  const people = new Map<string, DirectoryEmployee>();
  const missing = () => current.some((rule) => !people.has(rule.employee_id));
  if (!mayReadCompany) {
    const team = missing() ? await peopleApi.listMyTeam(client) : null;
    for (const person of team?.data?.items ?? []) people.set(person.id, person);
  } else {
    let cursor: string | undefined;
    for (let page = 0; page < MAX_PAGES && missing(); page += 1) {
      const answer = await peopleApi.listEmployees(client, { limit: DIRECTORY_LIMIT, cursor });
      // Without the list nobody could be told from another: that is a failure, no list of strangers.
      if (!answer.data) return { data: undefined, error: answer.error, response: answer.response };
      for (const person of answer.data.items) people.set(person.id, person);
      cursor = answer.data.page.has_more ? (answer.data.page.next_cursor ?? undefined) : undefined;
      if (!cursor) break;
    }
  }
  return { data: current.map((rule) => ({ rule, person: people.get(rule.employee_id) ?? null })), response: rules.response };
}

/** What became of one person: done, refused with the key of the reason, no answer came, or it stopped before him. */
export interface Outcome {
  id: string;
  label: string;
  result: 'done' | 'refused' | 'unknown' | 'untried';
  why?: string;
  /** Of several exemptions of his some ended, and one still stands. */
  some?: boolean;
}

/** Why it stopped at a person; `some`: a part of what was asked for him is saved. */
type Stopped = ApiFailure & { some?: boolean };

const WORDED: readonly string[] = ['PAST_DATE', 'PAYROLL_LOCKED', 'SHEET_CONFIRMED'];

/** The key under `paySettings.exempt.err` that says why. */
function reasonOf(failure: ApiFailure): string {
  const code = refusalOf(failure);
  if (code && WORDED.includes(code)) return code;
  return failure.kind === 'denied' ? 'FORBIDDEN' : 'OTHER';
}

/**
 * One after the other: the server takes one person at a time. An answer that never came is asked for (`isDone`); when
 * that is not answered either, the rest is not tried.
 */
export async function runEach<T extends { id: string; label: string }>(
  people: readonly T[],
  send: (one: T) => Promise<Stopped | null>,
  isDone: (one: T) => Promise<boolean | null>,
  onProgress: (at: number) => void,
): Promise<Outcome[]> {
  const all: Outcome[] = [];
  for (const [index, one] of people.entries()) {
    const { id, label } = one;
    onProgress(index + 1);
    const failure = await send(one);
    if (!failure) {
      all.push({ id, label, result: 'done' });
      continue;
    }
    if (!isUnsure(failure)) {
      all.push({ id, label, result: 'refused', why: reasonOf(failure), some: failure.some });
      continue;
    }
    const done = await isDone(one);
    if (done) {
      all.push({ id, label, result: 'done' });
      continue;
    }
    all.push({ id, label, result: done === null ? 'unknown' : 'untried', some: failure.some });
    all.push(...people.slice(index + 1).map((rest) => ({ id: rest.id, label: rest.label, result: 'untried' as const })));
    break;
  }
  return all;
}

const rulesOf = (client: ApiClient, employeeId: string) => callApi(() => scheduleApi.listRules(client, employeeId));

type Details = Omit<EmployeeRuleInput, 'employee_id'>;
const holds = (rules: readonly EmployeeRule[], { effective_from: from, effective_to: to }: Details) => rules.some((rule) => rule.punch_exempt && rule.effective_from === from && rule.effective_to === (to ?? null));

/** `again`: he was tried before, so it is asked first whether he is exempt already. A second rule over the same days would stand beside the first. */
export async function exempt(client: ApiClient, employeeId: string, details: Details, again: boolean): Promise<ApiFailure | null> {
  if (again) {
    const now = await rulesOf(client, employeeId);
    if (!now.ok) return now.failure;
    if (holds(now.data.items, details)) return null;
  }
  const outcome = await callApi(() => scheduleApi.createRule(client, { employee_id: employeeId, ...details }));
  return outcome.ok ? null : outcome.failure;
}

/** null = it is not known. */
export async function isExempted(client: ApiClient, employeeId: string, details: Details): Promise<boolean | null> {
  const now = await rulesOf(client, employeeId);
  return now.ok ? holds(now.data.items, details) : null;
}

/**
 * From today on he is judged again: every exemption of his that is listed ends, for one that is left would keep him exempt.
 * His earlier days stay: a rule ends yesterday, and only one that has not begun before today is deleted. `again`: he was
 * tried before, so only what still stands is sent. The oldest first: it is the one that a locked month refuses, and then the
 * later ones stay too (q1026-10).
 */
export async function endExemptions(client: ApiClient, employeeId: string, rules: readonly EmployeeRule[], today: string, again: boolean): Promise<Stopped | null> {
  let left = [...rules].sort((a, b) => a.effective_from.localeCompare(b.effective_from));
  if (again) {
    const now = await rulesOf(client, employeeId);
    if (!now.ok) return now.failure;
    left = left.filter(({ id }) => now.data.items.some((one) => one.id === id && isCurrent(one, today)));
  }
  const before = rules.length - left.length;
  for (const [index, rule] of left.entries()) {
    const failure = await endOne(client, rule, today);
    if (failure) return { ...failure, some: before + index > 0 };
  }
  return null;
}

async function endOne(client: ApiClient, rule: EmployeeRule, today: string): Promise<ApiFailure | null> {
  if (rule.effective_from >= today) return callNoContent(() => scheduleApi.deleteRule(client, rule.id));
  const { punch_exempt, ramadan_reduced, effective_from, reason_code, reason_text } = rule;
  const ended = { punch_exempt, ramadan_reduced, effective_from, reason_code, reason_text, effective_to: addDays(today, -1) };
  const outcome = await callApi(() => scheduleApi.updateRule(client, rule.id, ended));
  return outcome.ok ? null : outcome.failure;
}

/** null = it is not known. */
export async function areEnded(client: ApiClient, employeeId: string, rules: readonly EmployeeRule[], today: string): Promise<boolean | null> {
  const now = await rulesOf(client, employeeId);
  return now.ok ? !now.data.items.some((one) => rules.some(({ id }) => id === one.id) && isCurrent(one, today)) : null;
}
