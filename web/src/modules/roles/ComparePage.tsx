import { useMemo, useState } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { BackLink } from './RolePage';
import { rolesApi } from './rolesApi';
import { type GrantReach, compareRoles, sortRoles } from './rolesModel';
import { PermissionName, TableRegion, catalogMap, tdClasses, thClasses, useReachLabel, useRoleName } from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

/**
 * `/admin/roles/compare?a=…&b=…` — two roles side by side (spec 06 §2.5), only the rows that differ
 * unless «عرض المتطابق أيضاً». Read only. The picks live in the URL (shareable, Back works).
 */
export function ComparePage() {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const roleName = useRoleName();
  const reachLabel = useReachLabel();
  const search = useLocationSearch();
  const params = new URLSearchParams(search);
  const a = params.get('a') ?? '';
  const b = params.get('b') ?? '';
  const [showSame, setShowSame] = useState(false);
  const roles = useApiLoad(() => rolesApi.roles(client), [client]);
  const catalog = useApiLoad(() => rolesApi.permissions(client), [client]);
  const byCode = useMemo(() => catalogMap(catalog.state.status === 'ready' ? catalog.state.data.permissions : null), [catalog.state]);

  function pick(key: 'a' | 'b', value: string) {
    const next = new URLSearchParams(window.location.search);
    if (value) next.set(key, value);
    else next.delete(key);
    navigate(`/admin/roles/compare${next.size > 0 ? `?${next.toString()}` : ''}`, { replace: true });
  }

  if (roles.state.status === 'loading') return <LoadingState lines={6} />;
  if (roles.state.status === 'failed') {
    return (
      <>
        <BackLink />
        <PageHeader title={t('compare.title')} />
        <ApiFailureState failure={roles.state.failure} onRetry={roles.reload} />
      </>
    );
  }
  const all = sortRoles(roles.state.data.roles, roleName);
  const roleA = all.find((role) => role.code === a);
  const roleB = all.find((role) => role.code === b);
  const rows = roleA && roleB && byCode ? compareRoles(roleA, roleB, [...byCode.values()]) : null;
  const shown = rows ? rows.filter((row) => showSame || !row.same) : [];
  const cell = (reach: GrantReach | null) =>
    reach ? (
      reachLabel(reach)
    ) : (
      <span className="text-muted-foreground">
        <span aria-hidden="true">—</span>
        <span className="sr-only">{t('compare.notGranted')}</span>
      </span>
    );

  return (
    <>
      <BackLink />
      <PageHeader title={t('compare.title')} />
      <div className="mb-4 grid gap-4 sm:grid-cols-2">
        {(['a', 'b'] as const).map((key) => (
          <Field key={key} label={key === 'a' ? t('compare.roleA') : t('compare.roleB')}>
            {(control) => (
              <Select {...control} value={key === 'a' ? a : b} onChange={(event) => pick(key, event.target.value)}>
                <option value="">{t('compare.pick')}</option>
                {all.map((role) => (
                  <option key={role.code} value={role.code}>
                    {roleName(role)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ))}
      </div>
      <label className="mb-4 flex min-h-(--control-height) items-center gap-2 text-sm font-medium">
        <input type="checkbox" className="size-4 accent-primary" checked={showSame} onChange={(event) => setShowSame(event.target.checked)} />
        {t('compare.showSame')}
      </label>

      {!roleA || !roleB ? <p className="text-sm text-muted-foreground">{t('compare.prompt')}</p> : null}
      {roleA && roleB && a === b ? <p className="text-sm text-muted-foreground">{t('compare.sameRole')}</p> : null}
      {roleA && roleB && catalog.state.status === 'loading' ? <LoadingState lines={6} /> : null}
      {roleA && roleB && catalog.state.status === 'failed' ? (
        <ApiFailureState failure={catalog.state.failure} onRetry={catalog.reload} />
      ) : null}
      {rows && a !== b && shown.length === 0 ? <p className="text-sm">{t('compare.noDiff')}</p> : null}
      {rows && roleA && roleB && shown.length > 0 ? (
        <TableRegion label={t('compare.caption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('compare.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>
                  {t('compare.colPermission')}
                </th>
                <th scope="col" className={thClasses}>
                  {roleName(roleA)}
                </th>
                <th scope="col" className={thClasses}>
                  {roleName(roleB)}
                </th>
              </tr>
            </thead>
            <tbody>
              {shown.map((row) => (
                <tr key={row.code} className="border-t border-border">
                  <th scope="row" className={`${tdClasses} font-normal`}>
                    <PermissionName code={row.code} catalog={byCode} />
                  </th>
                  <td className={tdClasses}>{cell(row.a)}</td>
                  <td className={tdClasses}>{cell(row.b)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      ) : null}
    </>
  );
}
