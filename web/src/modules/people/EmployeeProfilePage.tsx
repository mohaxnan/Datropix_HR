import { intlLocaleTag } from '@datropix/i18n';
import { ArrowRightIcon, FileTextIcon, HistoryIcon, PencilIcon, UserMinusIcon, UserXIcon } from 'lucide-react';
import { Tabs } from 'radix-ui';
import { type FormEvent, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import type { Employee } from './peopleTypes';
import { DetailList, EmployeeStatusBadge, ExpiryBadge, Ltr, NotSet, tdClasses, thClasses, useBilingual } from './peopleUi';
import { usePeopleLookups } from './usePeopleLookups';
import { usePeopleTranslation } from './usePeopleTranslation';

const tabTriggerClasses =
  'inline-flex h-(--control-height) shrink-0 items-center border-b-2 border-transparent px-4 text-sm font-medium text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background data-[state=active]:border-primary data-[state=active]:text-foreground';

const TABS = ['personal', 'documents', 'contract', 'history', 'org'] as const;
type Tab = (typeof TABS)[number];

const linkClasses = 'rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

/** Shows only the last 4 characters of a sensitive number (the full value stays in the edit form). */
function masked(value: string | null) {
  return value ? <Ltr>{`••••••${value.slice(-4)}`}</Ltr> : null;
}

/** `/people/employees/<id>` — one employee's record in tabs; each tab loads on its own. */
export function EmployeeProfilePage({ id }: { id: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const { pick, other, otherLang } = useBilingual();
  const { state, reload, setData } = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  const [tab, setTab] = useState<Tab>('personal');
  const [deactivating, setDeactivating] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const back = (
    <Link href={PEOPLE_PATHS.employees} className={cn('mb-4 inline-flex items-center gap-1 text-sm', linkClasses)}>
      {/* The arrow points "back" in reading order: right in Arabic, left in English. */}
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('profile.backToList')}
    </Link>
  );

  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') {
    return (
      <>
        {back}
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={UserXIcon} title={t('profile.notFoundTitle')} description={t('profile.notFound')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  const employee = state.data;
  const name = pick(employee.full_name_ar, employee.full_name_en);
  const mayWrite = can(PERMISSION.employeeWrite);
  const actions = mayWrite ? (
    <>
      <Button asChild variant="outline">
        <Link href={PEOPLE_PATHS.editEmployee(employee.id)}>
          <PencilIcon aria-hidden="true" />
          {t('common.edit')}
        </Link>
      </Button>
      {employee.status === 'ACTIVE' ? (
        <Button variant="outline" onClick={() => setDeactivating(true)}>
          <UserMinusIcon aria-hidden="true" />
          {t('profile.deactivate.action')}
        </Button>
      ) : null}
    </>
  ) : null;

  return (
    <>
      {back}
      <PageHeader
        title={name}
        subtitle={
          <span className="flex flex-wrap items-center gap-2">
            <bdi lang={otherLang}>{other(employee.full_name_ar, employee.full_name_en)}</bdi>
            <span aria-hidden="true">·</span>
            <Ltr>{employee.employee_code}</Ltr>
            <EmployeeStatusBadge status={employee.status} />
            {employee.end_date ? <span>{t('profile.endedOn', { date: dates.civil(employee.end_date) })}</span> : null}
          </span>
        }
        actions={actions}
      />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      <Tabs.Root value={tab} onValueChange={(value) => setTab(value as Tab)}>
        <Tabs.List aria-label={t('profile.tabs')} className="mb-6 flex gap-1 overflow-x-auto border-b border-border">
          {TABS.map((key) => (
            <Tabs.Trigger key={key} value={key} className={tabTriggerClasses}>
              {t(`profile.tab.${key}`)}
            </Tabs.Trigger>
          ))}
        </Tabs.List>
        <Tabs.Content value="personal" className={cn('rounded-card', focusRingClasses)}>
          <PersonalTab employee={employee} />
        </Tabs.Content>
        <Tabs.Content value="documents" className={cn('rounded-card', focusRingClasses)}>
          <DocumentsTab employeeId={employee.id} />
        </Tabs.Content>
        <Tabs.Content value="contract" className={cn('rounded-card', focusRingClasses)}>
          <ContractTab employeeId={employee.id} />
        </Tabs.Content>
        <Tabs.Content value="history" className={cn('rounded-card', focusRingClasses)}>
          <HistoryTab employeeId={employee.id} />
        </Tabs.Content>
        <Tabs.Content value="org" className={cn('rounded-card', focusRingClasses)}>
          <OrgTab employee={employee} />
        </Tabs.Content>
      </Tabs.Root>
      {deactivating ? (
        <DeactivateDialog
          employee={employee}
          onClose={() => setDeactivating(false)}
          onDone={(updated) => {
            setDeactivating(false);
            setData(updated);
            setNotice(t('profile.deactivate.done'));
          }}
        />
      ) : null}
    </>
  );
}

function DeactivateDialog({
  employee,
  onClose,
  onDone,
}: {
  employee: Employee;
  onClose: () => void;
  onDone: (employee: Employee) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const { pick } = useBilingual();
  const [endDate, setEndDate] = useState(today);
  const [reason, setReason] = useState('');
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      peopleApi.deactivateEmployee(client, employee.id, { end_date: endDate, reason: reason.trim() || null }),
    );
    setSaving(false);
    if (outcome.ok) onDone(outcome.data);
    else setFailure(outcome.failure);
  }

  const dateError = failure?.details.find((d) => d.field === 'end_date');
  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.cancel')}>
        <DialogTitle>{t('profile.deactivate.title', { name: pick(employee.full_name_ar, employee.full_name_en) })}</DialogTitle>
        <DialogDescription>{t('profile.deactivate.description')}</DialogDescription>
        <form onSubmit={(event) => void onSubmit(event)} className="flex flex-col gap-4">
          {failure && !dateError ? <SaveFailureMessage failure={failure} /> : null}
          <Field
            label={t('profile.deactivate.endDate')}
            required
            error={dateError ? t('form.error.date') : undefined}
          >
            {(control) => (
              <Input {...control} type="date" required value={endDate} onChange={(e) => setEndDate(e.target.value)} />
            )}
          </Field>
          <Field label={t('profile.deactivate.reason')}>
            {(control) => <Input {...control} maxLength={200} value={reason} onChange={(e) => setReason(e.target.value)} />}
          </Field>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" variant="destructive" disabled={saving || !endDate}>
              {saving ? t('common.saving') : t('profile.deactivate.confirm')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** ISO alpha-3 nationality → its name in the active language when known (`SAU` → "السعودية"). */
const ALPHA3_TO_ALPHA2: Record<string, string> = { SAU: 'SA', EGY: 'EG', IND: 'IN', PAK: 'PK', BGD: 'BD', PHL: 'PH', YEM: 'YE', SDN: 'SD', JOR: 'JO', SYR: 'SY', LBN: 'LB', NPL: 'NP', LKA: 'LK', IDN: 'ID', ARE: 'AE', KWT: 'KW', BHR: 'BH', QAT: 'QA', OMN: 'OM', USA: 'US', GBR: 'GB' };

function useNationalityName() {
  const { locale } = useBilingual();
  return (code: string) => {
    const alpha2 = ALPHA3_TO_ALPHA2[code];
    if (!alpha2) return code;
    try {
      return new Intl.DisplayNames([locale], { type: 'region' }).of(alpha2) ?? code;
    } catch {
      return code;
    }
  };
}

function PersonalTab({ employee }: { employee: Employee }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const nationality = useNationalityName();
  return (
    <DetailList
      items={[
        { label: t('profile.field.nameAr'), value: <bdi lang="ar">{employee.full_name_ar}</bdi> },
        { label: t('profile.field.nameEn'), value: <bdi lang="en">{employee.full_name_en}</bdi> },
        { label: t('profile.field.gender'), value: t(`gender.${employee.gender}`) },
        { label: t('profile.field.birthDate'), value: employee.birth_date ? dates.recorded(employee.birth_date) : null },
        { label: t('profile.field.nationality'), value: nationality(employee.nationality) },
        { label: t('profile.field.mobile'), value: employee.mobile ? <Ltr>{employee.mobile}</Ltr> : null },
        employee.iqama_number && !employee.national_id
          ? { label: t('profile.field.iqama'), value: masked(employee.iqama_number) }
          : { label: t('profile.field.nationalId'), value: masked(employee.national_id) },
        { label: t('profile.field.passport'), value: masked(employee.passport_number) },
        { label: t('profile.field.iban'), value: masked(employee.iban) },
        { label: t('profile.field.hireDate'), value: dates.civil(employee.hire_date) },
        { label: t('profile.field.endDate'), value: employee.end_date ? dates.civil(employee.end_date) : null },
      ]}
    />
  );
}

function DocumentsTab({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { state, reload } = useApiLoad(() => peopleApi.listDocuments(client, employeeId), [client, employeeId]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (state.data.items.length === 0) {
    return (
      <EmptyState icon={FileTextIcon} title={t('profile.docs.emptyTitle')} description={t('profile.docs.empty')} headingLevel={2} />
    );
  }
  return (
    <div
      className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)}
      role="region"
      aria-label={t('profile.docs.caption')}
      tabIndex={0}
    >
      <table className="w-full text-sm">
        <caption className="sr-only">{t('profile.docs.caption')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('profile.docs.type')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.number')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.issue')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.expiry')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.state')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.place')}</th>
          </tr>
        </thead>
        <tbody>
          {state.data.items.map((doc) => (
            <tr key={doc.id} className="border-t border-border">
              <th scope="row" className={thClasses}>{t(`docType.${doc.document_type}`)}</th>
              <td className={tdClasses}>{masked(doc.number)}</td>
              <td className={cn(tdClasses, 'whitespace-nowrap')}>{doc.issue_date ? dates.recorded(doc.issue_date) : <NotSet />}</td>
              <td className={cn(tdClasses, 'whitespace-nowrap')}>
                {doc.expiry_date ? dates.recorded(doc.expiry_date) : <NotSet />}
              </td>
              <td className={tdClasses}>
                <ExpiryBadge expiry={doc.expiry_date?.gregorian ?? null} today={today} />
              </td>
              <td className={tdClasses}>{doc.issue_place ?? <NotSet />}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** Halalas → "8,000.00 ر.س." in the active language (Money is an integer number of halalas). */
function useMoney() {
  const { locale } = useBilingual();
  const format = new Intl.NumberFormat(intlLocaleTag(locale), { style: 'currency', currency: 'SAR' });
  return (halalas: number) => format.format(halalas / 100);
}

function ContractTab({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const money = useMoney();
  const { state, reload } = useApiLoad(() => peopleApi.listContracts(client, employeeId), [client, employeeId]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (state.data.items.length === 0) {
    return (
      <EmptyState
        icon={FileTextIcon}
        title={t('profile.contract.emptyTitle')}
        description={t('profile.contract.empty')}
        headingLevel={2}
      />
    );
  }
  return (
    <div className="flex flex-col gap-6">
      {state.data.items.map((contract) => (
        <section key={contract.id} className="rounded-card border border-border p-4">
          <DetailList
            items={[
              { label: t('profile.contract.type'), value: t(`contractType.${contract.contract_type}`) },
              { label: t('profile.contract.start'), value: dates.civil(contract.start_date) },
              { label: t('profile.contract.end'), value: contract.end_date ? dates.civil(contract.end_date) : null },
              {
                label: t('profile.contract.probationEnd'),
                value: contract.probation_end_date ? dates.civil(contract.probation_end_date) : null,
              },
              { label: t('profile.contract.weeklyHours'), value: contract.weekly_hours },
              { label: t('profile.contract.basic'), value: money(contract.basic_salary) },
              { label: t('profile.contract.housing'), value: money(contract.housing_allowance) },
              { label: t('profile.contract.other'), value: money(contract.other_allowances) },
              { label: t('profile.contract.total'), value: <strong>{money(contract.total_salary)}</strong> },
            ]}
          />
        </section>
      ))}
    </div>
  );
}

function HistoryTab({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { state, reload } = useApiLoad(() => peopleApi.listEvents(client, employeeId), [client, employeeId]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (state.data.items.length === 0) {
    return (
      <EmptyState icon={HistoryIcon} title={t('profile.history.emptyTitle')} description={t('profile.history.empty')} headingLevel={2} />
    );
  }
  return (
    <ol aria-label={t('profile.history.caption')} className="flex flex-col gap-3 border-s-2 border-border ps-4">
      {state.data.items.map((event) => (
        <li key={event.id} className="flex flex-col gap-0.5">
          <span className="text-sm font-medium">{t(`eventType.${event.event_type}`)}</span>
          <span className="text-xs text-muted-foreground">{dates.civil(event.effective_date)}</span>
        </li>
      ))}
    </ol>
  );
}

function OrgTab({ employee }: { employee: Employee }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const lookups = usePeopleLookups();
  const manager = useApiLoad(
    () =>
      employee.manager_id
        ? peopleApi.getEmployee(client, employee.manager_id)
        : Promise.resolve({ data: undefined, response: new Response(null, { status: 204 }) }),
    [client, employee.manager_id],
  );
  const entity = lookups.entity(employee.legal_entity_id);
  const unit = lookups.unit(employee.org_unit_id);
  const position = lookups.position(employee.position_id);
  return (
    <DetailList
      items={[
        { label: t('profile.field.legalEntity'), value: entity ? pick(entity.name_ar, entity.name_en) : null },
        { label: t('profile.field.orgUnit'), value: unit ? pick(unit.name_ar, unit.name_en) : null },
        { label: t('profile.field.position'), value: position ? pick(position.title_ar, position.title_en) : null },
        {
          label: t('profile.field.manager'),
          value:
            employee.manager_id && manager.state.status === 'ready' && manager.state.data ? (
              <Link href={PEOPLE_PATHS.employee(employee.manager_id)} className={linkClasses}>
                {pick(manager.state.data.full_name_ar, manager.state.data.full_name_en)}
              </Link>
            ) : null,
        },
      ]}
    />
  );
}
