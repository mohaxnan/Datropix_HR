import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { isMonth } from '../paths';

/**
 * Pay groups (T-0250 S1), as the server rules them (`/v1/payroll/pay-groups`, contract `listPayGroups`,
 * `createPayGroup`, `updatePayGroup`, `placePayGroupMember`, `createPayGroupRun`). Pure: no React, no client.
 * Each legal entity has exactly one default group, always on, that pays everybody not placed elsewhere.
 */

export type PayGroup = Schemas['PayGroup'];
export type RunPayGroup = Schemas['RunPayGroup'];
export type PayGroupMember = Schemas['PayGroupMember'];

/** The server takes names of 1-100 characters. */
export const GROUP_NAME_MAX = 100;

export const cleanName = (text: string): string => text.trim().replace(/\s+/g, ' ');

/** null when the server would take the name; else the i18n key of the problem (`payroll:groups.err.<key>`). */
export function groupNameProblem(text: string, { required }: { required: boolean }): 'nameRequired' | 'nameLong' | null {
  const length = [...cleanName(text)].length;
  if (length === 0) return required ? 'nameRequired' : null;
  return length > GROUP_NAME_MAX ? 'nameLong' : null;
}

/** The name every default group starts with (migration 0110); another one was chosen by the company. */
const STARTING_NAME = 'المجموعة الأساسية';
export const isRenamedDefault = (group: PayGroup): boolean => group.is_default && group.name_ar !== STARTING_NAME;

/** The groups of one legal entity, in the server's order: the default one first, then by Arabic name. */
export const groupsOf = (groups: readonly PayGroup[], legalEntityId: string): PayGroup[] =>
  groups
    .filter((group) => group.legal_entity_id === legalEntityId)
    .sort((a, b) => Number(b.is_default) - Number(a.is_default) || a.name_ar.localeCompare(b.name_ar, 'ar'));

/** The groups a new run or a placement may name: those that are on. */
export const openGroupsOf = (groups: readonly PayGroup[], legalEntityId: string): PayGroup[] =>
  groupsOf(groups, legalEntityId).filter((group) => group.active);

/**
 * A legal entity (or, without one, the company) has a group besides the default ones: only then the screens name
 * the group of a run and offer it as a filter. A company that never made a group sees no change.
 */
export const hasOwnGroups = (groups: readonly PayGroup[], legalEntityId?: string | null): boolean =>
  groups.some((group) => !group.is_default && (!legalEntityId || group.legal_entity_id === legalEntityId));

/** A new run asks for the group only where there is a choice: an own group of the entity that is on. */
export const hasGroupChoice = (groups: readonly PayGroup[], legalEntityId: string): boolean =>
  openGroupsOf(groups, legalEntityId).some((group) => !group.is_default);

/** The group of a run is named when it is not the default one, or when its legal entity has other groups. */
export function showsRunGroup(
  run: { legal_entity_id: string; pay_group?: RunPayGroup | null },
  groups: readonly PayGroup[],
): run is { legal_entity_id: string; pay_group: RunPayGroup } {
  return !!run.pay_group && (!run.pay_group.is_default || hasOwnGroups(groups, run.legal_entity_id));
}

const has = (failure: ApiFailure, field: string, code: string) =>
  failure.details.some((detail) => detail.field === field && detail.code === code);

/** The month a refusal names in a detail `<prefix><YYYY-MM>`; null when it names none. */
function monthIn(failure: ApiFailure, prefix: string): string | null {
  const month = failure.details.find(({ field }) => field.startsWith(prefix))?.field.slice(prefix.length) ?? '';
  return isMonth(month) ? month : null;
}

/** Why a group is not turned off (409 on `active`), each with its own sentence (`payroll:groups.off.<code>`). */
export const TURN_OFF_REFUSALS = ['GROUP_HAS_UNRUN_MONTHS', 'HAS_MEMBERS', 'OPEN_RUN', 'DEFAULT_GROUP'] as const;
export type TurnOffRefusal = (typeof TURN_OFF_REFUSALS)[number];

/**
 * What refused turning a group off; null = another failure, shown as it is. GROUP_HAS_UNRUN_MONTHS names the past
 * month a member still has no run for (detail `unrun_month:<YYYY-MM>`).
 */
