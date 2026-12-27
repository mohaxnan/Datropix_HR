import { useEffect, useRef } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { TableRegion, usePersonLabel } from '@/modules/approvals/approvalsUi';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { editTouchedNothing } from './holidaysModel';
import type { HolidayEdit, HolidayTouchedLeave } from './leaveTypes';
import { Days, leaveTdClasses, leaveThClasses, useLeaveTypes } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';

type Group = 'recounted' | 'pending_without_days' | 'approved';

/** Recounted first (done), then what HR should look at: pending with no day left, approved ones (not changed, T-0153). */
const GROUPS: ReadonlyArray<{ key: Group; tone: 'success' | 'warning' | 'info' }> = [
  { key: 'recounted', tone: 'success' },
  { key: 'pending_without_days', tone: 'warning' },
  { key: 'approved', tone: 'info' },
];

/**
 * What an edited or confirmed holiday did to the leave requests of its old and new days (T-0254 S4, `HolidayEdit`):
 * PENDING requests counted again, PENDING ones left alone because they would count no day, and APPROVED ones the
 * change touches (never changed here). A private type reads «إجازة» (T-0247).
 */
export function HolidayEditResult({ edit, onDismiss }: { edit: HolidayEdit; onDismiss: () => void }) {
  const { t } = useLeaveTranslation();
  const heading = useRef<HTMLHeadingElement>(null);
  // u764-1: the section appears after a dialog closes; the reader is taken to it (every new account of an edit).
  // The frame lets the closing dialog give the focus back to its row button first.
  useEffect(() => {
    const frame = requestAnimationFrame(() => heading.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [edit]);
  return (
    <section aria-labelledby="holiday-edit-result" className="mb-4 flex flex-col gap-3 rounded-card border border-border p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 ref={heading} id="holiday-edit-result" tabIndex={-1} className={`text-base font-semibold ${focusRingClasses}`}>
          {t('holidays.effects.title')}
        </h2>
        <Button type="button" size="sm" variant="ghost" onClick={onDismiss}>
          {t('holidays.effects.dismiss')}
        </Button>
      </div>
      {editTouchedNothing(edit) ? (
        <p className="text-sm text-muted-foreground">{t('holidays.effects.none')}</p>
      ) : (
        GROUPS.filter(({ key }) => edit[key].length > 0).map(({ key, tone }) => (
          <div key={key} className="flex flex-col gap-2">
            <InlineMessage tone={tone}>{t(`holidays.effects.${key}`, { count: edit[key].length })}</InlineMessage>
            <TouchedTable label={t(`holidays.effects.caption.${key}`)} items={edit[key]} />
          </div>
        ))
      )}
    </section>
  );
}

function TouchedTable({ label, items }: { label: string; items: readonly HolidayTouchedLeave[] }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const person = usePersonLabel();
  const leaveTypes = useLeaveTypes();
  const people = useVisibleEmployees();
  const nameOf = (id: string) => {
    const found = people.state.status === 'ready' ? people.state.data.items.find((employee) => employee.id === id) : undefined;
    return found ? person(found) : t('holidays.effects.employee');
  };
  return (
    <TableRegion label={label}>
      <table className="w-full text-sm">
        <caption className="sr-only">{label}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={leaveThClasses}>{t('holidays.effects.col.employee')}</th>
            <th scope="col" className={leaveThClasses}>{t('holidays.effects.col.type')}</th>
            <th scope="col" className={leaveThClasses}>{t('holidays.effects.col.dates')}</th>
            <th scope="col" className={leaveThClasses}>{t('holidays.effects.col.before')}</th>
            <th scope="col" className={leaveThClasses}>{t('holidays.effects.col.after')}</th>
          </tr>
        </thead>
        <tbody>
          {items.map((item) => (
            <tr key={item.request_id} className="border-t border-border">
              <th scope="row" className={leaveThClasses}>{nameOf(item.employee_id)}</th>
              <td className={leaveTdClasses}>{leaveTypes.name(item.leave_type_code)}</td>
              <td className={leaveTdClasses}>
                {item.start_date === item.end_date
                  ? dates.civil(item.start_date)
                  : t('holidays.effects.dates', { from: dates.civil(item.start_date), to: dates.civil(item.end_date) })}
              </td>
              <td className={leaveTdClasses}>
                <Days value={item.days_before} />
              </td>
              <td className={leaveTdClasses}>
                <Days value={item.days_after} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}
