import type { ApiClient } from '@datropix/api-client';
import { callApi } from '@/lib/apiResult';
import { readUnits } from '@/lib/numbers';
import { payrollApi } from '../../payrollApi';
import type { TicketPayment, TicketPolicy } from '../../payrollTypes';
import { type Outcome, isUnsure, says } from '../items/itemChanges';

// The annual ticket policy (T-0282, server: `payroll::ticket_policy`). Policy and costs have one version, so a save whose own
// values nobody touched is sent again with the version of now; only a value that somebody else changed is given back.

export const PAYMENTS: readonly TicketPayment[] = ['YEARLY', 'BY_CONTRACT'];
export const MAX_MEMBERS = 10;
/** Contract `TicketCostInput`. */
const MAX_COST = 1_000_000_000;

export type PolicyOutcome = Exclude<Outcome<TicketPolicy>, { kind: 'gone' | 'differs' }>;

/** What the form holds; the number as it is typed. */
export interface PolicyDraft {
  pays: TicketPayment | '';
  family: boolean;
  members: string;
}
export type PolicyField = keyof PolicyDraft;
export const FIELDS: readonly PolicyField[] = ['family', 'members', 'pays'];

export const draftOf = (policy: TicketPolicy): PolicyDraft => ({
  pays: policy.pays ?? '',
  family: policy.includes_family,
  members: policy.includes_family ? String(policy.max_family_members) : '',
});

const count = (typed: string) => readUnits(typed, { decimals: 0, digits: 4 });

/** Without family the number does not count, whatever stands in the hidden field. */
function differs(a: PolicyDraft, b: PolicyDraft, field: PolicyField): boolean {
  if (field !== 'members') return a[field] !== b[field];
  return a.family && b.family && (count(a.members) ?? a.members.trim()) !== (count(b.members) ?? b.members.trim());
}
export const changedFields = (a: PolicyDraft, b: PolicyDraft): PolicyField[] => FIELDS.filter((field) => differs(a, b, field));

/** The values somebody else changed, in place of what was typed in the same fields. */
export function rebased(typed: PolicyDraft, base: PolicyDraft, now: PolicyDraft): { draft: PolicyDraft; taken: PolicyField[] } {
  const taken = changedFields(base, now);
  return { draft: { ...typed, ...Object.fromEntries(taken.map((field) => [field, now[field]])), ...(taken.includes('family') ? { members: now.members } : {}) }, taken };
}

export type DraftErrors = Partial<Record<PolicyField, 'required' | 'membersRange' | 'membersTooMany'>>;

export function checkDraft(draft: PolicyDraft): DraftErrors {
  const errors: DraftErrors = {};
  if (!draft.pays) errors.pays = 'required';
  if (draft.family) {
    const members = count(draft.members);
    if (!draft.members.trim()) errors.members = 'required';
    else if (members !== null && members > MAX_MEMBERS) errors.members = 'membersTooMany';
    else if (members === null || members < 1) errors.members = 'membersRange';
  }
  return errors;
}

/** A typed cost in halalas; 0 is a cost too. null = not an amount, or over the limit. */
export function parseCost(typed: string): number | null {
  const halalas = readUnits(typed, { decimals: 2, digits: 8, money: true });
  return halalas !== null && halalas >= 0 && halalas <= MAX_COST ? halalas : null;
}

export const costOf = (policy: TicketPolicy, nationality: string): number | null => policy.costs.find((cost) => cost.nationality === nationality)?.amount ?? null;

interface Change {
  send: (version: number) => ReturnType<typeof payrollApi.setTicketPolicy>;
  /** The policy is as this change wanted it. */
  holds: (policy: TicketPolicy) => boolean;
  /** Nobody else changed the values this change is about. */
  untouched: (policy: TicketPolicy) => boolean;
}

/** What the page knew when the typing began, and what it knows now: the other card may have saved and read in between. */
export interface Known {
  from: TicketPolicy;
  now: TicketPolicy;
}

async function save(client: ApiClient, known: TicketPolicy, change: Change): Promise<PolicyOutcome> {
  // Somebody else's value is already on the page: the server would take ours without a word.
  if (!change.untouched(known) && !change.holds(known)) return { kind: 'stale', item: known };
  let { version } = known;
  for (let again = true; ; again = false) {
    const outcome = await callApi(() => change.send(version));
    if (outcome.ok) return { kind: 'saved', item: outcome.data };
    const { failure } = outcome;
    const unsure = isUnsure(failure);
    if (!unsure && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
    const now = await callApi(() => payrollApi.ticketPolicy(client));
    if (!now.ok) return unsure ? { kind: 'unknown' } : { kind: 'refused', failure };
    if (change.holds(now.data)) return { kind: 'saved', item: now.data };
    if (!change.untouched(now.data)) return { kind: 'stale', item: now.data };
    if (unsure) return { kind: 'notSaved' };
    if (!again) return { kind: 'stale', item: now.data };
    version = now.data.version;
  }
}

/** Saves a draft that was checked. */
export function savePolicy(client: ApiClient, { from, now: known }: Known, draft: PolicyDraft): Promise<PolicyOutcome> {
  const values = { pays: draft.pays as TicketPayment, includes_family: draft.family, max_family_members: draft.family ? (count(draft.members) ?? 0) : 0 };
  return save(client, known, {
    send: (expected_version) => payrollApi.setTicketPolicy(client, { ...values, expected_version }),
    holds: (now) => changedFields(draftOf(now), draft).length === 0,
    untouched: (now) => changedFields(draftOf(now), draftOf(from)).length === 0,
  });
}

/** null empties the cost: then no amount is known for a ticket of this nationality, as before one was ever typed. */
export function saveCost(client: ApiClient, { from, now: known }: Known, nationality: string, amount: number | null): Promise<PolicyOutcome> {
  return save(client, known, {
    send: (expected_version) => payrollApi.setTicketCost(client, nationality, { amount, expected_version }),
    holds: (now) => costOf(now, nationality) === amount,
    untouched: (now) => costOf(now, nationality) === costOf(from, nationality),
  });
}
