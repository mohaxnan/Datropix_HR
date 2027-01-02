import { currentLocale } from '@/app/i18n';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { FormulaField, FormulaNotes, FormulaSentence } from '../../formula/FormulaField';
import { isBeyondField, withNamesApart } from '../../formula/formulaModel';
import { useGroupName, usePayGroups } from '../../payGroups/PayGroupUi';
import { type PayGroup, hasOwnGroups } from '../../payGroups/payGroupsModel';
import type { PayItem, PayItemSetting } from '../../payrollTypes';
import { useLegalEntities } from '../../payrollUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { type ItemValue, type Way, WHOLE_COMPANY, isHousing } from './itemValue';

// The part "value" of the form of an allowance (T-0280 S3): for whom it is set, the way of working it out, and the formula.

const NO_GROUPS: PayGroup[] = [];

/** The pay groups an item can be set for apart; none when the company never made one. */
export function useSettableGroups() {
  const { load, groups } = usePayGroups();
  const entities = useLegalEntities();
  const groupName = useGroupName();
  const several = new Set(groups.map(({ legal_entity_id }) => legal_entity_id)).size > 1;
  return {
    groups: hasOwnGroups(groups) ? groups.filter(({ active }) => active) : NO_GROUPS,
    /** Every group in use, also the only one. */
    everyGroup: groups.filter(({ active }) => active),
    loading: load.state.status === 'loading',
    failed: load.state.status === 'failed',
    reload: load.reload,
    /** It is there and in use, also where nothing is set for a group of its own. */
    inUse: (id: string) => groups.some((one) => one.id === id && one.active),
    /** With more than one legal entity its name stands beside that of the group: each has a default group called the same. */
    nameOf(id: string): string | undefined {
      const group = groups.find((one) => one.id === id);
      if (!group) return undefined;
      const entity = several ? entities.list.find((one) => one.id === group.legal_entity_id) : undefined;
      return entity ? `${groupName(group)} (${entities.name(entity.id)})` : groupName(group);
    },
  };
}
export type SettableGroups = ReturnType<typeof useSettableGroups>;

/** A stored formula that is only shown, in the words of the server: they name also what this page does not offer. */
function StoredFormula({ title, formula }: { title?: string; formula: NonNullable<PayItemSetting['formula']> }) {
  const { i18n } = usePayrollTranslation();
  const language = currentLocale(i18n) === 'en' ? 'en' : 'ar';
  return <FormulaSentence title={title} text={withNamesApart(formula.sentence[language], language)} />;
}

