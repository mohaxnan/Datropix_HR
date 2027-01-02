import { ApiFailureState, LoadingState } from '@/components/states';
import type { PayItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { ScopeField, type SettableGroups } from './ItemValueFields';
import { WayChoice } from './WayChoice';
import { waysInForce } from './additionWays';
import { type ItemValue, WHOLE_COMPANY } from './itemValue';

/** The part "payment" of the form of an addition (T-0280 S3f): for whom it is set, and whether the run or the company's own hand pays it. */
export function ItemPaymentFields({ item, value, groups, disabled }: { item: PayItem | null; value: ItemValue; groups: SettableGroups; /** While it is being saved. */ disabled: boolean }) {
  const { t } = usePayrollTranslation();
  const { now, scope } = value;
  const { paid } = now.choice;
  /** What the company has now: known from its own setting, or from a group that follows it. */
  const company = value.company ?? (now.setting?.payment_way_inherited ? now.setting : null);
  const ofCompany = company ? waysInForce(company) : null;

  return (
    <SettingsCard id="addition-payment" title={t('paySettings.items.pay.title')} about={t('paySettings.items.pay.question')}>
      {item ? <ScopeField value={value} groups={groups} disabled={disabled} hint={t('paySettings.items.pay.scopeHint')} /> : null}
      {now.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : now.status === 'failed' && now.failure ? (
        <ApiFailureState failure={now.failure} onRetry={value.retry} headingLevel={3} />
      ) : (
        <>
          <WayChoice
            value={paid}
            company={ofCompany}
            start={ofCompany ?? (now.setting ? waysInForce(now.setting) : null)}
            offered={now.setting}
            forGroup={scope !== WHOLE_COMPANY}
            disabled={disabled}
            onChange={(next) => value.choose({ paid: next })}
          />
          {!paid && value.changedScopes.includes(WHOLE_COMPANY) ? <p className="text-sm text-muted-foreground">{t('paySettings.items.value.companySaved')}</p> : null}
        </>
      )}
    </SettingsCard>
  );
}
