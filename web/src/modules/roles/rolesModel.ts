import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';

/** Contract shapes of the role editor (T-0145, `/v1/access/*`). */
export type PermissionView = Schemas['PermissionView'];
export type RoleView = Schemas['RoleView'];
export type RoleGrant = Schemas['RoleGrant'];
export type GrantReach = Schemas['GrantReach'];
export type RoleTemplate = Schemas['RoleTemplate'];
export type ScopeKind = Schemas['ScopeKind'];
export type Member = Schemas['Member'];
export type RoleAssignment = Schemas['RoleAssignment'];
export type EffectivePermission = Schemas['EffectivePermission'];
export type EffectiveScope = Schemas['EffectiveScope'];
export type GrantSource = Schemas['GrantSource'];
export type PermissionHolder = Schemas['PermissionHolder'];
export type RoleGrantsChange = Schemas['RoleGrantsChange'];

export const GRANT_REACHES: readonly GrantReach[] = ['SELF', 'TEAM', 'ASSIGNED'];
export const SCOPE_KINDS: readonly ScopeKind[] = ['ALL', 'LEGAL_ENTITY', 'ORG_UNIT', 'TEAM', 'SELF'];
export const ROLE_TEMPLATES: readonly RoleTemplate[] = ['READ_ONLY', 'BRANCH_SUPERVISOR', 'ATTENDANCE_OFFICER', 'PAYROLL_MAKER'];

/** The default roles, in the fixed order of spec 06 §1. */
export const SYSTEM_ROLE_ORDER = ['owner', 'hr_admin', 'hr_officer', 'manager', 'employee'] as const;
export const OWNER_ROLE = 'owner';

/** Tree groups (contract `PermissionView.group`) in the order of spec 06 §8.3. Unknown groups follow, A→Z. */
export const GROUP_ORDER = [
  'people',
  'time',
  'leave',
  'payroll',
  'loans',
  'eos',
  'custody',
  'discipline',
  'letters',
  'approvals',
  'reports',
  'today',
  'selfservice',
  'platform',
] as const;

/**
 * Codes that are always about the holder himself (spec 06 §8.3 "لا (ذاتي)"). The contract sends them
 * with `scoped: false` like company-wide codes; the UI says «لنفسه فقط» for them instead.
 */
export const SELF_ONLY_CODES: ReadonlySet<string> = new Set([
  'time.correction.submit',
  'leave.request.submit',
  'payroll.payslip.read_own',
  'payroll.trip.request',
  'payroll.ticket.request',
  'loans.loan.request',
  'letters.letter.request',
  'approvals.request.submit',
  'approvals.delegation.manage_own',
  'alerts.notification.read_own',
  'selfservice.summary.read',
]);

/**
 * Codes about people whose module still checks company-wide only (T-0145 decision 1, follow-up
 * T-0145b): the server refuses SELF / TEAM for them (`scoped: false`). The UI says so plainly
 * instead of offering a reach it would refuse. When the contract flips `scoped` to true, the select
 * appears by itself (`scoped` wins).
 */
export const REACH_NOT_YET_CODES: ReadonlySet<string> = new Set([
  'people.employee.read',
  'people.employee.write',
  'time.shift.manage',
  'payroll.run.read',
  'payroll.run.manage',
  'payroll.run.edit_amounts',
  'payroll.run.pay_outside',
  'payroll.component.manage',
  'eos.settlement.read',
  'eos.settlement.manage',
  'eos.settlement.export',
]);

/** How the reach of one permission is shown in the tree. */
export type ReachMode = 'select' | 'self' | 'notYet' | 'flat';

export function reachMode(permission: Pick<PermissionView, 'code' | 'scoped'>): ReachMode {
  if (permission.scoped) return 'select';
  if (SELF_ONLY_CODES.has(permission.code)) return 'self';
  if (REACH_NOT_YET_CODES.has(permission.code)) return 'notYet';
  return 'flat';
}

/** i18n keys cannot contain dots: `payroll.run.lock` → `payroll_run_lock`. */
export function keyOf(code: string): string {
  return code.replaceAll('.', '_');
}

export function groupRank(group: string): number {
  const index = (GROUP_ORDER as readonly string[]).indexOf(group);
  return index === -1 ? GROUP_ORDER.length : index;
}

export interface PermissionGroup {
  group: string;
  permissions: PermissionView[];
}