/** For whom it is set: the whole company or one pay group. Each keeps what was chosen for it while another one is shown. */
export function ScopeField({ value, groups, disabled, hint }: { value: ItemValue; groups: SettableGroups; disabled: boolean; hint: string }) {
  const { t } = usePayrollTranslation();
  const { scope } = value;
  const scopeText = (id: string) => {
    const name = groups.nameOf(id) ?? t('paySettings.items.value.wholeCompany');
    return value.changedScopes.includes(id) ? t('paySettings.items.value.changed', { name }) : name;
  };

  return (
    <>
      {groups.failed ? (
        <InlineMessage tone="warning">
          <p>{t('paySettings.items.value.groupsFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={groups.reload}>
            {t('landing.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {groups.groups.length > 0 ? (
        <Field label={t('paySettings.items.value.scope')} hint={hint}>
          {(control) => (
            <Select {...control} disabled={disabled} className="max-md:h-11" value={scope} onChange={({ target }) => value.setScope(target.value)}>
              {[WHOLE_COMPANY, ...groups.groups.map(({ id }) => id)].map((id) => (
                <option key={id} value={id}>
                  {scopeText(id)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
    </>
  );
}

export function ItemValueFields({ item, value, groups, disabled }: { item: PayItem | null; value: ItemValue; groups: SettableGroups; /** While it is being saved. */ disabled: boolean }) {
  const { t } = usePayrollTranslation();
  const housing = item !== null && isHousing(item);
  const { now, scope, known } = value;
  const { way, parts } = now.choice;
  const forGroup = scope !== WHOLE_COMPANY;
  // Only what the server takes here; the way an item has now stays in the list, or it would look like another one.
  const offered = new Set<Way>([...(now.setting?.offered_calculations ?? (['FIXED_AMOUNT', 'FORMULA'] as const)), ...(way === 'FORMULA' || way === 'FIXED_AMOUNT' ? [way] : [])]);
  const ways: Way[] = [...(forGroup ? (['AS_COMPANY'] as const) : []), ...(['FIXED_AMOUNT', 'FORMULA'] as const).filter((one) => offered.has(one))];
  const stored = now.setting?.formula && isBeyondField(parts) ? now.setting.formula : null;
  const following = way === 'AS_COMPANY' ? now.setting : null;
  /** The button goes, and the empty field that stands there then has the focus. */
  function writeOwn() {
    value.choose({ parts: [] });
    requestAnimationFrame(() => document.querySelector<HTMLElement>('[data-formula] input')?.focus());
  }

  return (
    <SettingsCard id="allowance-value" title={t('paySettings.items.value.title')} about={t(housing ? 'paySettings.items.value.housing.about' : 'paySettings.items.value.about')}>
      {item ? <ScopeField value={value} groups={groups} disabled={disabled} hint={t('paySettings.items.value.scopeHint')} /> : null}
      {now.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : now.status === 'failed' && now.failure ? (
        <ApiFailureState failure={now.failure} onRetry={value.retry} headingLevel={3} />
      ) : (
        <>
          <Field label={t('paySettings.items.value.way')} required error={value.asked && way === '' ? t('paySettings.items.value.wayMissing') : undefined}>
            {(control) => (
              <Select {...control} disabled={disabled} className="max-md:h-11" value={way} onChange={({ target }) => value.choose({ way: target.value as Way })}>
                {way === '' ? (
                  <option value="" disabled>
                    {t('paySettings.items.value.choose')}
                  </option>
                ) : null}
                {ways.map((one) => (
                  <option key={one} value={one}>
                    {t(`paySettings.items.value.ways.${one as Exclude<Way, ''>}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {way === 'FIXED_AMOUNT' ? <p className="text-sm text-muted-foreground">{t(housing ? 'paySettings.items.value.housing.fixed' : 'paySettings.items.value.fixedAbout')}</p> : null}
          {following?.calculation === 'FIXED_AMOUNT' ? <p className="text-sm text-muted-foreground">{t(housing ? 'paySettings.items.value.housing.companyFixed' : 'paySettings.items.value.companyFixed')}</p> : null}
          {following?.formula ? (
            <>
              <StoredFormula title={t('paySettings.items.value.companyFormula')} formula={following.formula} />
              {known ? <FormulaNotes known={known} parts={following.formula.parts} /> : null}
            </>
          ) : null}
          {following && value.changedScopes.includes(WHOLE_COMPANY) ? <p className="text-sm text-muted-foreground">{t('paySettings.items.value.companySaved')}</p> : null}
          {way === 'FORMULA' && stored ? (
            <>
              <StoredFormula formula={stored} />
              {known ? <FormulaNotes known={known} parts={stored.parts} /> : null}
              <p className="text-sm text-muted-foreground">{t('paySettings.items.value.onlyShown')}</p>
              <Button type="button" size="sm" variant="outline" className="self-start max-md:h-11" disabled={disabled} onClick={writeOwn}>
                {t('paySettings.items.value.writeOwn')}
              </Button>
            </>
          ) : way === 'FORMULA' ? (
            value.wordsFailure ? (
              <ApiFailureState failure={value.wordsFailure} onRetry={value.reloadWords} headingLevel={3} />
            ) : !known ? (
              <LoadingState lines={2} />
            ) : (
              <>
                <FormulaField
                  key={scope}
                  label={t('formula.label')}
                  known={known}
                  value={parts}
                  problems={value.problems}
                  checking={value.unchecked ? t('formula.unchecked') : null}
                  shown={value.asked}
                  disabled={disabled}
                  onChange={(next) => value.choose({ parts: next })}
                />
                {housing ? null : <p className="text-sm text-muted-foreground">{t('paySettings.items.value.formulaAbout')}</p>}
              </>
            )
          ) : null}
          {housing && (way === 'FORMULA' || following?.calculation === 'FORMULA') ? (
            <InlineMessage>
              <p>{t('paySettings.items.value.housing.least')}</p>
              <p className="mt-1">{t('paySettings.items.value.housing.insurance')}</p>
            </InlineMessage>
          ) : null}
        </>
      )}
    </SettingsCard>
  );
}
