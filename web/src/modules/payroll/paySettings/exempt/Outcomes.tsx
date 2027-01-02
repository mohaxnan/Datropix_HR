import { InlineMessage } from '@/components/ui/field';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import type { Outcome } from './exemptModel';

const TONE = { unknown: 'warning', some: 'warning', untried: 'warning', done: 'success' } as const;

/** What became of each person, when not everybody was done: who, under each reason. */
export function Outcomes({ of: all }: { of: readonly Outcome[] }) {
  const { t } = usePayrollTranslation();
  const reasons = [...new Set(all.flatMap(({ why }) => why ?? []))];
  return (
    <>
      {reasons.map((why) => (
        <InlineMessage key={why} tone="danger" role="alert">
          <p className="font-semibold">{t(`paySettings.exempt.err.${why}`)}</p>
          {([false, true] as const).map((some) => {
            const them = all.filter((one) => one.why === why && Boolean(one.some) === some);
            return them.length > 0 ? (
              <div key={String(some)}>
                <p>{t(`paySettings.exempt.result.${some ? 'some' : 'refused'}`)}</p>
                <Names of={them} />
              </div>
            ) : null;
          })}
        </InlineMessage>
      ))}
      {(['unknown', 'some', 'untried', 'done'] as const).map((result) => {
        const them = all.filter((one) => (one.result === 'untried' && one.some ? 'some' : one.result) === result);
        return them.length > 0 ? (
          <InlineMessage key={result} tone={TONE[result]} role="status">
            <p className="font-semibold">{t(`paySettings.exempt.result.${result}`)}</p>
            <Names of={them} />
          </InlineMessage>
        ) : null;
      })}
    </>
  );
}

function Names({ of: all }: { of: readonly Outcome[] }) {
  return (
    <ul className="mt-1 list-disc ps-5">
      {all.map(({ id, label }) => (
        <li key={id}>
          <bdi>{label}</bdi>
        </li>
      ))}
    </ul>
  );
}