/** Catalog → groups in tree order; codes keep the catalog order (by code) inside a group. */
export function groupPermissions(catalog: readonly PermissionView[]): PermissionGroup[] {
  const byGroup = new Map<string, PermissionView[]>();
  for (const permission of catalog) {
    const list = byGroup.get(permission.group) ?? [];
    list.push(permission);
    byGroup.set(permission.group, list);
  }
  return [...byGroup.entries()]
    .sort(([a], [b]) => groupRank(a) - groupRank(b) || a.localeCompare(b))
    .map(([group, permissions]) => ({ group, permissions }));
}

/** Default roles in fixed order, then custom roles A→Z by their name in the active language. */
export function sortRoles(roles: readonly RoleView[], nameOf: (role: RoleView) => string): RoleView[] {
  const rank = (role: RoleView) => {
    const index = (SYSTEM_ROLE_ORDER as readonly string[]).indexOf(role.code);
    return role.is_system ? (index === -1 ? SYSTEM_ROLE_ORDER.length : index) : SYSTEM_ROLE_ORDER.length + 1;
  };
  return [...roles].sort((a, b) => rank(a) - rank(b) || nameOf(a).localeCompare(nameOf(b)));
}

/** The editor's working copy of a role's grants: code → reach. */
export type Draft = ReadonlyMap<string, GrantReach>;

export function draftOf(grants: readonly RoleGrant[]): Map<string, GrantReach> {
  return new Map(grants.map((grant) => [grant.code, grant.reach]));
}

export function grantsOf(draft: Draft): RoleGrant[] {
  return [...draft.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([code, reach]) => ({ code, reach }));
}

export interface DraftChanges {
  added: RoleGrant[];
  removed: string[];
  reachChanged: Array<{ code: string; from: GrantReach; to: GrantReach }>;
}

/** What saving `draft` would change against the saved `grants` (the save review dialog, spec 06 §2.1). */
export function diffGrants(saved: readonly RoleGrant[], draft: Draft): DraftChanges {
  const before = draftOf(saved);
  const added: RoleGrant[] = [];
  const reachChanged: DraftChanges['reachChanged'] = [];
  for (const [code, reach] of draft) {
    const old = before.get(code);
    if (old === undefined) added.push({ code, reach });
    else if (old !== reach) reachChanged.push({ code, from: old, to: reach });
  }
  const removed = [...before.keys()].filter((code) => !draft.has(code));
  const byCode = (a: { code: string }, b: { code: string }) => a.code.localeCompare(b.code);
  return { added: added.sort(byCode), removed: removed.sort(), reachChanged: reachChanged.sort(byCode) };
}

export function hasChanges(changes: DraftChanges): boolean {
  return changes.added.length + changes.removed.length + changes.reachChanged.length > 0;
}

/** The reach a newly ticked permission gets: «حسب التعيين» (spec 06 D1), the only one non-scoped codes accept. */
export const DEFAULT_REACH: GrantReach = 'ASSIGNED';

/** "Grant all with reach X" for one group: scoped codes take X, the others ASSIGNED (the only reach they accept). */
export function grantAll(draft: Draft, permissions: readonly PermissionView[], reach: GrantReach): Map<string, GrantReach> {
  const next = new Map(draft);
  for (const permission of permissions) next.set(permission.code, permission.scoped ? reach : DEFAULT_REACH);
  return next;
}

export function removeAll(draft: Draft, permissions: readonly PermissionView[]): Map<string, GrantReach> {
  const next = new Map(draft);
  for (const permission of permissions) next.delete(permission.code);
  return next;
}

/** Module coverage: granted / total codes of each group (the list page bars, spec 06 §1). */
export function coverage(role: Pick<RoleView, 'permissions'>, groups: readonly PermissionGroup[]) {
  const granted = new Set(role.permissions);
  return groups.map(({ group, permissions }) => ({
    group,
    total: permissions.length,
    granted: permissions.filter((permission) => granted.has(permission.code)).length,
  }));
}

/** 0–5 filled blocks for a coverage bar (decorative; the "x of y" text carries the meaning). */
export function filledBlocks(granted: number, total: number): number {
  if (total === 0 || granted === 0) return 0;
  return Math.max(1, Math.round((granted / total) * 5));
}

/** Whether a role is only about reading: every granted code is a `.read` or report code (list summary line). */
export function isReadOnlyRole(role: Pick<RoleView, 'permissions'>): boolean {
  return role.permissions.length > 0 && role.permissions.every((code) => /\.read(_own)?$/.test(code));
}

/** Role list search: by role name (ar/en) and by permission label/code; returns the matched codes per role. */
export function searchRoles(
  roles: readonly RoleView[],
  query: string,
  permissionLabel: (code: string) => string,
): Array<{ role: RoleView; matched: string[] }> {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return roles.map((role) => ({ role, matched: [] }));
  const hits: Array<{ role: RoleView; matched: string[] }> = [];
  for (const role of roles) {
    const byName = [role.name_ar, role.name_en].some((name) => name.toLocaleLowerCase().includes(needle));
    const matched = role.permissions.filter(
      (code) => code.includes(needle) || permissionLabel(code).toLocaleLowerCase().includes(needle),
    );
    if (byName || matched.length > 0) hits.push({ role, matched });
  }
  return hits;
}

