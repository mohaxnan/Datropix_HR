import { ApiFailureState, LoadingState } from '@/components/states';
import { Field, Select } from '@/components/ui/field';
import type { PayItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { ScopeField, type SettableGroups } from './ItemValueFields';
import { WaysFields } from './WaysFields';
import { offeredWays, waysInForce } from './additionWays';
import { type ItemValue, WHOLE_COMPANY } from './itemValue';

/** The part "payment" of the form of an addition (T-0280 S3f): for whom it is set, and whether the run or the company's own hand pays it. */
export function ItemPaymentFields({ item, value, groups, disabled }: { item: PayItem | null; value: ItemValue; groups: SettableGroups; /** While it is being saved. */ disabled: boolean }) {
  const { t } = usePayrollTranslation();
  const { now, scope } = value;
  const { paid } = now.choice;
  const forGroup = scope !== WHOLE_COMPANY;
  /** What the company has now: known from its own setting, or from a group that follows it. */
  const company = value.company ?? (now.setting?.payment_way_inherited ? now.setting : null);
  const ofCompany = company ? waysInForce(company) : null;
  const nameOf = (way: 'IN_RUN' | 'OUTSIDE_RUN') => t(`paySettings.items.pay.way.${way}`);

  return (
    <SettingsCard id="addition-payment" title={t('paySettings.items.pay.title')} about={t('paySettings.items.pay.question')}>
      {item ? <ScopeField value={value} groups={groups} disabled={disabled} hint={t('paySettings.items.pay.scopeHint')} /> : null}
      {now.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : now.status === 'failed' && now.failure ? (
        <ApiFailureState failure={now.failure} onRetry={value.retry} headingLevel={3} />
      ) : (
        <>
          {forGroup ? (
            <Field label={t('paySettings.items.pay.forGroup')}>
              {(control) => (
                <Select
                  {...control}
                  disabled={disabled}
                  className="max-md:h-11"
                  value={paid ? 'OWN' : 'AS_COMPANY'}
                  onChange={({ target }) => value.choose({ paid: target.value === 'OWN' ? (ofCompany ?? (now.setting ? waysInForce(now.setting) : null)) : null })}
                >
                  <option value="AS_COMPANY">{t('paySettings.items.value.ways.AS_COMPANY')}</option>
                  <option value="OWN">{t('paySettings.items.pay.own')}</option>
                </Select>
              )}
            </Field>
          ) : null}
          {paid ? (
            <WaysFields
              offered={offeredWays(now.setting)}
              value={paid}
              text={{ title: t('paySettings.items.pay.ways'), note: t('paySettings.items.pay.note'), name: nameOf, about: (way) => t(`paySettings.items.pay.about.${way}`) }}
              disabled={disabled}
              onChange={(next) => value.choose({ paid: next })}
            />
          ) : ofCompany ? (
            <p className="text-sm text-muted-foreground">
              {ofCompany.ways.length > 1 ? t('paySettings.items.pay.companyBoth', { way: nameOf(ofCompany.default) }) : t('paySettings.items.pay.companyOne', { way: nameOf(ofCompany.default) })}
            </p>
          ) : null}
          {!paid && value.changedScopes.includes(WHOLE_COMPANY) ? <p className="text-sm text-muted-foreground">{t('paySettings.items.value.companySaved')}</p> : null}
        </>
      )}
    </SettingsCard>
  );
}
