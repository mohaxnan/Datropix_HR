import { Link } from '@/app/router';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { correctedRules } from './eosModel';
import type { Settlement } from './eosTypes';
import { useEosTranslation } from './useEosTranslation';
import { useRuleValueName } from './useRuleValueName';

/**
 * The warning RULES_BELOW_LAW: which values of the rules version are below the legal minimum and what puts it
 * right. It speaks of the rules only: this settlement itself may well pay enough.
 */
export function RulesBelowLaw({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const { can } = usePermissions();
  const days = { from: dates.civil(s.rules_effective_from), last: dates.civil(s.last_working_day) };
  const name = useRuleValueName();
  const next = correctedRules(s);
  return (
    <>
      <p>{t('rulesBelowLaw.title', days)}</p>
      {s.rules_below_law?.length ? (
        <ul className="list-disc ps-5">
          {s.rules_below_law.map(({ field, article }) => (
            <li key={field}>{t('rulesBelowLaw.item', { value: name(field), article })}</li>
          ))}
        </ul>
      ) : null}
      <p>{t(`rulesBelowLaw.next.${next}`, days)}</p>
      {next === 'sent' || next === 'corrected' ? null : (
        <p>
          {t('rulesBelowLaw.who')}
          {can(PERMISSION.eosRuleManage) ? (
            <>
              {' '}
              <Link href="/admin/settings/eos" className="font-medium underline underline-offset-4">
                {t('rulesBelowLaw.open')}
              </Link>
            </>
          ) : null}
        </p>
      )}
    </>
  );
}