/** Filter of the permission tree (spec 06 §2.1 «عرض»). */
export type TreeView = 'all' | 'granted' | 'notGranted' | 'new';

export function permissionVisible(
  permission: PermissionView,
  { view, query, draft, newCodes, label }: { view: TreeView; query: string; draft: Draft; newCodes: ReadonlySet<string>; label: string },
): boolean {
  if (view === 'granted' && !draft.has(permission.code)) return false;
  if (view === 'notGranted' && draft.has(permission.code)) return false;
  if (view === 'new' && !newCodes.has(permission.code)) return false;
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return true;
  return permission.code.includes(needle) || label.toLocaleLowerCase().includes(needle);
}

/** Rows of the compare view: one per code either role grants; `same` marks equal grants. */
export function compareRoles(a: Pick<RoleView, 'grants'>, b: Pick<RoleView, 'grants'>, catalog: readonly PermissionView[]) {
  const left = draftOf(a.grants);
  const right = draftOf(b.grants);
  const known = catalog.map((permission) => permission.code);
  const extra = [...new Set([...left.keys(), ...right.keys()])].filter((code) => !known.includes(code)).sort();
  return [...known, ...extra]
    .filter((code) => left.has(code) || right.has(code))
    .map((code) => {
      const ra = left.get(code) ?? null;
      const rb = right.get(code) ?? null;
      return { code, a: ra, b: rb, same: ra === rb };
    });
}

// --- Assignment -----------------------------------------------------------------------------------

/** The usual assignment reach of a role (spec 06 §5 default). */
export function defaultScopeFor(roleCode: string): ScopeKind {
  if (roleCode === 'owner' || roleCode === 'hr_admin' || roleCode === 'hr_officer') return 'ALL';
  if (roleCode === 'manager') return 'TEAM';
  return 'SELF';
}

export interface ScopeDraft {
  scope: ScopeKind;
  legalEntityId: string;
  orgUnitId: string;
}

/** Field → i18n key of the problem (under `assign.error.`), checked before calling the server. */
export function validateScope(draft: ScopeDraft, roleCode: string): Partial<Record<'scope' | 'legalEntityId' | 'orgUnitId', string>> {
  const errors: Partial<Record<'scope' | 'legalEntityId' | 'orgUnitId', string>> = {};
  if (roleCode === OWNER_ROLE && draft.scope !== 'ALL') errors.scope = 'OWNER_REQUIRES_ALL';
  if (draft.scope === 'LEGAL_ENTITY' && !draft.legalEntityId) errors.legalEntityId = 'REQUIRED';
  if (draft.scope === 'ORG_UNIT' && !draft.orgUnitId) errors.orgUnitId = 'REQUIRED';
  return errors;
}

export function scopeBody(draft: ScopeDraft) {
  return {
    scope: draft.scope,
    legal_entity_id: draft.scope === 'LEGAL_ENTITY' ? draft.legalEntityId : null,
    org_unit_id: draft.scope === 'ORG_UNIT' ? draft.orgUnitId : null,
  };
}

/** Members holding `roleCode`, with that assignment. */
export function holdersOf(members: readonly Member[], roleCode: string) {
  return members.flatMap((member) => {
    const assignment = member.roles.find((role) => role.role_code === roleCode);
    return assignment ? [{ member, assignment }] : [];
  });
}

// --- Server refusals → one clear sentence each ------------------------------------------------------

/**
 * One message per refusal of the role editor / assignment endpoints (contract descriptions). Returns
 * an i18n key under `refusal.` plus, for NOT_HELD, the codes the caller does not hold. `null` = no
 * specific sentence (the generic save failure shows).
 */
