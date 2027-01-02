import { Field, Select } from '@/components/ui/field';
import type { PayItemSetting } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { WaysFields } from './WaysFields';
import { type AdditionWays, offeredWays } from './additionWays';

/** The ways an addition or overtime is paid, for the company or one pay group; null: the group follows the company. */
export function WayChoice({ value, company, start, offered, forGroup, overtime = false, disabled, onChange }: { value: AdditionWays | null; /** What the company has; null: not known. */ company: AdditionWays | null; /** What a choice of the group's own starts from. */ start: AdditionWays | null; offered: Pick<PayItemSetting, 'offered_payment_ways' | 'payment_way'> | null; forGroup: boolean; overtime?: boolean; disabled: boolean; onChange: (next: AdditionWays | null) => void }) {
  const { t } = usePayrollTranslation();
  const nameOf = (way: 'IN_RUN' | 'OUTSIDE_RUN') => t(`paySettings.items.pay.way.${way}`);
  return (
    <>
      {forGroup ? (
        <Field label={t('paySettings.items.pay.forGroup')}>
          {(control) => (
            <Select {...control} disabled={disabled} className="max-md:h-11" value={value ? 'OWN' : 'AS_COMPANY'} onChange={({ target }) => onChange(target.value === 'OWN' ? start : null)}>
              <option value="AS_COMPANY">{t('paySettings.items.value.ways.AS_COMPANY')}</option>
              <option value="OWN">{t('paySettings.items.pay.own')}</option>
            </Select>
          )}
        </Field>
      ) : null}
      {value ? (
        <WaysFields
          offered={offeredWays(offered)}
          value={value}
          text={{ title: t('paySettings.items.pay.ways'), note: t(overtime ? 'paySettings.items.pay.noteOvertime' : 'paySettings.items.pay.note'), name: nameOf, about: (way) => t(`paySettings.items.pay.${overtime ? 'aboutOvertime' : 'about'}.${way}`) }}
          disabled={disabled}
          onChange={onChange}
        />
      ) : company ? (
        <p className="text-sm text-muted-foreground">{t(company.ways.length > 1 ? 'paySettings.items.pay.companyBoth' : 'paySettings.items.pay.companyOne', { way: nameOf(company.default) })}</p>
      ) : null}
    </>
  );
}
