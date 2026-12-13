import { civilDateToHijri, isCivilDate } from '@datropix/date-utils';
import { PlusIcon, Trash2Icon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import {
  RAMADAN_MAX_COUNT,
  type RamadanRow,
  ramadanProblems,
  ramadanRows,
  ramadanValue,
} from './settingsModel';

/** Hijri year of a range (from its start date); null while the start date is not a valid date. */
export function ramadanHijriYear(from: string): number | null {
  if (!isCivilDate(from)) return null;
  try {
    return civilDateToHijri(from).year;
  } catch {
    return null;
  }
}

/**
 * The company's Ramadan dates (spec 08 §2.3): a table «السنة الهجرية · من · إلى» with add / edit /
 * delete. Rows are civil dates; the Hijri year is shown from the start date. The value is the setting's
 * string list (`YYYY-MM-DD/YYYY-MM-DD`). Problems are hints; the server validates on save.
 */
export function RamadanRanges({
  id,
  value,
  readOnly,
  busy,
  describedBy,
  onChange,
}: {
  id: string;
  value: unknown;
  readOnly: boolean;
  busy: boolean;
  describedBy: string;
  onChange: (value: string[]) => void;
}) {
  const { t } = useAdminTranslation();
  const dates = useDateFormatters();
  const rows = ramadanRows(value);
  const problems = ramadanProblems(rows);

  const yearText = (from: string) => {
    const year = ramadanHijriYear(from);
    return year === null ? t('settings.ramadan.unknown_year') : t('settings.ramadan.hijri_year', { year });
  };
  const civilText = (date: string) => (isCivilDate(date) ? dates.civil(date) : t('settings.ramadan.unknown_year'));

  function update(index: number, patch: Partial<RamadanRow>) {
    onChange(ramadanValue(rows.map((row, i) => (i === index ? { ...row, ...patch } : row))));
  }

  if (rows.length === 0 && readOnly) {
    return (
      <p id={id} className="text-sm">
        {t('settings.ramadan.empty')}
      </p>
    );
  }

  return (
    <div className="flex flex-col gap-3">
      {rows.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('settings.ramadan.empty')}</p>
      ) : (
        <div className="overflow-x-auto">
          <table id={id} aria-describedby={describedBy} className="w-full min-w-80 text-sm">
            <caption className="sr-only">{t('settings.ramadan.caption')}</caption>
            <thead>
              <tr className="border-b border-border text-start text-xs text-muted-foreground">
                <th scope="col" className="py-2 pe-3 text-start font-medium">
                  {t('settings.ramadan.year')}
                </th>
                <th scope="col" className="py-2 pe-3 text-start font-medium">
                  {t('settings.ramadan.from')}
                </th>
                <th scope="col" className="py-2 pe-3 text-start font-medium">
                  {t('settings.ramadan.to')}
                </th>
                {readOnly ? null : (
                  <th scope="col" className="py-2 text-start font-medium">
                    <span className="sr-only">{t('settings.ramadan.actions')}</span>
                  </th>
                )}
              </tr>
            </thead>
            <tbody>
              {rows.map((row, index) => {
                const year = yearText(row.from);
                const problem = problems[index];
                const problemId = `${id}-problem-${index}`;
                return (
                  // Rows have no stable id: the position is the identity while editing.
                  <tr key={index} className="border-b border-border align-top last:border-b-0">
                    <th scope="row" className="py-2 pe-3 text-start font-medium tabular-nums">
                      {year}
                    </th>
                    {readOnly ? (
                      <>
                        <td className="py-2 pe-3">{civilText(row.from)}</td>
                        <td className="py-2 pe-3">{civilText(row.to)}</td>
                      </>
                    ) : (
                      <>
                        <td className="py-2 pe-3">
                          <Input
                            type="date"
                            value={row.from}
                            disabled={busy}
                            aria-label={t('settings.ramadan.from_label', { year })}
                            aria-invalid={problem ? true : undefined}
                            aria-describedby={problem ? problemId : undefined}
                            onChange={(event) => update(index, { from: event.target.value })}
                            className="max-w-44"
                          />
                        </td>
                        <td className="py-2 pe-3">
                          <Input
                            type="date"
                            value={row.to}
                            min={row.from || undefined}
                            disabled={busy}
                            aria-label={t('settings.ramadan.to_label', { year })}
                            aria-invalid={problem ? true : undefined}
                            aria-describedby={problem ? problemId : undefined}
                            onChange={(event) => update(index, { to: event.target.value })}
                            className="max-w-44"
                          />
                          {problem ? (
                            <p id={problemId} className="mt-1 text-xs font-medium text-danger-fg">
                              {t(`settings.ramadan.problem.${problem}`)}
                            </p>
                          ) : null}
                        </td>
                        <td className="py-2">
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            disabled={busy}
                            onClick={() => onChange(ramadanValue(rows.filter((_, i) => i !== index)))}
                            aria-label={t('settings.ramadan.remove_label', { year })}
                          >
                            <Trash2Icon className="size-4" aria-hidden="true" />
                            <span className="hidden sm:inline">{t('settings.ramadan.remove')}</span>
                          </Button>
                        </td>
                      </>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      {readOnly ? null : (
        <div className="flex flex-wrap items-center gap-3">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={busy || rows.length >= RAMADAN_MAX_COUNT}
            onClick={() => onChange(ramadanValue([...rows, { from: '', to: '' }]))}
          >
            <PlusIcon className="size-4" aria-hidden="true" />
            {t('settings.ramadan.add')}
          </Button>
          {rows.length >= RAMADAN_MAX_COUNT ? (
            <span className="text-xs text-muted-foreground">{t('settings.ramadan.max', { max: RAMADAN_MAX_COUNT })}</span>
          ) : null}
        </div>
      )}
    </div>
  );
}
