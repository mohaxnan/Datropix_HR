import { CalculatorIcon, UploadIcon, UsersIcon } from 'lucide-react';
import { useState } from 'react';
import { EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useIsWide } from '@/lib/useIsWide';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { EmployeePayPanel } from '../EmployeePayPanel';
import { ENTRY_KINDS } from '../payrollTypes';
import { tdClasses, thClasses, useLineLabel } from '../payrollUi';
import { uncalculatedChanges } from '../runEntries';
import { AddEntryButton, EntryMarks, OUTSIDE_KINDS, PhoneEntries } from '../RunTableEntries';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type Person, PersonButton, PickAll, PickOne, PickBar, type Picking } from './picking';
import { type AddFor, type RunMonth, type ShowFor, panelMonth } from './runMonth';
import { PERMISSION, usePermissions } from '@/lib/permissions';

/**
 * Before the first calculation there are no salaries, but the month can be filled in: the active
 * employees of the legal entity with what was entered for each. Who is paid is decided by the server.
 */
export function DraftTable({
  month,
  onShow,
  onAdd,
  onUpload,
  picking,
}: {
  month: RunMonth;
  onShow: ShowFor;
  onAdd: AddFor;
  /** Opens the upload of an Excel file. */
  onUpload: () => void;
  picking: Picking;
}) {
  const { t } = usePayrollTranslation();
  const { run, items } = month;
  const [panel, setPanel] = useState<Person | null>(null);
  const directory = useEmployeeDirectory({ activeOnly: true });
  const pick = usePick();
  const lineLabel = useLineLabel();
  const wide = useIsWide();
  const [query, setQuery] = useState('');
  const mayList = usePermissions().can(PERMISSION.employeeRead);
  const state = directory.people.state;
  if (state.status === 'loading') return <LoadingState lines={6} />;
  const people = directory.list.filter((employee) => employee.legal_entity_id === run.legal_entity_id);
  // Without the employee list the directory holds the reader's own team, who need not be in the group (T-0280 S1c).
  if (!mayList || !onAdd || state.status === 'failed' || people.length === 0) {
    return <EmptyState icon={CalculatorIcon} title={t('table.notCalculatedTitle')} description={t('table.notCalculated')} />;
  }
  const changes = uncalculatedChanges(items, [], null);
  const outside = uncalculatedChanges(items, [], null, false, 'OUTSIDE_RUN');
  const needle = query.trim().toLowerCase();
  const rows = people
    .map((employee) => ({ employee, name: pick(employee.full_name_ar, employee.full_name_en) }))
    .filter(({ employee, name }) => name.toLowerCase().includes(needle) || employee.employee_code.toLowerCase().includes(needle));
  const shown = rows.map(({ employee, name }) => ({ id: employee.id, name }));
  return (
    <>
      <div className="mb-4 flex flex-wrap items-end justify-between gap-3">
        <Field label={t('table.search')} className="w-full max-w-80">
          {(control) => <Input {...control} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />}
        </Field>
        <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={onUpload}>
          <UploadIcon aria-hidden="true" />
          {t('runPage.table.upload')}
        </Button>
      </div>
      {directory.truncated ? (
        <InlineMessage tone="warning" role="status" className="mb-2">
          {t('row.truncated', { n: directory.list.length })}
        </InlineMessage>
      ) : null}
      {rows.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('table.emptyTitle')} description={t('table.emptyDraft')} />
      ) : (
        <TableRegion label={t('row.draftCaption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('row.draftCaption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}><PickAll shown={shown} picking={picking} /></th>
                {wide ? ENTRY_KINDS.map((kind) => <th key={kind} scope="col" className={thClasses}>{t(`row.column.${kind}`)}</th>) : null}
              </tr>
            </thead>
            <tbody>
              {rows.map(({ employee, name }) => (
                <tr key={employee.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>
                    <PickOne person={{ id: employee.id, name }} picking={picking}>
                      <PersonButton name={name} onOpen={() => setPanel({ id: employee.id, name })} />
                      <span className="block text-xs font-normal text-muted-foreground">
                        <bdi dir="ltr" className="font-mono">{employee.employee_code}</bdi>
                      </span>
                    </PickOne>
                    {wide ? null : <PhoneEntries changes={changes} outside={outside} employeeId={employee.id} name={name} onShow={onShow(employee.id, name)} onAdd={onAdd(employee.id, name)} />}
                  </th>
                  {wide
                    ? ENTRY_KINDS.map((kind) => (
                        <td key={kind} className={tdClasses}>
                          <div className="flex flex-col items-start gap-1.5">
                            <EntryMarks changes={changes} employeeId={employee.id} name={name} kind={kind} onShow={onShow(employee.id, name)} editable />
                            {OUTSIDE_KINDS.includes(kind) ? <EntryMarks outside changes={outside} employeeId={employee.id} name={name} kind={kind} onShow={onShow(employee.id, name)} editable /> : null}
                            <AddEntryButton kind={kind} name={name} onAdd={onAdd(employee.id, name)} />
                          </div>
                        </td>
                      ))
                    : null}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      <PickBar picking={picking} onScreen={shown} />
      {panel ? (
        <EmployeePayPanel
          {...panelMonth(month)}
          employeeId={panel.id}
          name={panel.name}
          code={directory.byId.get(panel.id)?.employee_code ?? ''}
          about=""
          payslip={null}
          changes={changes}
          lineLabel={lineLabel}
          onAdd={onAdd(panel.id, panel.name)}
          onClose={() => setPanel(null)}
        />
      ) : null}
    </>
  );
}
