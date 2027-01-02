import { useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { calcSettingsApi } from '../../calcSettings/calcSettingsApi';
import { EXAMPLE_HOURS, EXAMPLE_WAGE, hourExample } from '../../calcSettings/calcSettingsModel';
import { useValueText } from '../../calcSettings/calcSettingsUi';
import { PAYROLL_PATHS } from '../../paths';
import { formatSar } from '../../payrollModel';
import { RiyalText } from '../../RiyalText';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { useSettableGroups } from '../items/ItemValueFields';

/**
 * How the rate of an hour comes out, with numbers: the full wage by the days, by the hours. The days are those of the salary calculation
 * method of the chosen pay group (T-0286), so a company with several groups chooses one.
 */
export function HourExample() {
  const { t } = usePayrollTranslation();
  const groups = useSettableGroups();
  const [chosen, setChosen] = useState('');
  const group = groups.everyGroup.find(({ id }) => id === chosen) ?? groups.everyGroup.find((one) => one.is_default) ?? groups.everyGroup[0];

  if (groups.loading) return <Reading />;
  if (groups.failed) return <NotRead again={groups.reload} />;
  const several = groups.everyGroup.length > 1;
  return (
    <section aria-label={t('paySettings.hours.example.label')} className="flex flex-col gap-2 text-sm">
      <Short key={`short ${group?.id}`} group={group?.id ?? null} name={several ? (groups.nameOf(group?.id ?? '') ?? null) : null} />
      <details>
        <summary className="cursor-pointer text-muted-foreground max-md:py-3">{t('paySettings.hours.example.more')}</summary>
        <div className="mt-2 flex flex-col gap-3 rounded-input bg-muted px-3.5 py-3">
          {several ? (
            <Field label={t('paySettings.hours.example.group')} className="max-w-xs">
              {(control) => (
                <Select {...control} className="max-md:h-11" value={group?.id} onChange={({ target }) => setChosen(target.value)}>
                  {groups.everyGroup.map(({ id }) => (
                    <option key={id} value={id}>
                      {groups.nameOf(id)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : null}
          <Rates key={group?.id} group={group?.id ?? null} />
        </div>
      </details>
    </section>
  );
}

/** The whole of it in one sentence, with the days of the group: never with another number than its runs use. */
function Short({ group, name }: { group: string | null; /** Only where there are several groups. */ name: string | null }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => calcSettingsApi.read(client, group), [client, group]);
  // What cannot be read is said in the part under it.
  const [only, ...more] = state.status === 'ready' ? hourExample(state.data) : [];
  const facts = { wage: formatSar(EXAMPLE_WAGE), hours: EXAMPLE_HOURS };
  const one = only && more.length === 0 && only.takenOff.divisor === only.added.divisor ? only.added : null;
  return (
    <p>
      {t(name ? 'paySettings.hours.example.inGroup' : 'paySettings.hours.example.start', { name })}{' '}
      <RiyalText>{one ? t('paySettings.hours.example.short', { ...facts, days: one.divisor, amount: formatSar(one.amount) }) : t('paySettings.hours.example.shortVaries', facts)}</RiyalText>{' '}
      {t('paySettings.hours.example.todo')}
    </p>
  );
}

function Rates({ group }: { group: string | null }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const text = useValueText();
  const { state, reload } = useApiLoad(() => calcSettingsApi.read(client, group), [client, group]);
  if (state.status === 'loading') return <Reading />;
  if (state.status === 'failed') return <NotRead again={reload} />;
  const rows = hourExample(state.data);
  const sum = ({ divisor, amount }: { divisor: number; amount: number }) => <RiyalText>{t('paySettings.hours.example.sum', { wage: formatSar(EXAMPLE_WAGE), days: divisor, hours: EXAMPLE_HOURS, amount: formatSar(amount) })}</RiyalText>;
  const [only] = rows;
  // One rule for every month and both ways: one line, without a table.
  const plain = only && rows.length === 1 && only.takenOff.divisor === only.added.divisor;
  return (
    <>
      <p>
        {t('paySettings.hours.example.rule')} {t('paySettings.hours.example.basis', { basis: text.label('day_basis', state.data.day_basis) })}{' '}
        {group ? (
          <Link href={PAYROLL_PATHS.payGroup(group)} className={cn('rounded-input underline underline-offset-4 hover:no-underline', focusRingClasses)}>
            {t('paySettings.hours.example.change')}
          </Link>
        ) : null}
      </p>
      {plain ? (
        <p className="font-medium">{sum(only.added)}</p>
      ) : rows.length > 0 ? (
        <table className="w-full text-start">
          <caption className="sr-only">{t('paySettings.hours.example.rates')}</caption>
          <thead className="text-muted-foreground">
            <tr>
              {(['month', 'takenOff', 'added'] as const).map((key) => (
                <th key={key} scope="col" className="py-1 pe-3 text-start font-normal">
                  {t(`paySettings.hours.example.${key}`)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map(({ days, takenOff, added }) => (
              <tr key={days ?? 'every'}>
                <th scope="row" className="py-1 pe-3 text-start font-normal">
                  {days === null ? t('calc.cost.every') : t('calc.day_basis.fixed', { n: days })}
                </th>
                <td className="py-1 pe-3">{sum(takenOff)}</td>
                <td className="py-1">{sum(added)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : null}
      <p className="text-muted-foreground">{t('paySettings.hours.example.onTop')}</p>
      {/* The rule above is not the whole of it: what the run keeps to, whatever the policy says. */}
      <div>
        <p id="hour-limits">{t('paySettings.hours.example.limits')}</p>
        <ul aria-labelledby="hour-limits" className="mt-1 flex list-disc flex-col gap-1 ps-5">
          <li>{t('paySettings.hours.effect.overtime')}</li>
          <li>{t('paySettings.hours.effect.lateness')}</li>
        </ul>
      </div>
    </>
  );
}

function Reading() {
  const { t } = usePayrollTranslation();
  return (
    <p role="status" className="text-sm text-muted-foreground">
      {t('paySettings.hours.example.reading')}
    </p>
  );
}

function NotRead({ again }: { again: () => void }) {
  const { t } = usePayrollTranslation();
  return (
    <InlineMessage tone="warning">
      <p>{t('paySettings.hours.example.failed')}</p>
      <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground max-md:h-11" onClick={again}>
        {t('paySettings.hours.example.again')}
      </Button>
    </InlineMessage>
  );
}
