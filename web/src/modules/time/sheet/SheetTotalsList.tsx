import type { SheetTotals } from './sheetTypes';
import { useSheetText } from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

/** One person's totals of the month: his panel on the sheet, and his own page. */
export function SheetTotalsList({ totals, title, id }: { totals: SheetTotals; title: string; id: string }) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  const days: Array<[string, number]> = [
    [t('people.col.scheduled'), totals.scheduled_days],
    [t('people.col.present'), totals.present_days],
    [t('people.col.absent'), totals.absent_days],
    [t('people.col.excused'), totals.excused_days],
    [t('people.col.leave'), totals.leave_days],
    [t('people.col.missing'), totals.missing_punch_days],
    [t('people.col.exempt'), totals.deduction_exempt_days ?? 0],
  ];
  const minutes: Array<[string, number]> = [
    [t('people.col.late'), totals.late_minutes],
    [t('people.col.early'), totals.early_leave_minutes],
    [t('people.col.short'), totals.short_minutes],
    [t('people.col.waived'), totals.waived_minutes],
    [t('people.col.covered'), totals.excused_minutes],
    [t('people.col.overtime'), totals.overtime_accepted_minutes],
    [t('people.col.waiting'), totals.overtime_waiting_minutes],
    [t('people.col.refused'), totals.overtime_refused_minutes],
  ];
  // Work days and present days always; the rest only when there is something to say.
  const shown: Array<[string, string]> = [
    ...days.filter(([, value], index) => index < 2 || value > 0).map(([label, value]): [string, string] => [label, String(value)]),
    ...minutes.filter(([, value]) => value > 0).map(([label, value]): [string, string] => [label, text.duration(value)]),
  ];
  return (
    <section aria-labelledby={id}>
      <h3 id={id} className="mb-3 text-base font-semibold">
        {title}
      </h3>
      <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        {shown.map(([label, value]) => (
          <div key={label} className="rounded-input border border-border p-3">
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="mt-1 text-sm font-semibold tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
      {totals.deduction_exempt_days ? <p className="mt-2 text-xs text-muted-foreground">{t('people.exemptNote')}</p> : null}
    </section>
  );
}