export function turnOffRefusal(failure: ApiFailure | null | undefined): { code: TurnOffRefusal; month: string | null } | null {
  if (!failure || failure.code !== 'CONFLICT') return null;
  const code = TURN_OFF_REFUSALS.find((candidate) => has(failure, 'active', candidate));
  return code ? { code, month: code === 'GROUP_HAS_UNRUN_MONTHS' ? monthIn(failure, 'unrun_month:') : null } : null;
}

/** Why an employee is not placed in a group, each with its own sentence (`payroll:groups.place.err.<code>`). */
export type PlaceRefusal = 'MONTH_OPENED' | 'GROUP_OFF' | 'ALREADY_IN_GROUP' | 'NOT_IN_LEGAL_ENTITY' | 'SHEET_CONFIRMED' | 'MOVED_MEANWHILE';

/**
 * What refused a placement; null = another failure. MONTH_OPENED names the month a run of his old or new group
 * covers already (detail `opened_month:<YYYY-MM>`).
 */
export function placeRefusal(failure: ApiFailure | null | undefined): { code: PlaceRefusal; month: string | null } | null {
  if (!failure) return null;
  if (failure.code === 'CONFLICT') {
    if (has(failure, 'from_month', 'MONTH_OPENED')) return { code: 'MONTH_OPENED', month: monthIn(failure, 'opened_month:') };
    if (has(failure, 'from_month', 'SHEET_CONFIRMED')) return { code: 'SHEET_CONFIRMED', month: null };
    if (has(failure, 'pay_group_id', 'GROUP_OFF')) return { code: 'GROUP_OFF', month: null };
    if (has(failure, 'expected_pay_group_id', 'MOVED_MEANWHILE')) return { code: 'MOVED_MEANWHILE', month: null };
    if (has(failure, 'pay_group_id', 'ALREADY_IN_GROUP')) return { code: 'ALREADY_IN_GROUP', month: null };
  }
  return has(failure, 'employee_id', 'NOT_IN_LEGAL_ENTITY') ? { code: 'NOT_IN_LEGAL_ENTITY', month: null } : null;
}

/**
 * 409 `month` MEMBER_MONTH_UNRUN on a new run: somebody is paid by the group from an earlier month it has no run
 * for, and a group never adds a run before its latest one. `month` = the oldest such month (detail
 * `unrun_month:<YYYY-MM>`), to be run or skipped first; null when the answer names none. null = another failure.
 */
export function unrunMonthRefusal(failure: ApiFailure | null | undefined): { month: string | null } | null {
  if (!failure || failure.code !== 'CONFLICT' || !has(failure, 'month', 'MEMBER_MONTH_UNRUN')) return null;
  return { month: monthIn(failure, 'unrun_month:') };
}

/**
 * Has the pay group a live run of a month after `month`? The server then refuses a run of `month`
 * (409 EARLIER_THAN_LATEST), so no screen offers to create it. A trial run holds no month order.
 */
export const hasLaterRun = (runs: ReadonlyArray<{ month: string; is_trial?: boolean }>, month: string): boolean =>
  runs.some((run) => !run.is_trial && run.month > month);

export type PayGroupUnrunMonth = Schemas['PayGroupUnrunMonth'];

/** The groups with a month they never ran, as the month check and the month state send them; none when left out. */
export const unrunGroupsOf = (answer: { unrun_pay_group_months?: PayGroupUnrunMonth[] } | null | undefined): PayGroupUnrunMonth[] =>
  (answer?.unrun_pay_group_months ?? []).filter(({ month }) => isMonth(month));

/** 409 `name_ar` DUPLICATE: the legal entity has a group of this name. */
export const nameTaken = (failure: ApiFailure | null | undefined): boolean => !!failure && has(failure, 'name_ar', 'DUPLICATE');

/** 409 `pay_group_id` GROUP_OFF: the group was turned off meanwhile; no new run for it. */
export const groupIsOff = (failure: ApiFailure | null | undefined): boolean =>
  !!failure && failure.code === 'CONFLICT' && has(failure, 'pay_group_id', 'GROUP_OFF');

/** Whom a pay group can hand somebody over to: the other groups of its legal entity that are in use. */
export const otherGroups = (groups: readonly PayGroup[], from: PayGroup) => groups.filter((one) => one.id !== from.id && one.legal_entity_id === from.legal_entity_id && one.active);
