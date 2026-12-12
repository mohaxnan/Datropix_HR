import { CircleAlertIcon, PencilLineIcon, PlusIcon, ShieldCheckIcon, UsersIcon } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { NewRoleDialog } from './RoleDialogs';
import { rolesApi } from './rolesApi';
import {
  type PermissionGroup,
  type RoleView,
  coverage,
  filledBlocks,
  groupPermissions,
  isReadOnlyRole,
  searchRoles,
  sortRoles,
} from './rolesModel';
import { Badge, useGroupLabel, usePermissionLabel, useRoleName } from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

type TypeFilter = 'all' | 'system' | 'custom';

/** How many module bars a row shows before «كل الوحدات» (nothing else is hidden behind a click). */
const BARS_SHOWN = 5;

/**
 * `/admin/roles` — every role of the company with its users and module coverage (spec 06 §1): search by
 * role name or permission, type filter, new role, compare, "who can…?", and the banner for permission
 * codes a release added that changed roles have not reviewed (D6).
 */
export function RolesPage() {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const roleName = useRoleName();
  const label = usePermissionLabel();
  const roles = useApiLoad(() => rolesApi.roles(client), [client]);
  const catalog = useApiLoad(() => rolesApi.permissions(client), [client]);
  const [query, setQuery] = useState('');
  const [type, setType] = useState<TypeFilter>('all');
  const [creating, setCreating] = useState(false);

  const canManage = permissions.can(PERMISSION.roleManage);
  const canLookup = permissions.can(PERMISSION.roleRead) && permissions.can(PERMISSION.userRead);
  const groups = useMemo(
    () => (catalog.state.status === 'ready' ? groupPermissions(catalog.state.data.permissions) : null),
    [catalog.state],
  );

  if (roles.state.status === 'failed' && roles.state.failure.kind === 'denied') {
    return (
      <>
        <PageHeader title={t('title')} />
        <ApiFailureState failure={roles.state.failure} />
      </>
    );
  }

  const all = roles.state.status === 'ready' ? sortRoles(roles.state.data.roles, roleName) : [];
  const typed = all.filter((role) => type === 'all' || (type === 'system' ? role.is_system : !role.is_system));
  const rows = searchRoles(typed, query, label);
  const newCodes = new Set(all.flatMap((role) => role.new_codes));
  const firstWithNew = all.find((role) => role.new_codes.length > 0);

  return (
    <>
      <PageHeader
        title={t('title')}
        subtitle={t('subtitle')}
        actions={
          <>
            {canLookup ? (
              <Button asChild variant="outline">
                <Link href="/admin/roles/lookup">{t('list.lookup')}</Link>
              </Button>
            ) : null}
            <Button asChild variant="outline">
              <Link href="/admin/roles/compare">{t('list.compare')}</Link>
            </Button>
          </>
        }
      />
      {canManage ? (
        // Full width on a phone, above the list (spec 06 §1 mobile); a normal button from `sm`.
        <div className="mb-4">
          <Button className="w-full sm:w-auto" onClick={() => setCreating(true)}>
            <PlusIcon aria-hidden="true" />
            {t('list.new')}
          </Button>
        </div>
      ) : null}

      {newCodes.size > 0 && firstWithNew ? (
        <div className="mb-4 flex flex-wrap items-center gap-3 rounded-input border border-info-border bg-info-bg px-4 py-3 text-sm text-info-fg">
          <CircleAlertIcon className="size-4 shrink-0" aria-hidden="true" />
          <p className="min-w-0 flex-1">{t('newCodesBanner', { count: newCodes.size })}</p>
          <Button asChild size="sm" variant="outline">
            <Link href={`/admin/roles/${encodeURIComponent(firstWithNew.code)}?view=new`}>{t('list.review')}</Link>
          </Button>
        </div>
      ) : null}

      <div className="mb-4 grid gap-4 sm:grid-cols-2">
        <Field label={t('list.search')}>
          {(control) => <Input {...control} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />}
        </Field>
        <Field label={t('type.label')}>
          {(control) => (
            <Select {...control} value={type} onChange={(event) => setType(event.target.value as TypeFilter)}>
              <option value="all">{t('type.all')}</option>
              <option value="system">{t('type.systemPlural')}</option>
              <option value="custom">{t('type.customPlural')}</option>
            </Select>
          )}
        </Field>
      </div>

      {catalog.state.status === 'failed' && roles.state.status === 'ready' ? (
        <p className="mb-4 text-sm text-muted-foreground">{t('list.catalogFailed')}</p>
      ) : null}

      {roles.state.status === 'loading' ? <LoadingState lines={5} /> : null}
      {roles.state.status === 'failed' ? <ApiFailureState failure={roles.state.failure} onRetry={roles.reload} /> : null}
      {roles.state.status === 'ready' && rows.length === 0 ? (
        <EmptyState icon={ShieldCheckIcon} title={t('list.searchNone')} />
      ) : null}
      {roles.state.status === 'ready' && rows.length > 0 ? (
        <ul className="flex flex-col gap-3">
          {rows.map(({ role, matched }) => (
            <RoleRow key={role.code} role={role} matched={matched} groups={groups} />
          ))}
        </ul>
      ) : null}

      {creating ? (
        <NewRoleDialog roles={all} onClose={() => setCreating(false)} />
      ) : null}
    </>
  );
}

