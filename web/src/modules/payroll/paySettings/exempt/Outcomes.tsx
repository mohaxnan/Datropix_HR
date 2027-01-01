import { InlineMessage } from '@/components/ui/field';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import type { Outcome } from './exemptModel';

const TONE = { unknown: 'warning', untried: 'warning', done: 'success' } as const;

/** What became of each person, when not everybody was done: who, under each reason. */
export function Outcomes({ of: all }: { of: readonly Outcome[] }) {
  const { t } = usePayrollTranslation();
  const reasons = [...new Set(all.flatMap(({ why }) => why ?? []))];
  return (
    <>
      {reasons.map((why) => (
        <InlineMessage key={why} tone="danger" role="alert">
          <p className="font-semibold">{t(`paySettings.exempt.err.${why}`)}</p>
          <p>{t('paySettings.exempt.result.refused')}</p>
          <Names of={all.filter((one) => one.why === why)} />
        </InlineMessage>
      ))}
      {(['unknown', 'untried', 'done'] as const).map((result) => {
        const them = all.filter((one) => one.result === result);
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
