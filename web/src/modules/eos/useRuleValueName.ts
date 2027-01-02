import { useEosTranslation } from './useEosTranslation';

/** The name of a value of the end-of-service rules, by its path in the contract (`first_rate_bp`, `awards.RETIREMENT`). */
export function useRuleValueName(): (field: string) => string {
  const { t } = useEosTranslation();
  return (field) => {
    const [value = '', type] = field.split('.');
    return type ? t('rulesBelowLaw.award', { type: t(`type.${type}`, { defaultValue: type }) }) : t(`rulesBelowLaw.field.${value}`, { defaultValue: t('rulesBelowLaw.other') });
  };
}
