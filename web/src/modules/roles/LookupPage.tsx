import { DownloadIcon, SearchIcon } from 'lucide-react';
import { type FormEvent, useMemo, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FailureMessage } from './RoleDialogs';
import { BackLink } from './RolePage';
import { rolesApi } from './rolesApi';
import { type PermissionHolder, downloadText, groupPermissions } from './rolesModel';
import {
  Notice,
  TableRegion,
  tdClasses,
  thClasses,
  useEffectiveText,
  useGroupLabel,
  useMemberLabel,
  useOrgNames,
  usePermissionLabel,
  usePick,
  useReachLabel,
  useRoleName,
} from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

type Result =
  | { status: 'idle' }
  | { status: 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; code: string; items: PermissionHolder[] };

/**
 * `/admin/roles/lookup?code=…&employee=…` — "who can…?" (spec 06 §6): pick a permission, optionally an
 * employee, and see every user holding it with the role it comes through and the effective reach the
 * server computed. Ids and roles only — no salaries or personal data. CSV export is audited server-side.
 */
export function LookupPage() {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const label = usePermissionLabel();
  const groupLabel = useGroupLabel();
  const memberLabel = useMemberLabel();
  const roleName = useRoleName();
  const reachLabel = useReachLabel();
  const pick = usePick();
  const names = useOrgNames();
  const effectiveText = useEffectiveText(names);
  const search = useLocationSearch();
  const params = new URLSearchParams(search);
  const [code, setCode] = useState(params.get('code') ?? '');
  const [employee, setEmployee] = useState(params.get('employee') ?? '');
  const [errors, setErrors] = useState<{ code?: string; employee?: string }>({});
  const [result, setResult] = useState<Result>({ status: 'idle' });
  const [exporting, setExporting] = useState(false);
  const [exportFailure, setExportFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const catalog = useApiLoad(() => rolesApi.permissions(client), [client]);
  const roles = useApiLoad(() => rolesApi.roles(client), [client]);
  const employees = useApiLoad(() => rolesApi.employees(client), [client]);
  const groups = useMemo(() => (catalog.state.status === 'ready' ? groupPermissions(catalog.state.data.permissions) : []), [catalog.state]);

  async function show(event?: FormEvent) {
    event?.preventDefault();
    const found: { code?: string; employee?: string } = {};
    if (!code) found.code = 'lookup.pickRequired';
    if (employee.trim() && !UUID.test(employee.trim())) found.employee = 'lookup.invalidEmployee';
    setErrors(found);
    if (Object.keys(found).length > 0) return;
    const query = new URLSearchParams({ code, ...(employee.trim() ? { employee: employee.trim() } : {}) });
    navigate(`/admin/roles/lookup?${query.toString()}`, { replace: true });
    setResult({ status: 'loading' });
    setNotice(null);
    const outcome = await callApi(() => rolesApi.holders(client, code, employee.trim() || undefined));
    setResult(outcome.ok ? { status: 'ready', code, items: outcome.data.items } : { status: 'failed', failure: outcome.failure });
  }

  async function exportCsv() {
    if (result.status !== 'ready') return;
    setExporting(true);
    setExportFailure(null);
    const outcome = await callApi(() => rolesApi.exportHolders(client, result.code, employee.trim() || undefined));
    setExporting(false);
    if (!outcome.ok) {
      setExportFailure(outcome.failure);
      return;
    }
    downloadText(outcome.data.file_name, outcome.data.content_type, outcome.data.content);
    setNotice(t('lookup.exported'));
  }

  if (catalog.state.status === 'failed' && catalog.state.failure.kind === 'denied') {
    return (
      <>
        <BackLink />
        <PageHeader title={t('lookup.title')} />
        <DeniedState description={t('lookup.denied')} />
      </>
    );
  }

  const roleList = roles.state.status === 'ready' ? roles.state.data.roles : [];
  const employeeList = employees.state.status === 'ready' ? employees.state.data.items : null;

  return (
    <>
      <BackLink />
      <PageHeader title={t('lookup.title')} subtitle={t('lookup.subtitle')} />
      <form noValidate onSubmit={(event) => void show(event)} className="mb-6 grid gap-4 rounded-card border border-border bg-card p-4 sm:grid-cols-2 lg:grid-cols-3">
        <Field label={t('lookup.pick')} error={errors.code ? t(errors.code) : undefined} required>
          {(control) => (
            <Select {...control} name="code" value={code} disabled={catalog.state.status !== 'ready'} onChange={(event) => setCode(event.target.value)}>
              <option value="">{t('lookup.pick')}</option>
              {groups.map(({ group, permissions }) => (
                <optgroup key={group} label={groupLabel(group)}>
                  {permissions.map((permission) => (
                    <option key={permission.code} value={permission.code}>
                      {label(permission.code)}
                    </option>
                  ))}
                </optgroup>
              ))}
            </Select>
          )}
        </Field>
        {employees.state.status === 'failed' ? (
          <Field label={t('lookup.about')} hint={t('lookup.aboutManualHint')} error={errors.employee ? t(errors.employee) : undefined}>
            {(control) => (
              <Input {...control} name="employee" dir="ltr" autoComplete="off" value={employee} onChange={(event) => setEmployee(event.target.value)} />
            )}
          </Field>
        ) : (
          <Field label={t('lookup.about')} hint={t('lookup.aboutHint')} error={errors.employee ? t(errors.employee) : undefined}>
            {(control) => (
              <Select {...control} name="employee" value={employee} disabled={!employeeList} onChange={(event) => setEmployee(event.target.value)}>
                <option value="">{t('lookup.aboutAny')}</option>
                {(employeeList ?? []).map((item) => (
                  <option key={item.id} value={item.id}>
                    {`${pick(item.full_name_ar, item.full_name_en)} · ${item.employee_code}`}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        )}
        <div className="flex items-end">
          <Button type="submit" className="w-full sm:w-auto">
            <SearchIcon aria-hidden="true" />
            {t('lookup.show')}
          </Button>
        </div>
      </form>

      <Notice text={notice} />
      {result.status === 'idle' ? <p className="text-sm text-muted-foreground">{t('lookup.prompt')}</p> : null}
      {result.status === 'loading' ? <LoadingState lines={4} /> : null}
      {result.status === 'failed' ? (
        result.failure.kind === 'denied' ? (
          <DeniedState description={t('lookup.denied')} />
        ) : (
          <ApiFailureState failure={result.failure} onRetry={() => void show()} />
        )
      ) : null}
      {result.status === 'ready' && result.items.length === 0 ? <EmptyState title={t('lookup.none')} /> : null}
      {result.status === 'ready' && result.items.length > 0 ? (
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-3">
            <p className="min-w-0 flex-1 text-sm font-medium">
              {label(result.code)}: {t('holders', { count: result.items.length })}
            </p>
            <Button type="button" variant="outline" disabled={exporting} onClick={() => void exportCsv()}>
              <DownloadIcon aria-hidden="true" />
              {exporting ? t('common.saving') : t('lookup.export')}
            </Button>
          </div>
          {exportFailure ? <FailureMessage failure={exportFailure} /> : null}
          <TableRegion label={t('lookup.caption')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('lookup.caption')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>
                    {t('lookup.colUser')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('lookup.colVia')}
                  </th>
                  <th scope="col" className={thClasses}>
                    {t('lookup.colReach')}
                  </th>
                  <th scope="col" className={thClasses}>
                    <span className="sr-only">{t('lookup.colOpen')}</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {result.items.map((holder) => {
                  const user = memberLabel(holder.membership_id, holder.employee);
                  return (
                    <tr key={holder.membership_id} className="border-t border-border">
                      <td className={tdClasses}>{user}</td>
                      <td className={tdClasses}>
                        <ul className="flex flex-col gap-1">
                          {holder.via.map((via) => {
                            const role = roleList.find((candidate) => candidate.code === via.role_code);
                            return (
                              <li key={via.role_code}>
                                {role ? roleName(role) : via.role_code} ({reachLabel(via.grant_reach)})
                              </li>
                            );
                          })}
                        </ul>
                      </td>
                      <td className={tdClasses}>{holder.scopes.map(effectiveText).join(' + ')}</td>
                      <td className={tdClasses}>
                        <Link
                          href={`/admin/users/${holder.membership_id}/access`}
                          aria-label={t('lookup.openOf', { user })}
                          className="whitespace-nowrap text-primary underline-offset-4 hover:underline"
                        >
                          {t('lookup.open')}
                        </Link>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableRegion>
        </div>
      ) : null}
    </>
  );
}