export function refusalOf(failure: ApiFailure): { key: string; codes: string[] } | null {
  const details = failure.details;
  const notHeld = details.filter((detail) => detail.code === 'NOT_HELD').map((detail) => detail.field);
  if (notHeld.length > 0) return { key: 'NOT_HELD', codes: notHeld };
  const first = (code: string, field?: string) =>
    details.find((detail) => detail.code === code && (field === undefined || detail.field === field));
  const known: Array<[string, string | undefined, string]> = [
    ['SELF_ESCALATION', undefined, 'SELF_ESCALATION'],
    ['STALE_VERSION', undefined, 'STALE_VERSION'],
    ['READ_ONLY', 'copy_from_role_code', 'COPY_OWNER'],
    ['READ_ONLY', undefined, 'READ_ONLY'],
    ['NOT_SYSTEM_ROLE', undefined, 'NOT_SYSTEM_ROLE'],
    ['SYSTEM_ROLE', 'role_code', 'SYSTEM_ROLE_DELETE'],
    ['SYSTEM_ROLE', undefined, 'SYSTEM_ROLE_RENAME'],
    ['ROLE_IN_USE', undefined, 'ROLE_IN_USE'],
    ['ROLE_ON_TASK', undefined, 'ROLE_ON_TASK'],
    ['ROLE_NAMED', undefined, 'ROLE_NAMED'],
    ['TAKEN', undefined, 'TAKEN'],
    ['NOT_SCOPED', undefined, 'NOT_SCOPED'],
    ['UNKNOWN_PERMISSION', undefined, 'UNKNOWN_PERMISSION'],
    ['DUPLICATE', undefined, 'DUPLICATE'],
    ['UNKNOWN_ROLE', undefined, 'UNKNOWN_ROLE'],
    ['NOT_ALLOWED', 'copy_from_role_code', 'COPY_AND_TEMPLATE'],
    ['ALREADY_ASSIGNED', undefined, 'ALREADY_ASSIGNED'],
    ['LAST_OWNER', undefined, 'LAST_OWNER'],
    ['OWNER_REQUIRES_ALL', undefined, 'OWNER_REQUIRES_ALL'],
    ['TOO_LONG', undefined, 'TOO_LONG'],
  ];
  for (const [code, field, key] of known) {
    const detail = first(code, field);
    if (detail) return { key, codes: detail.field.includes('.') ? [detail.field] : [] };
  }
  const unknownRef = details.find(
    (detail) => (detail.field === 'legal_entity_id' || detail.field === 'org_unit_id') && detail.code === 'UNKNOWN',
  );
  if (unknownRef) return { key: unknownRef.field === 'legal_entity_id' ? 'UNKNOWN_ENTITY' : 'UNKNOWN_UNIT', codes: [] };
  if (failure.kind === 'denied') return { key: 'FORBIDDEN', codes: [] };
  if (failure.code === 'NOT_FOUND') return { key: 'NOT_FOUND', codes: [] };
  return null;
}

// --- Effective reach text ---------------------------------------------------------------------------

/** i18n key (under `scope.`) and the names it needs for one effective scope (computed by the server). */
export function effectiveScopeKey(scope: EffectiveScope): { key: string; entityId: string | null; unitId: string | null } {
  return { key: scope.kind, entityId: scope.legal_entity_id, unitId: scope.org_unit_id };
}

/** Membership → short reference, the way other screens show users until names come (T-0096). */
export function shortRef(id: string): string {
  return `#${id.replace(/-/g, '').slice(-8).toUpperCase()}`;
}

// --- Change log (audit events of a role) ------------------------------------------------------------

type JsonObject = Record<string, unknown>;

function grantListOf(value: unknown): RoleGrant[] | null {
  if (!value || typeof value !== 'object') return null;
  const grants = (value as JsonObject).grants;
  if (!Array.isArray(grants)) return null;
  return grants.flatMap((grant) => {
    if (!grant || typeof grant !== 'object') return [];
    const { code, reach } = grant as JsonObject;
    return typeof code === 'string' && (reach === 'SELF' || reach === 'TEAM' || reach === 'ASSIGNED') ? [{ code, reach }] : [];
  });
}

/** Before/after grants of an audit event → the same three lists as the save review (null = no grants in it). */
export function eventChanges(before: unknown, after: unknown): DraftChanges | null {
  const old = grantListOf(before);
  const next = grantListOf(after);
  if (!old && !next) return null;
  return diffGrants(old ?? [], draftOf(next ?? []));
}

export function eventReason(after: unknown): string | null {
  if (!after || typeof after !== 'object') return null;
  const reason = (after as JsonObject).reason;
  return typeof reason === 'string' && reason.trim() ? reason : null;
}

/** Role-related audit actions shown in the role's history (backend `access::change_log`). */
export const ROLE_LOG_ACTIONS = [
  'access.role.create',
  'access.role.update',
  'access.role.grants_update',
  'access.role.restore_defaults',
  'access.role.delete',
  'access.system_role.sync',
  'security_alert.role.sensitive_grant',
] as const;

/** CSV text → a download (the export endpoint returns the file as JSON text, like the WPS file). */
export function downloadText(fileName: string, contentType: string, content: string): void {
  const blob = new Blob([content], { type: contentType });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = fileName;
  document.body.append(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}
