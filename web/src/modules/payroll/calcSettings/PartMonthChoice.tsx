import type { Schemas } from '@datropix/api-client';
import { type ReactNode, useId, useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { formatSar } from '../payrollModel';
import { RiyalText } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { calcSettingsApi } from './calcSettingsApi';
import { Choice } from './Choice';
import { type CalculationSettings, EXAMPLE_WAGE, isByParts, offeredOf, takesParts, workedDaysIn } from './calcSettingsModel';
import { useValueText } from './calcSettingsUi';

// How a month worked in part is paid (T-0287): by the days of the calendar, or the wage of a day times the worked days, whose count is
// chosen inside its card.

/** `picked`: chosen now, null = as the company. `basis`: the day basis chosen now. `apart`: what is chosen doesn't go with it. */
export function PartMonthChoice({ settings, picked, basis, apart, lead, onPick }: { settings: CalculationSettings; picked: string | null; basis: string | null; apart: boolean; lead?: ReactNode; onPick: (proration: string) => void }) {
  const { t } = usePayrollTranslation();
  const text = useValueText();
  const offered = offeredOf(settings, 'proration');
  const ways = offered.filter(isByParts);
  const isParts = picked !== null && ways.includes(picked);
  const [lastWay, setLastWay] = useState(() => (isParts ? picked : (ways[0] ?? '')));
  const way = isParts ? picked : lastWay;
  const refused = basis !== null && !takesParts(basis);
  // 24 and 26 are only a limit; 30 is a count of its own.
  const wayText = (days: number | null) => (days === null ? t('calc.proration.byCalendar') : t(days < 30 ? 'calc.proration.atMost' : 'calc.proration.fixed', { n: days }));
  return (
    <>
      {lead}
      {offered
        .filter((one) => !isByParts(one))
        .map((one) => (
          <Choice key={one} name="proration" checked={picked === one} label={text.label('proration', one)} about={text.about('proration', one)} onChange={() => onPick(one)} />
        ))}
      {way ? (
        <Choice name="proration" checked={isParts} disabled={refused && !isParts} label={text.label('proration', way)} about={text.about('proration', way)} onChange={() => onPick(way)}>
          {isParts && ways.length > 1 ? (
            <Select
              name="worked_days"
              aria-label={t('calc.proration.days')}
              className="mt-2.5 w-auto min-w-40"
              value={way}
              onChange={({ target }) => {
                setLastWay(target.value);
                onPick(target.value);
              }}
            >
              {ways.map((one) => (
                <option key={one} value={one}>
                  {wayText(workedDaysIn(one))}
                </option>
              ))}
            </Select>
          ) : null}
          {isParts ? (
            <ul className="mt-2.5 flex list-disc flex-col gap-1 ps-5 text-muted-foreground">
              <li>{t('calc.proration.limits')}</li>
              <li>{t('calc.proration.noneWorked')}</li>
              <li>{t('calc.proration.leave')}</li>
            </ul>
          ) : null}
          {refused && !isParts ? <p className="mt-1.5">{t('calc.pair.notNow')}</p> : null}
        </Choice>
      ) : null}
      {apart ? <InlineMessage tone="warning">{t('calc.pair.apart')}</InlineMessage> : null}
    </>
  );
}

type Example = Schemas['PreviewExample'];
const inPart = ({ case: what }: Example) => what === 'JOINER' || what === 'LEAVER';

/** What somebody who joined or left inside the month is paid with these two choices, worked out by the server before they are saved. */
export function PartExample({ groupId, basis, proration }: { groupId: string | null; basis: string; proration: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const titleId = useId();
  const [chosen, setChosen] = useState(31);
  const { state, reload } = useApiLoad(() => calcSettingsApi.preview(client, groupId, basis, proration, EXAMPLE_WAGE), [client, groupId, basis, proration]);
  if (state.status === 'loading') return <LoadingState lines={4} />;
  if (state.status === 'failed')
    return (
      <InlineMessage tone="warning" role="status">
        <p>{t('calc.partExample.failed')}</p>
        <Button type="button" variant="outline" size="sm" className="mt-2 max-md:h-11" onClick={reload}>
          {t('calc.partExample.again')}
        </Button>
      </InlineMessage>
    );
  const examples = state.data.examples.filter(inPart);
  const months = [...new Set(examples.map(({ month_days: days }) => days))];
  const month = months.includes(chosen) ? chosen : months.at(-1);
  const rows = examples.filter(({ month_days: days }) => days === month);
  if (rows.length === 0) return null;
  return (
    <div role="group" aria-labelledby={titleId} className="flex flex-col gap-3 text-sm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p id={titleId} className="font-semibold">
          <RiyalText>{t('calc.partExample.caption', { amount: formatSar(EXAMPLE_WAGE) })}</RiyalText>
        </p>
        <Select name="example_month" aria-label={t('calc.cost.month')} className="w-auto min-w-36" value={String(month)} onChange={({ target }) => setChosen(Number(target.value))}>
          {months.map((days) => (
            <option key={days} value={days}>
              {t('calc.partExample.monthOf', { n: days })}
            </option>
          ))}
        </Select>
      </div>
      <table aria-labelledby={titleId} className="w-full border-separate border-spacing-0 rounded-input bg-muted text-start">
        <thead className="text-muted-foreground">
          <tr>
            {(['who', 'days', 'paid'] as const).map((column) => (
              <th key={column} scope="col" className="px-3.5 pt-2.5 pb-1 text-start font-normal">
                {t(`calc.partExample.${column}`)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={`${row.case}-${row.day}`}>
              <th scope="row" className="px-3.5 py-1.5 text-start align-top font-normal">
                {t(row.case === 'JOINER' ? 'calc.partExample.joined' : 'calc.partExample.left', { day: row.day })}
              </th>
              <td className="px-3.5 py-1.5 align-top">{row.employed_days}</td>
              <td className="px-3.5 py-1.5 align-top">
                {formatSar(row.paid)}
                {row.raised ? <span className="block text-muted-foreground">{t('calc.partExample.raised')}</span> : null}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {rows.some(({ raised }) => raised) ? <p className="text-muted-foreground">{t('calc.partExample.raisedWhy')}</p> : null}
    </div>
  );
}
