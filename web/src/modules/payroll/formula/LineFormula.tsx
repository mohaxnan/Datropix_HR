import type { Schemas } from '@datropix/api-client';
import { currentLocale } from '@/app/i18n';
import { InlineMessage } from '@/components/ui/field';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { PayLine, Payslip } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { withNamesApart } from './formulaModel';

// What a formula did in a calculated month (T-0280 S3): the rule with the values used, and where it could not be worked out.
// Every figure comes from the server; none is worked out here.

type Basis = Schemas['LineFormula'];

/** As a row under the line of a payslip; nothing for a line without a formula. */
export function LineFormulaRow({ line, columns }: { line: PayLine; columns: number }) {
  if (!line.formula) return null;
  return (
    <tr className="border-b border-border">
      <td colSpan={columns} className="pb-2">
        <LineFormula basis={line.formula} code={line.code} />
      </td>
    </tr>
  );
}

export function LineFormula({ basis, code }: { basis: Basis; code: string }) {
  const { t, i18n } = usePayrollTranslation();
  const pick = usePick();
  const language = currentLocale(i18n) === 'en' ? 'en' : 'ar';
  const sentence = withNamesApart(basis.sentence[language], language);
  /** The amount of the line is not the result of the formula, but the limit it went past. */
  const limited = basis.raised_to ?? basis.lowered_to ?? null;
  return (
    <div className="rounded-input bg-muted px-3 py-2 text-xs text-muted-foreground" data-line-formula="">
      <p className="font-medium text-foreground">{t(limited !== null ? 'formula.label' : 'formula.line.title')}</p>
      <p className="mt-1 wrap-anywhere">{sentence}</p>
      {basis.values.length > 0 ? (
        <>
          <p className="mt-1.5 font-medium text-foreground">{t('formula.line.values')}</p>
          <dl className="mt-0.5 flex flex-col gap-0.5">
            {basis.values.map(({ name_ar, name_en, value }, index) => (
              <div key={index} className="flex flex-wrap justify-between gap-x-4">
                <dt>
                  <bdi>{pick(name_ar, name_en)}</bdi>
                </dt>
                <dd className="tabular-nums">{/^-?[\d.]+$/.test(value) ? <bdi dir="ltr">{value}</bdi> : t(`formula.text.${value}`, { defaultValue: t('formula.unknown') })}</dd>
              </div>
            ))}
          </dl>
        </>
      ) : null}
      {limited !== null ? (
        <p className="mt-1.5 font-medium text-foreground" data-limited="">
          {t(basis.raised_to == null ? 'formula.line.lowered' : code === 'OVERTIME' ? 'formula.line.raisedOvertime' : 'formula.line.raised')} <Sar halalas={limited} unit />
        </p>
      ) : null}
    </div>
  );
}

/** Each allowance whose formula could not be worked out for one person, and why. */
export function FormulaStops({ stops }: { stops: readonly Schemas['FormulaStop'][] }) {
  const pick = usePick();
  if (stops.length === 0) return null;
  return (
    <ul className="flex list-disc flex-col gap-1 ps-5">
      {stops.map(({ code, name_ar, name_en, text_ar, text_en }) => (
        <li key={code}>
          <span className="font-medium">
            <bdi>{pick(name_ar, name_en)}</bdi>:
          </span>{' '}
          {pick(text_ar, text_en)}
        </li>
      ))}
    </ul>
  );
}

/** Under the warning FORMULA_STOPPED of a payslip. */
export const WarningDetail = ({ payslip, code }: { payslip: Pick<Payslip, 'facts'>; code: string }) => (code === 'FORMULA_STOPPED' ? <FormulaStops stops={payslip.facts.formula_stops ?? []} /> : null);

/** In the details of one item: why there is no amount of it. */
export function StoppedNote({ payslip, code }: { payslip: Pick<Payslip, 'facts'>; code: string }) {
  const pick = usePick();
  const stop = payslip.facts.formula_stops?.find((one) => one.code === code);
  return stop ? <InlineMessage tone="warning">{pick(stop.text_ar, stop.text_en)}</InlineMessage> : null;
}

/**
 * What a day or an hour of an item is priced from, where the formula gives nothing for this employee and the month has no such day:
 * a change of his attendance after the lock is not priced (`ItemBase.problem`). With such a day it is a stop, and said there.
 */
export function BaseProblems({ payslip, locked }: { payslip: Pick<Payslip, 'facts'>; /** The run is locked: a later difference keeps the rates of this payslip, so correcting the formula no longer helps this month. */ locked: boolean }) {
  const { t, i18n } = usePayrollTranslation();
  const language = currentLocale(i18n) === 'en' ? 'en' : 'ar';
  const stopped = new Set(payslip.facts.formula_stops?.map(({ code }) => code));
  const bases = Object.entries(payslip.facts.attendance?.rates?.bases ?? {}).filter(([code, { problem }]) => problem && !stopped.has(code));
  if (bases.length === 0) return null;
  return (
    <section data-base-problems="" className="flex flex-col gap-2 text-sm print:hidden">
      <h2 className="font-semibold">{t('formula.base.title')}</h2>
      <ul className="flex list-disc flex-col gap-1.5 ps-5">
        {bases.map(([code, { rule, problem }]) => (
          <li key={code}>
            <span className="font-medium">{t(`line.${code}`, { defaultValue: code })}</span>: {t(`formula.base.reason.${problem!}`, { defaultValue: '' })}
            <span className="block text-xs wrap-anywhere text-muted-foreground">
              {t('formula.label')}: {withNamesApart(rule.sentence[language], language)}
            </span>
          </li>
        ))}
      </ul>
      <p className="text-muted-foreground">{t(locked ? 'formula.base.locked' : 'formula.base.later')}</p>
    </section>
  );
}
