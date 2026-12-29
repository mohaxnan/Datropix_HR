import type { Schemas } from '@datropix/api-client';
import { CircleAlertIcon, type LucideIcon, ShieldAlertIcon } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { useOptionalSession } from '@/modules/auth/session';
import { rolesApi } from './rolesApi';
import {
  type EffectiveScope,
  type GrantReach,
  type PermissionView,
  type RoleAssignment,
  type RoleView,
  groupRank,
  keyOf,
  shortRef,
} from './rolesModel';
import { useRolesTranslation } from './useRolesTranslation';

type EmployeeRef = Schemas['EmployeeRef'];

export const thClasses = 'px-4 py-3 text-start font-medium';
export const tdClasses = 'px-4 py-3 text-start align-top';

/** Picks the Arabic or English value for the active language. */
export function usePick() {
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n);
  return (ar: string, en: string) => (locale === 'ar' ? ar || en : en || ar);
}

export function useRoleName() {
  const pick = usePick();
  return (role: Pick<RoleView, 'name_ar' | 'name_en'>) => pick(role.name_ar, role.name_en);
}

/** The membership the signed-in user acts as (null before the session is known, e.g. in isolated tests). */
export function useMyMembershipId(): string | null {
  const session = useOptionalSession();
  return session?.state.status === 'signed-in' ? session.state.session.membership_id : null;
}

/** "Name · EMP-0001" in the active language (T-0141). */
export function usePersonLabel() {
  const pick = usePick();
  return (person: EmployeeRef): string => `${pick(person.full_name_ar, person.full_name_en)} · ${person.employee_code}`;
}

/**
 * How a user is shown: "You" for the signed-in user; else his name and employee number when the API sent
 * his employee record (T-0140/T-0141); a short reference only when he has none.
 */
export function useMemberLabel() {
  const { t } = useRolesTranslation();
  const me = useMyMembershipId();
  const person = usePersonLabel();
  return (id: string, employee?: EmployeeRef | null): string =>
    me && id === me ? t('common.you') : employee ? person(employee) : t('common.member', { ref: shortRef(id) });
}

/** Arabic label of a permission code; an unknown code shows as itself (and fails the label test in CI). */
export function usePermissionLabel() {
  const { t } = useRolesTranslation();
  return (code: string): string => t(`perm.${keyOf(code)}`, { defaultValue: code });
}

/**
 * A sentence some permissions carry in the editor (`permNote.<code>`), shown under the row: what happens to the company
 * while no role holds it (d700-3: no request outside the leave window can be recorded). Empty for the others.
 */
export function usePermissionNote() {
  const { t } = useRolesTranslation();
  return (code: string): string => t(`permNote.${keyOf(code)}`, { defaultValue: '' });
}

export function useGroupLabel() {
  const { t } = useRolesTranslation();
  return (group: string): string => t(`group.${group}`, { defaultValue: t('group.other') });
}

/** Tree group of a code when the catalog is not readable (same rule as the server: `alerts` joins `today`). */
export function groupOfCode(code: string): string {
  const module = code.split('.')[0] ?? code;
  return module === 'alerts' ? 'today' : module;
}

export function sortGroups(groups: Iterable<string>): string[] {
  return [...groups].sort((a, b) => groupRank(a) - groupRank(b) || a.localeCompare(b));
}

export function useReachLabel() {
  const { t } = useRolesTranslation();
  return (reach: GrantReach): string => t(`reach.${reach}`);
}

/** Names of legal entities and org units for reach texts. Either list may be refused → short refs. */
export function useOrgNames() {
  const client = useApiClient();
  const pick = usePick();
  const [entities, setEntities] = useState<ReadonlyArray<{ id: string; name_ar: string; name_en: string }> | null | undefined>();
  const [units, setUnits] = useState<ReadonlyArray<{ id: string; name_ar: string; name_en: string }> | null | undefined>();
  useEffect(() => {
    let active = true;
    void callApi(() => rolesApi.legalEntities(client)).then((outcome) => {
      if (active) setEntities(outcome.ok ? outcome.data.items : null);
    });
    void callApi(() => rolesApi.orgUnits(client)).then((outcome) => {
      if (active) setUnits(outcome.ok ? outcome.data.items : null);
    });
    return () => {
      active = false;
    };
  }, [client]);
  const { t } = useRolesTranslation();
  return {
    entities,
    units,
    entityName: (id: string | null | undefined) => {
      if (!id) return '';
      const found = entities?.find((entity) => entity.id === id);
      return found ? pick(found.name_ar, found.name_en) : t('effective.entityRef', { ref: shortRef(id) });
    },
    unitName: (id: string | null | undefined) => {
      if (!id) return '';
      const found = units?.find((unit) => unit.id === id);
      return found ? pick(found.name_ar, found.name_en) : t('effective.unitRef', { ref: shortRef(id) });
    },
  };
}

