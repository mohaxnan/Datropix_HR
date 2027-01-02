import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { LeaveQuestion } from '@/modules/payroll/paySettings/items/LeaveQuestion';
import { eosApi } from '../eosApi';
import { useEosTranslation } from '../useEosTranslation';
import { FormulaCard } from './FormulaCard';
import { GroupSelect, SwitchCard } from './SettingParts';
import { groupOf } from './settingsModel';
import { useGroupChoice } from './useGroupChoice';
import { useSettings } from './useSettings';

/**
 * The end-of-service tab of the settlement settings (T-0290 W2): whether the attendance of the last days is a condition, and for each
 * pay group the formulas of the award, of the leave balance and of the Art. 77 compensation.
 */
export function FinalSettlementTab() {
  const { t } = useEosTranslation();
  const settings = useSettings();
  const { state } = settings;
  return (
    <>
      {state.status === 'loading' ? <LoadingState lines={2} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={settings.reload} headingLevel={2} /> : null}
      {state.status === 'ready' ? (
        <SwitchCard
          title={t('settings.finalSheet.title')}
          about={t('settings.finalSheet.about')}
          checked={state.data.final_needs_sheet}
          coming={state.data.not_in_effect.includes('FINAL_NEEDS_SHEET')}
          disabled={!state.data.may_change || settings.saving}
          said={settings.saidAt('final_needs_sheet')}
          onChange={(on) => settings.change({ final_needs_sheet: on })}
        />
      ) : null}
      <Formulas />
    </>
  );
}

function Formulas() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => eosApi.formulas(client), [client]);
  const choice = useGroupChoice('eos');
  const [saving, setSaving] = useState(false);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  const { formulas, groups, in_effect, may_change } = state.data;
  const group = groupOf(groups, choice.asked);
  if (groups.length === 0) return <EmptyState headingLevel={2} title={t('settings.noGroups')} />;
  return (
    <section aria-label={t('settings.formula.section')} className="flex flex-col gap-4 rounded-card border border-border bg-card p-4 md:p-6">
      <LeaveQuestion guard={choice.question} text={t('settings.leave')} />
      <GroupSelect groups={groups} value={group?.pay_group_id ?? ''} disabled={saving} onChange={choice.choose} />
      {group ? (
        <>
          <InlineMessage>
            <p>{t('settings.formula.least')}</p>
            <p className="mt-1">{t('settings.formula.when')}</p>
          </InlineMessage>
          {in_effect ? null : <InlineMessage tone="warning">{t('settings.formula.notInEffect')}</InlineMessage>}
          {may_change ? null : <InlineMessage>{t('settings.readOnly')}</InlineMessage>}
          {formulas.map((base) => (
            <FormulaCard
              key={`${group.pay_group_id}-${base.formula}`}
              base={base}
              group={group}
              mayChange={may_change}
              disabled={saving}
              onSaving={setSaving}
              onDirty={choice.mark}
              onNow={setData}
              onGroup={(now) => setData({ ...state.data, groups: groups.map((one) => (one.pay_group_id === now.pay_group_id ? now : one)) })}
            />
          ))}
        </>
      ) : null}
    </section>
  );
}
