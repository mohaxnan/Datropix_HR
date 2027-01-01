import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { loansApi } from '@/modules/loans/loansApi';
import type { LoanEntityPolicyInput, LoanPolicyEntity, LoanPolicyEntityList, LoanScopePolicy } from '@/modules/loans/loanTypes';
import type { HistorySource } from '@/modules/settings/SettingsHistory';
import { isUnsure, says } from './itemChanges';

// The loan settings a legal entity can have of its own (T-0280 S4c, server: `loans::entity_policy`). What it does not state
// follows the company, and every save sends all that it states.

export const ENTITY_FIELDS = ['max_wage_multiple', 'wage_basis', 'one_active'] as const;
export type EntityField = (typeof ENTITY_FIELDS)[number];
/** What is chosen and not saved yet. */
export type EntityDrafts = { [Field in EntityField]?: LoanScopePolicy[Field] };
type Stated = Omit<LoanEntityPolicyInput, 'expected_version'>;

export const isInherited = (policy: LoanScopePolicy, field: EntityField) => policy[`${field}_inherited`];
export const ownFields = (policy: LoanScopePolicy) => ENTITY_FIELDS.filter((field) => !isInherited(policy, field));
/** `pinned`: values of the company that the entity is to have of its own as they are. */
export const changedFields = (policy: LoanScopePolicy, drafts: EntityDrafts, pinned: readonly EntityField[] = []) =>
  ENTITY_FIELDS.filter((field) => (drafts[field] !== undefined && drafts[field] !== policy[field]) || (pinned.includes(field) && isInherited(policy, field)));

/** All that the entity states once the drafts are saved: a value nobody touched stays with the company. */
export function statedWith(policy: LoanScopePolicy, drafts: EntityDrafts, pinned: readonly EntityField[] = []): Stated {
  const changed = changedFields(policy, drafts, pinned);
  const value = <Field extends EntityField>(field: Field): LoanScopePolicy[Field] | null =>
    changed.includes(field) ? (drafts[field] ?? policy[field]) : isInherited(policy, field) ? null : policy[field];
  return { max_wage_multiple: value('max_wage_multiple'), wage_basis: value('wage_basis'), one_active: value('one_active') };
}
/** Everything as the company has it, but for these values. */
export const keepingOnly = (policy: LoanScopePolicy, fields: readonly EntityField[]): Stated => {
  const value = <Field extends EntityField>(field: Field): LoanScopePolicy[Field] | null => (fields.includes(field) ? policy[field] : null);
  return { max_wage_multiple: value('max_wage_multiple'), wage_basis: value('wage_basis'), one_active: value('one_active') };
};

const sameStated = (a: Stated, b: Stated) => ENTITY_FIELDS.every((field) => (a[field] ?? null) === (b[field] ?? null));

export type PolicySaved =
  | { kind: 'saved'; policy: LoanScopePolicy }
  /** Somebody else was faster: nothing was saved, `policy` is how it stands now. */
  | { kind: 'stale'; policy: LoanScopePolicy; changed: EntityField[] }
  | { kind: 'refused'; failure: ApiFailure }
  /** No answer came: the old values are the saved ones, or nobody knows. */
  | { kind: 'notSaved' | 'unknown' };

export async function saveEntityPolicy(client: ApiClient, entityId: string, seen: LoanScopePolicy, stated: Stated): Promise<PolicySaved> {
  const sent = await callApi(() => loansApi.setPolicyOfEntity(client, entityId, { ...stated, expected_version: seen.version ?? 0 }));
  if (sent.ok) return { kind: 'saved', policy: sent.data };
  const { failure } = sent;
  if (!isUnsure(failure) && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const after = await callApi(() => loansApi.policyOfEntity(client, entityId));
  if (!after.ok) return isUnsure(failure) ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = after.data;
  const was = statedWith(seen, {});
  const is = statedWith(now, {});
  if (sameStated(is, stated)) return { kind: 'saved', policy: now };
  if (now.version === seen.version) return { kind: 'notSaved' };
  return { kind: 'stale', policy: now, changed: ENTITY_FIELDS.filter((field) => (was[field] ?? null) !== (is[field] ?? null)) };
}

/** What can be chosen on the page: the legal entities this reader looks after, and the company's own values when he reads them. */
export interface Scopes {
  entities: LoanPolicyEntity[];
  company: boolean;
  /** null = the company's own values. */
  first: string | null;
}

/** With one legal entity its values are those of the company, unless it states some itself. */
export function scopesOf({ items, reads_company: company }: LoanPolicyEntityList, companyFirst: boolean): Scopes {
  const mine = items.filter(({ may_change }) => may_change);
  const entities = mine.length > 0 ? mine : items;
  if (company && items.length < 2 && !items[0]?.edited) return { entities: [], company, first: null };
  return { entities, company, first: company && companyFirst ? null : (entities[0]?.id ?? null) };
}

/** The log of one legal entity: its values under the keys of the company's settings. */
export const entityHistory = (entityId: string, unset: string): HistorySource => ({
  entityType: 'loan_entity_policy',
  unset,
  read: (event) => {
    const of = (side: unknown) => (side ?? {}) as Record<string, unknown>;
    const [before, after] = [of(event.before), of(event.after)];
    if ((after.legal_entity_id ?? before.legal_entity_id) !== entityId) return null;
    const changed = ENTITY_FIELDS.filter((field) => (before[field] ?? null) !== (after[field] ?? null));
    const byKey = (side: Record<string, unknown>) => Object.fromEntries(changed.map((field) => [`loans.${field}`, side[field] ?? null])) as typeof event.before;
    return { ...event, before: byKey(before), after: byKey(after) };
  },
});
