import { useEffect, useState } from 'react';
import { Field, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { readUnits } from '@/lib/numbers';
import type { FormulaPart, FormulaWords } from '../../formula/formulaModel';
import { payrollApi } from '../../payrollApi';
import { formatSar } from '../../payrollModel';
import type { AttendanceItemCheck } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { type AttendanceCode, attendanceKind } from './itemPaths';
import { useItemName } from './itemName';

// What the line of a made-up employee would be with the formula that stands in the form (T-0280 S3q). The server works it out as a
// run would; no employee is read and nothing is saved.

const ASK_AFTER_MS = 400;
/** Contract `AttendanceItemSample.quantity`: a month of the example has 30 days. */
const MOST = { HOURS: 31, DAYS: 30 };
/** What the fields start with. */
const START = { basic: '6000.00', HOUSING: '1500.00', other: '500.00', quantity: '1' };
const ofHours = (code: AttendanceCode) => ['LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'OVERTIME'].includes(code);

const amountOf = (typed: string) => readUnits(typed, { decimals: 2, digits: 8, money: true });

/** `written`: what is asked about. `ready`: no problem is known in it; until then nothing is asked, and what was typed here stays. `words`: what it may name. */
export function ExampleLine({ code, written, ready, words }: { code: AttendanceCode; written: { base: FormulaPart[] } | { formula: FormulaPart[] }; ready: boolean; words: FormulaWords }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [basic, setBasic] = useState(START.basic);
  const [amounts, setAmounts] = useState<Readonly<Record<string, string>>>({});
  const [quantity, setQuantity] = useState(START.quantity);
  const [answer, setAnswer] = useState<{ key: string; example: AttendanceItemCheck['example'] | null } | null>(null);

  const parts = 'base' in written ? written.base : written.formula;
  /** Housing belongs to almost every wage; the others are asked for where the formula names them. */
  const items = ['HOUSING', ...new Set(parts.flatMap((part) => (part.type === 'ITEM' && part.code !== 'HOUSING' ? [part.code] : [])))].filter((one) => words.items.some((item) => item.code === one));
  const typedOf = (item: string) => amounts[item] ?? (item === 'HOUSING' ? START.HOUSING : START.other);
  const basicAmount = amountOf(basic);
  const count = readUnits(quantity, { decimals: 0, digits: 2 });
  const given = items.map((item) => ({ code: item, amount: amountOf(typedOf(item)) }));
  const unit = ofHours(code) ? 'HOURS' : 'DAYS';
  const wrongCount = count === null || count < 1 || count > MOST[unit];
  const valid = ready && basicAmount !== null && !wrongCount && given.every(({ amount }) => amount !== null);
  const key = JSON.stringify({ ...written, sample: { basic_salary: basicAmount, items: given, quantity: count } });
  const waits = valid && answer?.key !== key;
  useEffect(() => {
    if (!waits) return;
    let current = true;
    const timer = setTimeout(() => {
      void callApi(() => payrollApi.checkAttendanceBase(client, code, JSON.parse(key) as Parameters<typeof payrollApi.checkAttendanceBase>[2])).then((outcome) => {
        if (current) setAnswer({ key, example: outcome.ok ? (outcome.data.example ?? null) : null });
      });
    }, ASK_AFTER_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [waits, client, code, key]);

  const kind = attendanceKind(code);
  const example = valid && answer?.key === key ? answer.example : undefined;
  const money = (label: string, value: string, onChange: (value: string) => void, name: string) => (
    <Field key={name} label={label} error={amountOf(value) === null ? t('paySettings.items.example.amount') : undefined}>
      {(control) => <Input {...control} name={`example ${name}`} inputMode="decimal" value={value} onChange={({ target }) => onChange(target.value)} />}
    </Field>
  );
  return (
    <section aria-labelledby="item-example" data-example className="flex flex-col gap-3 rounded-input bg-muted p-4">
      <h3 id="item-example" className="text-sm font-semibold">
        {t('paySettings.items.example.title')}
      </h3>
      <div className="grid items-start gap-3 sm:grid-cols-3">
        {money(t('line.BASIC'), basic, setBasic, 'BASIC')}
        {items.map((item) => money(nameOf(words.items.find((one) => one.code === item)!), typedOf(item), (value) => setAmounts((before) => ({ ...before, [item]: value })), item))}
        <Field label={t(`paySettings.items.example.${unit}`)} error={wrongCount ? t('paySettings.loans.range', { min: 1, max: MOST[unit] }) : undefined}>
          {(control) => <Input {...control} name="example quantity" inputMode="numeric" value={quantity} onChange={({ target }) => setQuantity(target.value)} />}
        </Field>
      </div>
      <div role="status" aria-live="polite" aria-busy={waits || undefined} className="text-sm">
        {!valid ? null : example === undefined ? (
          <p className="text-muted-foreground">{t('paySettings.items.example.waits')}</p>
        ) : example === null ? (
          <p className="text-muted-foreground">{t('paySettings.items.example.none')}</p>
        ) : (
          <>
            <p className="font-medium">{t(`paySettings.items.example.result.${kind}`, { amount: formatSar(example.amount) })}</p>
            {example.limited ? <p className="text-muted-foreground">{t(`paySettings.items.example.limited.${kind}`)}</p> : null}
          </>
        )}
      </div>
      <p className="text-xs text-muted-foreground">{t(code === 'SICK_LEAVE_REDUCED' ? 'paySettings.items.example.aboutSick' : 'paySettings.items.example.about')}</p>
    </section>
  );
}
