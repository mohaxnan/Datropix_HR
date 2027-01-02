import type { ApiClient } from '@datropix/api-client';
import { addDays } from '@datropix/date-utils';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { DIRECTORY_LIMIT, type DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { peopleApi } from '@/modules/people/peopleApi';
import { scheduleApi } from '@/modules/time/scheduleApi';
import { refusalOf } from '@/modules/time/scheduleModel';
import type { EmployeeRule, EmployeeRuleBatchResult, EmployeeRuleDetails, EmployeeRuleKind, EmployeeRuleRow } from '@/modules/time/scheduleTypes';
import { callNoContent } from '@/modules/time/scheduleUi';
import { isUnsure } from '../items/itemChanges';

/** Exempt from deductions alone first: he keeps his overtime, and it is what most companies mean. */
export const EXEMPTION_KINDS = ['DEDUCTION_EXEMPT', 'PUNCH_EXEMPT'] as const satisfies readonly EmployeeRuleKind[];
export type ExemptionKind = (typeof EXEMPTION_KINDS)[number];

/** An exemption that runs now or begins later, with whose it is; null = the reader may not see his record. */
export interface Exemption {
  kind: ExemptionKind;
  rule: EmployeeRuleRow;
  person: DirectoryEmployee | null;
}

const has = (rule: EmployeeRule, kind: ExemptionKind): boolean => (kind === 'PUNCH_EXEMPT' ? rule.punch_exempt : Boolean(rule.deduction_exempt));

/** Ended ones are history: the page of special cases has them. */
export const isCurrent = (rule: Pick<EmployeeRule, 'effective_to'>, today: string): boolean => rule.effective_to === null || rule.effective_to >= today;

/** What one call takes, of the list and of a batch. */
export const BATCH = 200;
/** Pages of the company's list that are read to name them; who comes after them stands without his details. */
const MAX_PAGES = 15;
/** Against a cursor that never ends: 20,000 rules of one kind. */
const MAX_RULE_PAGES = 100;

/**
 * The exemptions of a kind that the reader keeps, for the list those that have not ended. It is read to its last page: the newest beginning comes first, so an ended
 * one may stand before one that runs. `effective_on` would leave out who is exempt from a later day.
 */
async function readKind(client: ApiClient, kind: ExemptionKind, keep: (rule: EmployeeRuleRow) => boolean): Promise<ClientResult<EmployeeRuleRow[]>> {
  const all = new Map<string, EmployeeRuleRow>();
  let cursor: string | undefined;
  for (let page = 0; ; page += 1) {
    const answer = await scheduleApi.listRulesOf(client, { kind, limit: BATCH, cursor });
    if (!answer.data) return { data: undefined, error: answer.error, response: answer.response };
    for (const rule of answer.data.items) if (has(rule, kind) && keep(rule)) all.set(rule.id, rule);
    cursor = answer.data.page?.has_more ? (answer.data.page.next_cursor ?? undefined) : undefined;
    if (!cursor || page + 1 === MAX_RULE_PAGES) return { data: [...all.values()], response: answer.response };
  }
}

/** The exemptions of both kinds with the people's names: the rules carry the ids, and where each works. */
export async function loadExemptions(client: ApiClient, today: string, mayReadCompany: boolean): Promise<ClientResult<Exemption[]>> {
  const current: Omit<Exemption, 'person'>[] = [];
  let response: Response | undefined;
  for (const kind of EXEMPTION_KINDS) {
    const rules = await readKind(client, kind, (rule) => isCurrent(rule, today));
    if (!rules.data) return { data: undefined, error: rules.error, response: rules.response };
    current.push(...rules.data.map((rule) => ({ kind, rule })));
    response = rules.response;
  }
  const people = new Map<string, DirectoryEmployee>();
  const missing = () => current.some(({ rule }) => !people.has(rule.employee_id));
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
  return { data: current.map((one) => ({ ...one, person: people.get(one.rule.employee_id) ?? null })), response: response! };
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

/** The refusals with words of their own, as the codes of a batch row; the single calls say two of them in another way. */
const WORDED: readonly string[] = ['PAST_NOT_ALLOWED', 'PAYROLL_LOCKED', 'PAYROLL_BUSY', 'SHEET_CONFIRMED', 'EXEMPTION_TWICE', 'OWN_RECORD', 'OUT_OF_REACH', 'NOT_FOUND'];
const SAME: Record<string, string> = { PAST_DATE: 'PAST_NOT_ALLOWED' };
const worded = (code: string): string => (WORDED.includes(code) ? code : 'OTHER');

/** The key under `paySettings.exempt.err` that says why. */
function reasonOf(failure: ApiFailure): string {
  const code = refusalOf(failure);
  if (code) return worded(SAME[code] ?? code);
  return failure.kind === 'denied' ? 'FORBIDDEN' : 'OTHER';
}

/** What is known of one thing that was asked for: null = done, a key of the reason, or no answer. */
type Answer = null | { why: string } | 'unknown' | 'untried';

/** One call: an answer for each id, or the failure of the whole call. */
type Sent = { ok: true; answers: ReadonlyMap<string, string | null> } | { ok: false; failure: ApiFailure };

/**
 * Sends the ids in calls of at most 200, each answered on its own. An answer that never came is asked for (`standing`: what
 * is done now, null = not readable): what is there counts as done, and after that nothing more is sent.
 */
async function inBatches(ids: readonly string[], size: number, send: (some: readonly string[]) => Promise<Sent>, standing: () => Promise<((id: string) => Answer) | null>, onProgress: (at: number) => void): Promise<Map<string, Answer>> {
  const all = new Map<string, Answer>(ids.map((id) => [id, 'untried']));
  for (let start = 0; start < ids.length; start += size) {
    const some = ids.slice(start, start + size);
    onProgress(start + some.length);
    const sent = await send(some);
    if (sent.ok) {
      for (const id of some) {
        const code = sent.answers.get(id);
        all.set(id, code === undefined ? 'unknown' : code === null ? null : { why: worded(code) });
      }
      continue;
    }
    if (!isUnsure(sent.failure)) {
      for (const id of some) all.set(id, { why: reasonOf(sent.failure) });
      continue;
    }
    const now = await standing();
    for (const id of some) all.set(id, now === null ? 'unknown' : now(id));
    break;
  }
  return all;
}

/** A rule that is gone or has ended already is as it was asked for. */
const ENDED: readonly string[] = ['ALREADY_ENDED', 'NOT_FOUND'];

function toSent(outcome: { ok: true; data: EmployeeRuleBatchResult } | { ok: false; failure: ApiFailure }, asDone: readonly string[] = []): Sent {
  if (!outcome.ok) return outcome;
  return { ok: true, answers: new Map(outcome.data.results.map(({ id, code }) => [id, code !== null && asDone.includes(code) ? null : code])) };
}

const said = (answer: Answer | undefined): Pick<Outcome, 'result' | 'why'> => (answer === null ? { result: 'done' } : typeof answer === 'object' ? { result: 'refused', why: answer.why } : { result: answer ?? 'untried' });

/** Later than every date. */
const NEVER = '9999-12-31';

interface Named {
  id: string;
  label: string;
}

/**
 * The same exemption for all of them. `again`: some were tried before, so it is read first who has it already: a second rule
 * over the same days would stand beside the first. When that cannot be read nothing is sent.
 */
export async function exemptAll(client: ApiClient, kind: ExemptionKind, people: readonly Named[], rule: EmployeeRuleDetails, again: boolean, onProgress: (at: number) => void): Promise<Outcome[]> {
  const standing = async () => {
    // An exemption of past days is there too, although the list leaves it out. The dates may have been changed since the first try (q1034-5).
    const from = rule.effective_from;
    const to = rule.effective_to ?? NEVER;
    const now = await callApi(() => readKind(client, kind, (one) => one.effective_from <= to && (one.effective_to ?? NEVER) >= from));
    if (!now.ok) return null;
    return (id: string): Answer => {
      const his = now.data.filter((one) => one.employee_id === id);
      if (his.some((one) => one.effective_from <= from && (one.effective_to ?? NEVER) >= to)) return null;
      return his.length > 0 ? { why: 'OVERLAPS' } : 'untried';
    };
  };
  const before = again ? await standing() : (): Answer => 'untried';
  if (before === null) return people.map(({ id, label }) => ({ id, label, result: 'unknown' }));
  const left = people.filter(({ id }) => before(id) === 'untried').map(({ id }) => id);
  const answers = await inBatches(left, BATCH, async (ids) => toSent(await callApi(() => scheduleApi.createRules(client, { employee_ids: [...ids], rule }))), standing, onProgress);
  return people.map(({ id, label }) => ({ id, label, ...said(before(id) === 'untried' ? answers.get(id) : before(id)) }));
}

/**
 * From today on he is judged, or pays, as everybody: every exemption of his that is listed ends, for one that is left would
 * keep him exempt. His earlier days stay: a rule ends yesterday, and only one that has not begun before today is deleted.
 * `again`: some were tried before, so only what still stands is sent.
 */
export async function endAll(client: ApiClient, people: readonly (Named & { rules: readonly EmployeeRule[] })[], today: string, again: boolean, onProgress: (at: number) => void): Promise<Outcome[]> {
  const readStanding = async () => {
    const ids = new Set<string>();
    for (const kind of EXEMPTION_KINDS) {
      const now = await callApi(() => readKind(client, kind, (rule) => isCurrent(rule, today)));
      if (!now.ok) return null;
      for (const rule of now.data) ids.add(rule.id);
    }
    return (id: string): Answer => (ids.has(id) ? 'untried' : null);
  };
  const standing = again ? await readStanding() : (): Answer => 'untried';
  if (standing === null) return people.map(({ id, label }) => ({ id, label, result: 'unknown' }));
  const gone = (id: string) => standing(id) === null;
  const rules = people.flatMap((one) => one.rules).filter(({ id }) => !gone(id));
  const begun = rules.filter((rule) => rule.effective_from < today).map(({ id }) => id);
  const ended = await inBatches(begun, BATCH, async (ids) => toSent(await callApi(() => scheduleApi.endRules(client, { rule_ids: [...ids], effective_to: addDays(today, -1) })), ENDED), readStanding, onProgress);
  const stopped = [...ended.values()].some((answer) => typeof answer === 'string');
  // Where an earlier one of his was refused, the later one stays too (q1026-10).
  const held = new Set(rules.filter(({ id }) => ended.get(id)).map((rule) => rule.employee_id));
  const coming = rules.filter((rule) => rule.effective_from >= today);
  const later = coming.filter((rule) => !held.has(rule.employee_id)).map(({ id }) => id);
  // One that begins later is taken back whole, and there is no call for several.
  const deleted = stopped
    ? new Map<string, Answer>(later.map((id) => [id, 'untried']))
    : await inBatches(later, 1, async ([id]) => {
        const failure = await callNoContent(() => scheduleApi.deleteRule(client, id!));
        return !failure || failure.code === 'NOT_FOUND' ? { ok: true, answers: new Map([[id!, null]]) } : { ok: false, failure };
      }, readStanding, (at) => onProgress(begun.length + at));
  return people.map(({ id, label, rules: his }) => {
    const answers = his.map((rule) => (gone(rule.id) ? null : ended.has(rule.id) ? ended.get(rule.id)! : deleted.has(rule.id) ? deleted.get(rule.id)! : 'untried'));
    // The refusal is said before "we do not know": it names what to do.
    const worst = answers.find((one) => one !== null && typeof one === 'object') ?? answers.find((one) => one === 'unknown') ?? answers.find((one) => one === 'untried') ?? null;
    return { id, label, ...said(worst), some: worst !== null && answers.includes(null) ? true : undefined };
  });
}
