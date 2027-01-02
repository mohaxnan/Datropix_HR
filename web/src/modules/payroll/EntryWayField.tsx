import { useEffect, useId, useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { type AdditionWays, START_WAYS, waysInForce } from './paySettings/items/additionWays';
import { payrollApi } from './payrollApi';
import type { EntryName, EntryPaymentWay, RunEntry } from './payrollTypes';
import type { useEntryNames } from './useEntryNames';
import { usePayrollTranslation } from './usePayrollTranslation';

// How one addition of a month, or its overtime (S3o), is paid (T-0280 S3f): with the salary in the run, or by hand outside it.

export const isOutside = (entry: Pick<RunEntry, 'payment_way'>): boolean => entry.payment_way === 'OUTSIDE_RUN';

/** Null: the server did not say. */
const waysOfName = (name: EntryName | undefined): AdditionWays | null => (name?.payment_way ? waysInForce(name) : null);

/**
 * The ways of the addition in the form, in the pay group of the run. `code` '' = a name nobody used before, which is paid
 * as every addition is at the start. Null = not known (yet); `failed` = the server did not say.
 */
export function useEntryWays({ asks, code, name, isNew, names, group }: { /** An addition with an amount. */ asks: boolean; code: string; name: string; isNew: boolean; names: ReturnType<typeof useEntryNames>; group: string | undefined }): { ways: AdditionWays | null; failed: boolean } {
  const client = useApiClient();
  const listed = waysOfName(names.items.find((item) => item.code === code));
  /** The list has the newest names of the company, not every one: an older one is looked up by its words. */
  const [answer, setAnswer] = useState<{ key: string; ways: AdditionWays | null } | null>(null);
  const key = JSON.stringify([code, group]);
  const looks = asks && code !== '' && code !== 'OVERTIME' && listed === null && names.settled && answer?.key !== key;
  useEffect(() => {
    if (!looks) return;
    let active = true;
    void callApi(() => payrollApi.entryNames(client, 'ADDITION', name, group)).then((outcome) => {
      if (active) setAnswer({ key, ways: outcome.ok ? waysOfName(outcome.data.items.find((item) => item.code === code)) : null });
    });
    return () => {
      active = false;
    };
  }, [client, looks, key, code, name, group]);
  const overtime = useOvertimeWays(asks && code === 'OVERTIME', group, names.visit);
  if (!asks) return { ways: null, failed: false };
  if (code === 'OVERTIME') return overtime;
  if (isNew) return { ways: START_WAYS, failed: false };
  const ways = listed ?? (answer?.key === key ? answer.ways : null);
  return { ways, failed: ways === null && (names.failed || answer?.key === key) };
}

/** Overtime has no name to ask for: its ways are those of the item (T-0280 S3o). Who may not read the items writes no way, and the server takes the default. */
function useOvertimeWays(asks: boolean, group: string | undefined, visit: number): { ways: AdditionWays | null; failed: boolean } {
  const client = useApiClient();
  const [answer, setAnswer] = useState<{ group: string | undefined; ways: AdditionWays | null } | null>(null);
  useEffect(() => {
    if (!asks) return;
    let active = true;
    void callApi(() => payrollApi.attendanceItems(client, group ?? null)).then((outcome) => {
      const item = outcome.ok ? outcome.data.items.find(({ code }) => code === 'OVERTIME') : undefined;
      if (active) setAnswer({ group, ways: item ? waysInForce(item) : null });
    });
    return () => {
      active = false;
    };
  }, [client, asks, group, visit]);
  const known = answer?.group === group ? answer : null;
  return { ways: known?.ways ?? null, failed: known !== null && known.ways === null };
}

/** The choice between the ways; with one way only the sentence that it is paid by hand, and nothing for the usual one. */
export function EntryWayField({ options, standard, value, error, overtime = false, onChange }: { options: readonly EntryPaymentWay[]; /** The default of the item, named beside it. */ standard: EntryPaymentWay | null; value: EntryPaymentWay | null; error?: string; overtime?: boolean; onChange: (way: EntryPaymentWay) => void }) {
  const { t } = usePayrollTranslation();
  const id = useId();
  const problem = error ? (
    <p id={`${id}-error`} className="text-xs font-medium text-danger-fg">
      {error}
    </p>
  ) : null;
  if (options.length < 2) {
    return value === 'OUTSIDE_RUN' || problem ? (
      <div role="status" className="flex flex-col gap-1.5" data-entry-way={value ?? ''}>
        {problem}
        {value === 'OUTSIDE_RUN' ? <InlineMessage>{t(overtime ? 'entries.way.onlyOutsideOvertime' : 'entries.way.onlyOutside')}</InlineMessage> : null}
      </div>
    ) : null;
  }
  return (
    <fieldset className="flex min-w-0 flex-col gap-2" aria-describedby={error ? `${id}-error` : undefined} data-entry-way={value ?? ''}>
      <legend className="mb-1 text-sm font-medium">{t('entries.way.label')}</legend>
      {options.map((way) => (
        <div key={way}>
          <label className="flex min-h-6 cursor-pointer items-center gap-2 text-sm max-md:min-h-11">
            <input type="radio" name={`${id}-way`} value={way} className="size-4 shrink-0 accent-primary" checked={value === way} aria-describedby={`${id}-${way}`} aria-invalid={error ? true : undefined} onChange={() => onChange(way)} />
            {t(`paySettings.items.pay.way.${way}`)}
            {standard === way ? <span className="text-muted-foreground">({t('entries.way.standard')})</span> : null}
          </label>
          <p id={`${id}-${way}`} className="ps-6 text-sm text-muted-foreground">
            {t(`entries.way.${overtime ? 'aboutOvertime' : 'about'}.${way}`)}
          </p>
        </div>
      ))}
      {problem}
    </fieldset>
  );
}
