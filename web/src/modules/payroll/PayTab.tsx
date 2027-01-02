import { PencilIcon, PlusIcon, Trash2Icon, WalletIcon } from 'lucide-react';
import { Suspense, lazy, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import type { PayEmployee } from './EmployeeEntryDialog';
import { EmployeePaySections } from './EmployeePaySections';
import { callDelete, payrollApi } from './payrollApi';
import { itemsHref } from './paySettings/items/itemPaths';
import { CourtDecisionsSection } from './sending/CourtDecisions';
import { SalaryHoldsSection } from './holds/SalaryHolds';
import { type ComponentErrors, type ComponentValues, serverErrors, validateComponent } from './payrollModel';
import type { EmployeePay, PayComponent } from './payrollTypes';
import { Sar, moneyClasses, tdClasses, thClasses } from './payrollUi';
import { useClearedErrors } from './useClearedErrors';
import { RiyalText } from './RiyalText';
import { usePayrollTranslation } from './usePayrollTranslation';
import '@/modules/payroll/words/run';
import '@/modules/payroll/words/work';

const EditSalary = lazy(() => import('./run/salary/EditSalary').then((module) => ({ default: module.EditSalary })));

/**
 * The employee profile's "Pay" tab: the current month, the items entered by hand and the previous
 * salaries (T-0168), then what he is paid every month: contract components (basic, housing, other —
 * edited in the Contract tab) + recurring components kept by payroll (transport, phone, …).
 */
export function PayTab({ employee }: { employee: PayEmployee }) {
  const client = useApiClient();
  const permissions = usePermissions();
  const pay = useApiLoad(() => payrollApi.employeePay(client, employee.id), [client, employee.id]);
  const [changes, setChanges] = useState(0);
  // Every part needs the same right, so a refusal is said once for the whole tab.
  if (pay.state.status === 'failed' && pay.state.failure.kind === 'denied') return <ApiFailureState failure={pay.state.failure} />;
  return (
    <div className="flex flex-col gap-6">
      {permissions.can(PERMISSION.payrollRunRead) ? (
        <EmployeePaySections
          key={employee.id}
          employee={employee}
          noContract={pay.state.status === 'ready' && pay.state.data.contract === null}
          changes={changes}
        />
      ) : null}
      <MonthlyPay employee={employee} pay={pay} onChanged={() => setChanges((n) => n + 1)} />
      {permissions.can(PERMISSION.payrollRunRead) ? <CourtDecisionsSection key={`court-${employee.id}`} employeeId={employee.id} name={employee.name} /> : null}
      {permissions.can(PERMISSION.payrollRunRead) ? <SalaryHoldsSection key={`holds-${employee.id}`} employeeId={employee.id} name={employee.name} /> : null}
    </div>
  );
}

/** Contract components + recurring allowances + the monthly total. */
function MonthlyPay({ employee, pay, onChanged }: { employee: PayEmployee; pay: ReturnType<typeof useApiLoad<EmployeePay>>; onChanged: () => void }) {
  const employeeId = employee.id;
  const client = useApiClient();
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<PayComponent | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const mayManage = permissions.can(PERMISSION.payrollComponentManage);
  // The same rights as in the row of a run.
  const mayEditSalary = permissions.can(PERMISSION.employeeWrite) && permissions.can(PERMISSION.payrollRunRead);

  /** Without the loading lines, so that the button which opened the drawer stays and gets the focus back. */
  function readAgain() {
    onChanged();
    void callApi(() => payrollApi.employeePay(client, employeeId)).then((outcome) => (outcome.ok ? pay.setData(outcome.data) : pay.reload()));
  }

  if (pay.state.status === 'loading') return <LoadingState lines={5} />;
  if (pay.state.status === 'failed') return <ApiFailureState failure={pay.state.failure} onRetry={pay.reload} />;
  const data = pay.state.data;
  const contractRows = data.contract
    ? [
        { key: 'BASIC', amount: data.contract.basic_salary },
        { key: 'HOUSING', amount: data.contract.housing_allowance },
        { key: 'OTHER', amount: data.contract.other_allowances },
      ]
    : [];

  return (
    <div className="flex flex-col gap-6">
      <Notice text={notice} />
      <section aria-labelledby="pay-contract">
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
          <h2 id="pay-contract" className="text-base font-semibold">
            {t('pay.contractTitle')}
          </h2>
          {mayEditSalary && data.contract ? (
            <Button type="button" variant="outline" className="max-sm:h-11" onClick={() => setEditing(true)}>
              <PencilIcon aria-hidden="true" />
              {t('editSalary.title')}
            </Button>
          ) : null}
        </div>
        {data.contract ? (
          <TableRegion label={t('pay.contractTitle')}>
            <table className="w-full text-sm">
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>{t('pay.component')}</th>
                  <th scope="col" className={moneyClasses}><RiyalText>{t('pay.monthlySar')}</RiyalText></th>
                </tr>
              </thead>
              <tbody>
                {contractRows.map((row) => (
                  <tr key={row.key} className="border-t border-border">
                    <th scope="row" className={thClasses}>{t(`line.${row.key}`)}</th>
                    <td className={moneyClasses}><Sar halalas={row.amount} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
        ) : (
          <EmptyState icon={WalletIcon} title={t('pay.noContractTitle')} description={t('pay.noContract')} headingLevel={3} />
        )}
        {data.contract ? <p className="mt-2 text-xs text-muted-foreground">{t(mayEditSalary ? 'pay.salaryHint' : 'pay.contractHint')}</p> : null}
      </section>

      <section aria-labelledby="pay-recurring">
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
          <h2 id="pay-recurring" className="text-base font-semibold">
            {t('pay.recurringTitle')}
          </h2>
          {mayManage ? (
            <Button type="button" variant="outline" onClick={() => setAdding(true)}>
              <PlusIcon aria-hidden="true" />
              {t('pay.add')}
            </Button>
          ) : null}
        </div>
        {data.components.length === 0 ? (
          <EmptyState icon={WalletIcon} title={t('pay.emptyTitle')} description={t('pay.empty')} headingLevel={3} />
        ) : (
          <TableRegion label={t('pay.recurringTitle')}>
            <table className="w-full text-sm">
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>{t('pay.component')}</th>
                  <th scope="col" className={moneyClasses}><RiyalText>{t('pay.monthlySar')}</RiyalText></th>
                  <th scope="col" className={thClasses}>{t('pay.from')}</th>
                  <th scope="col" className={thClasses}>{t('pay.to')}</th>
                  {mayManage ? <th scope="col" className={thClasses}><span className="sr-only">{t('col.actions')}</span></th> : null}
                </tr>
              </thead>
              <tbody>
                {data.components.map((component) => (
                  <tr key={component.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>{pick(component.name_ar, component.name_en)}</th>
                    <td className={moneyClasses}><Sar halalas={component.amount} /></td>
                    <td className={tdClasses}>{dates.civil(component.effective_from)}</td>
                    <td className={tdClasses}>{component.effective_to ? dates.civil(component.effective_to) : t('pay.open')}</td>
                    {mayManage ? (
                      <td className={tdClasses}>
                        <Button type="button" variant="ghost" size="sm" onClick={() => setRemoving(component)}>
                          <Trash2Icon aria-hidden="true" />
                          {t('pay.remove')}{' '}
                          <span className="sr-only">{pick(component.name_ar, component.name_en)}</span>
                        </Button>
                      </td>
                    ) : null}
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
        )}
      </section>

      <p className="flex flex-wrap items-center gap-2 rounded-card bg-muted p-4 text-sm">
        <span className="font-semibold">{t('pay.total')}</span>
        <Sar halalas={data.monthly_total} unit />
      </p>

      {adding ? (
        <ComponentDialog
          employeeId={employeeId}
          onClose={() => setAdding(false)}
          onSaved={() => {
            setAdding(false);
            setNotice(t('pay.added'));
            // The server recomputes the monthly total (effective dates decide what counts today).
            pay.reload();
          }}
        />
      ) : null}
      {editing ? (
        <Suspense fallback={null}>
          <EditSalary
            person={{ id: employee.id, name: employee.name, code: employee.code, job: null }}
            run={null}
            onClose={(unsure) => {
              setEditing(false);
              if (unsure) readAgain();
            }}
            onSaved={(message) => {
              setEditing(false);
              setNotice(message);
              readAgain();
            }}
            onStale={onChanged}
          />
        </Suspense>
      ) : null}
      {removing ? (
        <RemoveDialog
          component={removing}
          onClose={() => setRemoving(null)}
          onRemoved={() => {
            setRemoving(null);
            setNotice(t('pay.removed'));
            pay.reload();
          }}
        />
      ) : null}
    </div>
  );
}

function ComponentDialog({
  employeeId,
  onClose,
  onSaved,
}: {
  employeeId: string;
  onClose: () => void;
  onSaved: (component: PayComponent) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<ComponentValues>({
    name_ar: '',
    name_en: '',
    amount: '',
    effective_from: `${today.slice(0, 7)}-01`,
    effective_to: '',
  });
  const [errors, setErrors] = useState<ComponentErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const set = (key: keyof ComponentValues, value: string) => setValues((prev) => ({ ...prev, [key]: value }));
  useClearedErrors(values, setErrors);
  const error = (key: keyof ComponentValues) => (errors[key] ? t(errors[key]!) : undefined);
  // Switched off for the company, as commission is from the start: said with the way to where it is switched on (q1009-3).
  const nameError =
    errors.name_ar === 'entries.error.nameStopped' ? (
      <>
        {t('pay.error.off', { name: values.name_ar.trim() })}{' '}
        <Link href={itemsHref('ALLOWANCE')} className="underline underline-offset-4">
          {t('pay.error.offLink')}
        </Link>
      </>
    ) : (
      error('name_ar')
    );

  async function submit() {
    const checked = validateComponent(values);
    setErrors(checked.errors);
    if (!checked.body) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.addComponent(client, employeeId, checked.body!));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    // The server gives the code, so a refused code is said at the name.
    const { code, ...fields } = serverErrors(outcome.failure.details);
    if (code) fields.name_ar ??= code;
    if (Object.keys(fields).length > 0) {
      setErrors(fields as ComponentErrors);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('pay.addTitle')}
      description={t('pay.addHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('pay.nameAr')} required error={nameError}>
        {(control) => <Input {...control} lang="ar" dir="rtl" value={values.name_ar} onChange={(event) => set('name_ar', event.target.value)} />}
      </Field>
      <Field label={t('pay.nameEn')} hint={t('pay.nameEnHint')} error={error('name_en')}>
        {(control) => <Input {...control} lang="en" dir="ltr" value={values.name_en} onChange={(event) => set('name_en', event.target.value)} />}
      </Field>
      <Field label={t('pay.amountLabel')} hint={t('entries.amountHint')} required error={error('amount')}>
        {(control) => <Input {...control} inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => set('amount', event.target.value)} />}
      </Field>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label={t('pay.from')} required error={error('effective_from')}>
          {(control) => <Input {...control} type="date" value={values.effective_from} onChange={(event) => set('effective_from', event.target.value)} />}
        </Field>
        <Field label={t('pay.to')} hint={t('pay.toHint')} error={error('effective_to')}>
          {(control) => <Input {...control} type="date" value={values.effective_to} onChange={(event) => set('effective_to', event.target.value)} />}
        </Field>
      </div>
    </FormDialog>
  );
}

function RemoveDialog({
  component,
  onClose,
  onRemoved,
}: {
  component: PayComponent;
  onClose: () => void;
  onRemoved: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callDelete(() => payrollApi.deleteComponent(client, component.id));
    setSaving(false);
    // Already gone (another tab) = the wanted result.
    if (outcome.ok || outcome.failure.code === 'NOT_FOUND') {
      onRemoved();
      return false;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('pay.removeTitle', { name: pick(component.name_ar, component.name_en) })}
      description={t('pay.removeHint')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('pay.remove')}
      submitVariant="destructive"
    />
  );
}