function RoleRow({ role, matched, groups }: { role: RoleView; matched: string[]; groups: PermissionGroup[] | null }) {
  const { t } = useRolesTranslation();
  const roleName = useRoleName();
  const groupLabel = useGroupLabel();
  const label = usePermissionLabel();
  const [allBars, setAllBars] = useState(false);
  const name = roleName(role);
  const bars = groups ? coverage(role, groups) : null;
  const active = bars?.filter((bar) => bar.granted > 0) ?? [];
  // Modules with grants first; «كل الوحدات» shows every module (also the ones at 0).
  const shown = allBars ? (bars ?? []) : active.slice(0, BARS_SHOWN);
  const href = `/admin/roles/${encodeURIComponent(role.code)}`;

  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <Link href={href} className="text-base font-semibold text-primary underline-offset-4 hover:underline">
          {name}
        </Link>
        <Badge tone="muted">{role.is_system ? t('type.system') : t('type.custom')}</Badge>
        {role.customized ? (
          <Badge tone="warning" icon={PencilLineIcon}>
            {t('customized')}
          </Badge>
        ) : null}
        <Link
          href={`${href}?tab=users`}
          className="ms-auto inline-flex items-center gap-1.5 text-sm text-muted-foreground underline-offset-4 hover:underline"
        >
          <UsersIcon className="size-4" aria-hidden="true" />
          {t('usersCount', { count: role.user_count })}
        </Link>
      </div>
      {role.permissions.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('list.noGrants')}</p>
      ) : isReadOnlyRole(role) ? (
        <p className="text-sm text-muted-foreground">{t('list.readOnlySummary', { n: role.permissions.length })}</p>
      ) : null}
      {matched.length > 0 ? (
        <p className="text-sm">{t('list.includes', { list: matched.map(label).join('، ') })}</p>
      ) : null}
      {bars ? (
        <div className="flex flex-col gap-2">
          {/* Phone: one summary line (spec 06 §1 mobile); bars from `sm`, or when the user opens them. */}
          <p className={allBars ? 'sr-only' : 'text-sm text-muted-foreground sm:sr-only'}>
            {t('list.modulesSummary', { granted: active.length, total: bars.length })}
          </p>
          <ul className={allBars ? 'flex flex-wrap gap-x-6 gap-y-2' : 'hidden flex-wrap gap-x-6 gap-y-2 sm:flex'}>
            {shown.map((bar) => (
              <li key={bar.group} className="flex items-center gap-2 text-sm">
                <span>{t('list.coverage', { module: groupLabel(bar.group), granted: bar.granted, total: bar.total })}</span>
                <CoverageBar granted={bar.granted} total={bar.total} />
              </li>
            ))}
          </ul>
          <div>
            <Button type="button" size="sm" variant="ghost" aria-expanded={allBars} onClick={() => setAllBars((open) => !open)}>
              {allBars ? t('list.fewerModules') : t('list.allModules')}
            </Button>
          </div>
        </div>
      ) : null}
    </li>
  );
}

/** Five blocks, decorative: the "x of y" text next to it is the content (spec 06 §8.5). */
function CoverageBar({ granted, total }: { granted: number; total: number }) {
  const filled = filledBlocks(granted, total);
  return (
    <span aria-hidden="true" className="flex gap-0.5">
      {[0, 1, 2, 3, 4].map((index) => (
        <span key={index} className={index < filled ? 'h-2.5 w-2 rounded-badge bg-primary' : 'h-2.5 w-2 rounded-badge bg-muted'} />
      ))}
    </span>
  );
}
