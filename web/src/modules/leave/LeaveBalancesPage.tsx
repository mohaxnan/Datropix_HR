import { SearchIcon, UsersIcon } from 'lucide-react';
import { type FormEvent, useEffect, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, Ltr, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { ForChosenEmployee } from '@/modules/people/ForChosenEmployee';
import { peopleApi } from '@/modules/people/peopleApi';
import { type DirectoryEmployee, useVisibleEmployees } from '@/modules/people/employeeDirectory';
import type { EmployeeStatus } from '@/modules/people/peopleTypes';
import { useMyEmployee } from '@/modules/time/timeUi';
import { AdjustBalanceDialog } from './AdjustBalanceDialog';
import { CancelLeaveDialog, useMayCancelLeave } from './CancelLeaveDialog';
import { formatDaysX100, requestableTypes } from './leaveModel';
import { LEAVE_PAGE_SIZE, leaveApi } from './leaveApi';
import type { LeaveRequest, LeaveStatus } from './leaveTypes';
import { BalanceCards, leaveTdClasses, leaveThClasses, useLeaveTypes } from './leaveUi';
import { LeaveChangesPanel, LeaveNotBackPanel, useLeaveChange } from './LeaveChanges';
import { LeaveRequestTable } from './MyLeavePage';
import { RequestLeaveDialog } from './RequestLeaveDialog';
import { useLeaveTranslation } from './useLeaveTranslation';

const EMPLOYEE_PAGE = 25;
type View = 'balances' | 'requests' | 'changes' | 'notBack';

/** `/leave/balances` — HR: every employee's balances (filters: name/code, unit, status), adjust, request on behalf; all requests. */
export function LeaveBalancesPage() {
  const { t } = useLeaveTranslation();
  const search = useLocationSearch();
  const linked = new URLSearchParams(search).get('tab') === 'changes';
  const [view, setView] = useState<View>(linked ? 'changes' : 'balances');
  useEffect(() => {
    if (linked) setView('changes');
  }, [linked]);
  const leaveTypes = useLeaveTypes();
  const mayFile = usePermissions().can(PERMISSION.leaveSubmitOnBehalf);
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? (me.state.data.employee_id ?? null) : undefined;
  return (
    <>
      <PageHeader title={t('hr.title')} subtitle={t('hr.subtitle')} />
      <ForChosenEmployee path="/leave/balances" allowed={mayFile}>
        {(employee, clear) => <EmployeeLeaveDrawer employee={employee} leaveTypes={leaveTypes} onClose={clear} />}
      </ForChosenEmployee>
      <FilterTabs
        label={t('hr.title')}
        value={view}
        onChange={setView}
        tabs={[
          { key: 'balances', label: t('hr.tab.balances') },
          { key: 'requests', label: t('hr.tab.requests') },
          { key: 'changes', label: t('change.list') },
          { key: 'notBack', label: t('change.notBack.title') },
        ]}
      />
      {view === 'balances' ? (
        <BalancesView />
      ) : view === 'requests' ? (
        <RequestsView />
      ) : view === 'changes' ? (
        <LeaveChangesPanel key={search} typeName={leaveTypes.name} />
      ) : (
        <LeaveNotBackPanel typeName={leaveTypes.name} me={myId} />
      )}
    </>
  );
}

/**
 * HR reads every employee; a manager without `people.employee.read` gets his own team instead (T-0141,
 * UAT L7) — known from the permissions, or learnt from a 403 on the company list.
 */
function BalancesView() {
  const { can } = usePermissions();
  const [denied, setDenied] = useState(false);
  return can(PERMISSION.employeeRead) && !denied ? <CompanyBalancesView onDenied={() => setDenied(true)} /> : <TeamBalancesView />;
}

function TeamBalancesView() {
  const { t } = useLeaveTranslation();
  const leaveTypes = useLeaveTypes();
  const team = useVisibleEmployees({ activeOnly: true });
  const [open, setOpen] = useState<DirectoryEmployee | null>(null);
  if (team.state.status === 'loading') return <LoadingState lines={8} />;
  if (team.state.status === 'failed') return <ApiFailureState failure={team.state.failure} onRetry={team.reload} />;
  if (team.state.data.items.length === 0) return <EmptyState icon={UsersIcon} title={t('hr.emptyTitle')} description={t('hr.teamEmpty')} />;
  return (
    <>
      <p className="mb-4 text-sm text-muted-foreground">{t('hr.teamOnly')}</p>
      <BalancesTable employees={team.state.data.items} onOpen={setOpen} />
      {open ? <EmployeeLeaveDrawer employee={open} leaveTypes={leaveTypes} onClose={() => setOpen(null)} /> : null}
    </>
  );
}

function BalancesTable({ employees, onOpen }: { employees: readonly DirectoryEmployee[]; onOpen: (employee: DirectoryEmployee) => void }) {
  const { t } = useLeaveTranslation();
  return (
    <TableRegion label={t('hr.caption')}>
      <table className="w-full text-sm">
        <caption className="sr-only">{t('hr.caption')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={leaveThClasses}>{t('col.employee')}</th>
            <th scope="col" className={leaveThClasses}>{t('hr.col.unit')}</th>
            <th scope="col" className={leaveThClasses}>{t('hr.col.annual')}</th>
            <th scope="col" className={leaveThClasses}>{t('hr.col.pending')}</th>
            <th scope="col" className={leaveThClasses}>{t('hr.col.sickUsed')}</th>
            <th scope="col" className={leaveThClasses}>{t('hr.col.actions')}</th>
          </tr>
        </thead>
        <tbody>
          {employees.map((employee) => (
            <EmployeeRow key={employee.id} employee={employee} onOpen={() => onOpen(employee)} />
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

function CompanyBalancesView({ onDenied }: { onDenied: () => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const leaveTypes = useLeaveTypes();
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const [draft, setDraft] = useState({ q: '', org_unit_id: '', status: 'ACTIVE' });
  const [filters, setFilters] = useState(draft);
  const list = usePaged(
    (cursor) =>
      peopleApi.listEmployees(client, {
        q: filters.q.trim() || undefined,
        org_unit_id: filters.org_unit_id || undefined,
        status: (filters.status || undefined) as EmployeeStatus | undefined,
        limit: EMPLOYEE_PAGE,
        cursor,
      }),
    [client, filters],
  );
  const [open, setOpen] = useState<DirectoryEmployee | null>(null);
  const unitList = units.state.status === 'ready' ? units.state.data.items : [];
  const listDenied = list.state.status === 'failed' && list.state.failure.kind === 'denied';
  useEffect(() => {
    if (listDenied) onDenied();
  }, [listDenied, onDenied]);

  function apply(event: FormEvent) {
    event.preventDefault();
    setFilters(draft);
  }

  return (
    <>
      <form onSubmit={apply} className="mb-4 grid grid-cols-1 items-end gap-4 sm:grid-cols-2 lg:grid-cols-4" role="search">
        <Field label={t('hr.filter.q')}>
          {(control) => (
            <Input {...control} name="q" value={draft.q} onChange={(event) => setDraft((prev) => ({ ...prev, q: event.target.value }))} />
          )}
        </Field>
        <Field label={t('hr.filter.unit')}>
          {(control) => (
            <Select
              {...control}
              name="org_unit_id"
              value={draft.org_unit_id}
              onChange={(event) => setDraft((prev) => ({ ...prev, org_unit_id: event.target.value }))}
            >
              <option value="">{t('hr.filter.allUnits')}</option>
              {unitList.map((unit) => (
                <option key={unit.id} value={unit.id}>
                  {pick(unit.name_ar, unit.name_en)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('hr.filter.status')}>
          {(control) => (
            <Select
              {...control}
              name="status"
              value={draft.status}
              onChange={(event) => setDraft((prev) => ({ ...prev, status: event.target.value }))}
            >
              <option value="ACTIVE">{t('hr.filter.active')}</option>
              <option value="INACTIVE">{t('hr.filter.inactive')}</option>
              <option value="">{t('hr.filter.anyStatus')}</option>
            </Select>
          )}
        </Field>
        <Button type="submit">
          <SearchIcon aria-hidden="true" />
          {t('hr.filter.apply')}
        </Button>
      </form>
      {list.state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('hr.emptyTitle')} description={t('hr.empty')} />
      ) : (
        <>
          <BalancesTable employees={list.items} onOpen={setOpen} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {open ? (
        <EmployeeLeaveDrawer employee={open} leaveTypes={leaveTypes} onClose={() => setOpen(null)} />
      ) : null}
    </>
  );
}

function EmployeeRow({ employee, onOpen }: { employee: DirectoryEmployee; onOpen: () => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const balances = useApiLoad(() => leaveApi.balances(client, employee.id), [client, employee.id]);
  const name = pick(employee.full_name_ar, employee.full_name_en);
  const items = balances.state.status === 'ready' ? balances.state.data.items : [];
  const annual = items.find((item) => item.balance_rule === 'ACCRUAL');
  const sick = items.find((item) => item.balance_rule === 'SICK_TIERS');
  const cell = (value: number | undefined) =>
    balances.state.status === 'loading' ? (
      <span className="text-muted-foreground">{t('hr.loadingCell')}</span>
    ) : balances.state.status === 'failed' ? (
      <span className="text-muted-foreground">{t('hr.failedCell')}</span>
    ) : value === undefined ? (
      <span className="text-muted-foreground">—</span>
    ) : (
      <span className="tabular-nums">{formatDaysX100(value)}</span>
    );
  return (
    <tr className="border-t border-border">
      <th scope="row" className={leaveThClasses}>
        {name}
        <span className="block text-xs font-normal text-muted-foreground">
          <Ltr>{employee.employee_code}</Ltr>
        </span>
      </th>
      <td className={leaveTdClasses}>{pick(employee.org_unit_name_ar ?? '', employee.org_unit_name_en ?? '') || '—'}</td>
      <td className={leaveTdClasses}>{cell(annual?.available_x100)}</td>
      <td className={leaveTdClasses}>{cell(annual?.pending_x100)}</td>
      <td className={leaveTdClasses}>{cell(sick?.used_x100)}</td>
      <td className={leaveTdClasses}>
        <Button type="button" size="sm" variant="outline" onClick={onOpen} aria-label={t('hr.openRow', { name })}>
          {t('hr.open')}
        </Button>
      </td>
    </tr>
  );
}

/** One employee: balances, their requests, "Adjust balance", "Request leave for them", taking back an approved leave. */
function EmployeeLeaveDrawer({
  employee,
  leaveTypes,
  onClose,
}: {
  employee: DirectoryEmployee;
  leaveTypes: ReturnType<typeof useLeaveTypes>;
  onClose: () => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const name = pick(employee.full_name_ar, employee.full_name_en);
  const balances = useApiLoad(() => leaveApi.balances(client, employee.id), [client, employee.id]);
  const requests = useApiLoad(() => leaveApi.listRequests(client, { employee_id: employee.id }), [client, employee.id]);
  const [dialog, setDialog] = useState<'adjust' | 'request' | null>(null);
  const [cancelling, setCancelling] = useState<LeaveRequest | null>(null);
  const mayCancel = useMayCancelLeave();
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? (me.state.data.employee_id ?? null) : undefined;
  const [notice, setNotice] = useState<string | null>(null);
  const change = useLeaveChange({
    typeName: leaveTypes.name,
    onSent: (message) => {
      setNotice(message);
      balances.reload();
      requests.reload();
    },
    onStale: requests.reload,
  });
  const covered = dialog !== null || cancelling !== null || change.isOpen;
  const balanceItems = balances.state.status === 'ready' ? balances.state.data.items : [];
  const offered = requestableTypes(leaveTypes.list, employee.gender);

  return (
    <>
      <Dialog open={!covered} onOpenChange={(isOpen) => (!isOpen && !covered ? onClose() : undefined)}>
        <DrawerContent closeLabel={t('common.close')} className="max-w-2xl overflow-y-auto p-6">
          <DialogTitle>{name}</DialogTitle>
          <DialogDescription>{t('hr.drawerDescription')}</DialogDescription>
          <Notice text={notice} />
          <div className="mb-4 flex flex-wrap gap-2">
            {permissions.can(PERMISSION.leaveManage) ? (
              <Button type="button" variant="outline" onClick={() => setDialog('adjust')}>
                {t('hr.adjust')}
              </Button>
            ) : null}
            {permissions.can(PERMISSION.leaveSubmitOnBehalf) && offered.length > 0 ? (
              <Button type="button" onClick={() => setDialog('request')}>
                {t('hr.requestFor')}
              </Button>
            ) : null}
          </div>
          {balances.state.status === 'loading' ? (
            <LoadingState lines={3} />
          ) : balances.state.status === 'failed' ? (
            <ApiFailureState failure={balances.state.failure} onRetry={balances.reload} />
          ) : (
            <BalanceCards items={balanceItems} typeName={leaveTypes.name} />
          )}
          <h3 className="mb-3 mt-6 text-sm font-semibold">{t('hr.requestsOf')}</h3>
          {requests.state.status === 'loading' ? (
            <LoadingState lines={3} />
          ) : requests.state.status === 'failed' ? (
            <ApiFailureState failure={requests.state.failure} onRetry={requests.reload} />
          ) : (
            // Never squeezed: a scroll region in a flex column gives way before the drawer scrolls.
            <div className="shrink-0">
              <LeaveRequestTable
                requests={requests.state.data.items}
                typeName={leaveTypes.name}
                caption={t('hr.requestsOf')}
                emptyText={t('my.noRequests')}
                cancel={{ offered: mayCancel, open: setCancelling }}
                me={myId ?? null}
                onChanged={requests.reload}
                onChange={myId === undefined ? undefined : (leave, kind) => change.open({ leave, kind, own: myId === employee.id, employeeId: employee.id, employeeName: name })}
              />
            </div>
          )}
        </DrawerContent>
      </Dialog>
      {change.dialog}
      {cancelling ? (
        <CancelLeaveDialog
          request={cancelling}
          employeeName={name}
          leaveTypes={leaveTypes}
          onClose={(stale) => {
            setCancelling(null);
            if (stale) requests.reload();
          }}
          onCancelled={(message) => {
            setCancelling(null);
            setNotice(message);
            balances.reload();
            requests.reload();
          }}
        />
      ) : null}
      {dialog === 'adjust' ? (
        <AdjustBalanceDialog
          employeeId={employee.id}
          employeeName={name}
          types={leaveTypes.list}
          onClose={() => setDialog(null)}
          onSaved={() => {
            setDialog(null);
            setNotice(t('adjust.saved'));
            balances.reload();
          }}
        />
      ) : null}
      {dialog === 'request' ? (
        <RequestLeaveDialog
          types={offered}
          balances={balanceItems}
          employeeId={employee.id}
          employeeName={name}
          onClose={() => setDialog(null)}
          onSubmitted={() => {
            setDialog(null);
            setNotice(t('request.submittedFor', { name }));
            balances.reload();
            requests.reload();
          }}
        />
      ) : null}
    </>
  );
}

function RequestsView() {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const leaveTypes = useLeaveTypes();
  const [status, setStatus] = useState<LeaveStatus | ''>('PENDING');
  const list = usePaged(
    (cursor) => leaveApi.listRequests(client, { status: status || undefined, cursor, limit: LEAVE_PAGE_SIZE }),
    [client, status],
  );
  const names = useEmployeeNames();
  const nameOf = (id: string) => {
    const employee = names.get(id);
    return employee ? pick(employee.full_name_ar, employee.full_name_en) : t('hr.unknownEmployee');
  };
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? (me.state.data.employee_id ?? null) : undefined;
  const [notice, setNotice] = useState<string | null>(null);
  const change = useLeaveChange({
    typeName: leaveTypes.name,
    onSent: (message) => {
      setNotice(message);
      list.reload();
    },
    onStale: list.reload,
  });

  return (
    <>
      <Notice text={notice} />
      <div className="mb-4 max-w-xs">
        <Field label={t('hr.filter.requestStatus')}>
          {(control) => (
            <Select {...control} name="status" value={status} onChange={(event) => setStatus(event.target.value as LeaveStatus | '')}>
              <option value="">{t('tab.all')}</option>
              {(['PENDING', 'APPROVED', 'REJECTED', 'CANCELLED'] as const).map((value) => (
                <option key={value} value={value}>
                  {t(`status.${value}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : (
        <>
          <LeaveRequestTable
            requests={list.items}
            typeName={leaveTypes.name}
            caption={t('hr.tab.requests')}
            emptyText={t('hr.noRequests')}
            me={myId ?? null}
            onChange={myId === undefined ? undefined : (leave, kind) => change.open({ leave, kind, own: leave.employee_id === myId, employeeId: leave.employee_id, employeeName: nameOf(leave.employee_id) })}
            onChanged={(changed) => list.update((items) => items.map((item) => (item.id === changed.id ? changed : item)))}
            employeeName={nameOf}
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {change.dialog}
    </>
  );
}

/**
 * Employee names for a list of leave requests: one employees page (up to 200) — enough for v1
 * (a lookup-by-ids endpoint is a backlog item). Missing names show "Employee".
 */
export function useEmployeeNames() {
  // The company list, or the caller's team when he may not read it (T-0141, UAT L7/L16).
  const people = useVisibleEmployees();
  const map = new Map<string, DirectoryEmployee>();
  if (people.state.status === 'ready') for (const employee of people.state.data.items) map.set(employee.id, employee);
  return map;
}