export type OrgNames = ReturnType<typeof useOrgNames>;

/** "Legal entity — Jeddah branch", "Own team"… for an assignment reach. */
export function useAssignmentText(names: OrgNames) {
  const { t } = useRolesTranslation();
  return (assignment: Pick<RoleAssignment, 'scope' | 'legal_entity_id' | 'org_unit_id'>): string =>
    t(`scopeText.${assignment.scope}`, {
      entity: names.entityName(assignment.legal_entity_id),
      unit: names.unitName(assignment.org_unit_id),
    });
}

/** "Own team in Jeddah"… for an effective reach the SERVER computed (never computed here). */
export function useEffectiveText(names: OrgNames) {
  const { t } = useRolesTranslation();
  return (scope: EffectiveScope | null): string =>
    scope
      ? t(`effective.${scope.kind}`, {
          entity: names.entityName(scope.legal_entity_id),
          unit: names.unitName(scope.org_unit_id),
        })
      : t('effective.none');
}

type Tone = 'success' | 'warning' | 'danger' | 'muted' | 'info';

const toneClasses: Record<Tone, string> = {
  success: 'border-success-border bg-success-bg text-success-fg',
  warning: 'border-warning-border bg-warning-bg text-warning-fg',
  danger: 'border-danger-border bg-danger-bg text-danger-fg',
  info: 'border-info-border bg-info-bg text-info-fg',
  muted: 'border-border bg-muted text-muted-foreground',
};

/** A badge = icon SHAPE + text (never colour alone, WCAG 1.4.1). */
export function Badge({ tone, icon: Icon, children }: { tone: Tone; icon?: LucideIcon; children: ReactNode }) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1.5 whitespace-nowrap rounded-badge border px-2 py-0.5 text-xs font-medium',
        toneClasses[tone],
      )}
    >
      {Icon ? <Icon className="size-3.5" aria-hidden="true" /> : null}
      {children}
    </span>
  );
}

/** The ⚠ marker after a sensitive permission: a shape plus visually-hidden words (no tooltip). */
export function SensitiveMark() {
  const { t } = useRolesTranslation();
  return (
    <>
      {' '}
      <ShieldAlertIcon className="inline size-4 shrink-0 text-warning-fg" aria-hidden="true" />
      <span className="sr-only">{t('common.sensitive')}</span>
    </>
  );
}

/** Permission label (+ ⚠ when sensitive). */
export function PermissionName({ code, catalog }: { code: string; catalog?: ReadonlyMap<string, PermissionView> | null }) {
  const label = usePermissionLabel();
  return (
    <span>
      {label(code)}
      {catalog?.get(code)?.sensitive ? <SensitiveMark /> : null}
    </span>
  );
}

/** A code / reference shown left-to-right inside Arabic text. */
export function Ltr({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <bdi dir="ltr" className={cn('font-mono text-xs tabular-nums', className)}>
      {children}
    </bdi>
  );
}

/** A table in a focusable, labelled scroll region (narrow screens scroll the table, not the page). */
export function TableRegion({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div
      className="relative overflow-x-auto rounded-card border border-border outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
      role="region"
      aria-label={label}
      tabIndex={0}
    >
      {children}
    </div>
  );
}

/** A polite live region for "saved" confirmations; stays mounted so the text is announced. */
export function Notice({ text }: { text: string | null }) {
  return (
    <div role="status" aria-live="polite">
      {text ? (
        <p className="mb-4 rounded-input border border-success-border bg-success-bg px-4 py-3 text-sm text-success-fg">{text}</p>
      ) : null}
    </div>
  );
}

/** A refusal sentence from the server (one per refusal code), with the codes it names. */
export function RefusalMessage({ refusal }: { refusal: { key: string; codes: string[] } }) {
  const { t } = useRolesTranslation();
  const label = usePermissionLabel();
  return (
    <div role="alert" className="flex gap-2 rounded-input border border-danger-border bg-danger-bg px-4 py-3 text-sm text-danger-fg">
      <CircleAlertIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <p>{t(`refusal.${refusal.key}`, { list: refusal.codes.map(label).join('، ') })}</p>
    </div>
  );
}

/** Catalog as a map by code (labels, sensitive marks, reach modes). */
export function catalogMap(catalog: readonly PermissionView[] | null | undefined): ReadonlyMap<string, PermissionView> | null {
  return catalog ? new Map(catalog.map((permission) => [permission.code, permission])) : null;
}
