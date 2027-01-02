import { useEffect, useId, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { payrollApi } from '@/modules/payroll/payrollApi';
import { LeaveQuestion } from '@/modules/payroll/paySettings/items/LeaveQuestion';
import { useEosTranslation } from '../useEosTranslation';
import { ComingChip, GroupSelect, SaidLine, SwitchCard } from './SettingParts';
import { type GroupLeavePay, MIN_DAYS, type SettlementSettings, groupOf, sameCodes } from './settingsModel';
import { useGroupChoice } from './useGroupChoice';
import { useSettings } from './useSettings';

/** The leave tab of the settlement settings (T-0290 W3): its two conditions, and for each pay group what leave pay is counted on. */
export function LeaveSettlementTab() {
  const settings = useSettings();
  const { state } = settings;
  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={settings.reload} headingLevel={2} />;
  return <LeaveSettings settings={settings} data={state.data} />;
}

type Settings = ReturnType<typeof useSettings>;

function LeaveSettings({ settings, data }: { settings: Settings; data: SettlementSettings }) {
  const { t } = useEosTranslation();
  const choice = useGroupChoice('leave');
  const group = groupOf(data.groups, choice.asked);
  const disabled = !data.may_change || settings.saving;
  return (
    <>
      <LeaveQuestion guard={choice.question} text={t('settings.leave')} />
      <SwitchCard
        title={t('settings.leaveSheet.title')}
        about={t('settings.leaveSheet.about')}
        checked={data.leave_needs_sheet}
        coming={data.not_in_effect.includes('LEAVE_NEEDS_SHEET')}
        disabled={disabled}
        said={settings.saidAt('leave_needs_sheet')}
        onChange={(on) => settings.change({ leave_needs_sheet: on })}
      />
      <LeastDays settings={settings} data={data} disabled={disabled} />
      {data.may_change ? null : <InlineMessage>{t('settings.readOnly')}</InlineMessage>}
      <section aria-label={t('settings.leavePay.title')} className="flex flex-col gap-4 rounded-card border border-border bg-card p-4 md:p-6">
        {data.groups.length > 0 ? (
          <>
            <GroupSelect groups={data.groups} value={group?.pay_group_id ?? ''} disabled={settings.saving} onChange={choice.choose} />
            {group ? <LeavePay key={group.pay_group_id} group={group} settings={settings} coming={data.not_in_effect.includes('LEAVE_PAY_BASIS')} disabled={disabled} onDirty={choice.mark} /> : null}
          </>
        ) : (
          <EmptyState headingLevel={2} title={t('settings.noGroups')} />
        )}
      </section>
    </>
  );
}

/** From how many days of leave on leave pay can be asked for in advance. Turned on, nothing is saved before the days are chosen. */
function LeastDays({ settings, data, disabled }: { settings: Settings; data: SettlementSettings; disabled: boolean }) {
  const { t } = useEosTranslation();
  const id = useId();
  const [opened, setOpened] = useState(false);
  const days = data.advance_min_days;
  const coming = data.not_in_effect.includes('ADVANCE_MIN_DAYS');
  const on = days !== null || opened;
  return (
    <SwitchCard
      title={t('settings.least.title')}
      about={t('settings.least.about')}
      checked={on}
      coming={coming}
      disabled={disabled}
      said={settings.saidAt('advance_min_days')}
      onChange={(next) => {
        setOpened(next);
        if (!next && days !== null) settings.change({ advance_min_days: null });
      }}
    >
      {on && !coming ? (
        <div className="flex max-w-sm flex-col gap-1.5">
          <label htmlFor={id} className="text-sm font-medium">
            {t('settings.least.days')}
          </label>
          <Select id={id} className="max-md:h-11" disabled={disabled} value={days ?? ''} onChange={({ target }) => settings.change({ advance_min_days: Number(target.value) })}>
            {days === null ? <option value="">{t('settings.least.pick')}</option> : null}
            {MIN_DAYS.map((one) => (
              <option key={one} value={one}>
                {one}
              </option>
            ))}
          </Select>
          {days === null ? <p className="text-xs text-muted-foreground">{t('settings.least.notYet')}</p> : null}
        </div>
      ) : null}
    </SwitchCard>
  );
}

function LeavePay({ group, settings, coming, disabled, onDirty }: { group: GroupLeavePay; settings: Settings; coming: boolean; disabled: boolean; onDirty: (card: string, dirty: boolean) => void }) {
  const { t } = useEosTranslation();
  const pick = usePick();
  const id = useId();
  const saved = group.allowances.map(({ code }) => code);
  const [basis, setBasis] = useState(group.basis);
  const [codes, setCodes] = useState<readonly string[]>(saved);
  const off = disabled || coming;
  const changed = basis !== group.basis || (basis === 'BASIC_PLUS' && !sameCodes(codes, saved));
  const dirty = changed && basis === 'BASIC_PLUS';
  useEffect(() => {
    onDirty('leave_pay', dirty);
    return () => onDirty('leave_pay', false);
  }, [onDirty, dirty]);
  const names = (list: GroupLeavePay['left_out']) => list.map((one) => pick(one.name_ar, one.name_en ?? '')).join(t('service.and'));

  async function choose(next: GroupLeavePay['basis']) {
    setBasis(next);
    // The full wage says it all: it is saved at once, as every choice here. The other one needs its allowances.
    if (next !== 'FULL' || group.basis === 'FULL') return;
    const kind = await settings.changeLeavePay(group.pay_group_id, { basis: 'FULL', allowance_codes: [], expected_version: group.version });
    if (kind !== 'saved') setBasis(group.basis);
  }

  return (
    <fieldset disabled={off} className="flex flex-col gap-3 rounded-card border border-border p-4">
      <legend className="sr-only">{t('settings.leavePay.title')}</legend>
      <div>
        <h2 className="flex flex-wrap items-center gap-2 text-base font-semibold">
          {t('settings.leavePay.title')}
          {coming ? <ComingChip /> : null}
        </h2>
        <p className="text-sm text-muted-foreground">
          {t('settings.leavePay.about')} {coming ? t('settings.comingText') : null}
        </p>
      </div>
      {(['FULL', 'BASIC_PLUS'] as const).map((one) => (
        <label key={one} className="flex items-center gap-2 text-sm max-md:min-h-11">
          <input type="radio" name={`${id}-basis`} className="size-4 accent-primary" checked={basis === one} onChange={() => void choose(one)} />
          {t(`settings.leavePay.basis.${one}`)}
        </label>
      ))}
      {basis === 'BASIC_PLUS' ? (
        <>
          <Allowances group={group} codes={codes} onChange={setCodes} />
          <p className="text-sm text-muted-foreground">
            {t('settings.leavePay.law')} {codes.length === 0 ? t('settings.leavePay.least') : null}
          </p>
          <Button type="button" className="self-start max-md:h-11" disabled={off || !changed || codes.length === 0} onClick={() => void settings.changeLeavePay(group.pay_group_id, { basis: 'BASIC_PLUS', allowance_codes: [...codes], expected_version: group.version })}>
            {t(settings.saving ? 'settings.saving' : 'settings.save')}
          </Button>
        </>
      ) : null}
      {!coming && group.basis === 'BASIC_PLUS' && !changed && group.below_full_wage ? <InlineMessage tone="warning">{t('settings.leavePay.below', { names: names(group.left_out.filter(({ held }) => held)) })}</InlineMessage> : null}
      <SaidLine said={settings.saidAt(`leave_pay:${group.pay_group_id}`)} />
    </fieldset>
  );
}

/** The allowances to choose from: those of the company that are on, and those already chosen. */
function Allowances({ group, codes, onChange }: { group: GroupLeavePay; codes: readonly string[]; onChange: (codes: readonly string[]) => void }) {
  const { t } = useEosTranslation();
  const pick = usePick();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => payrollApi.payItems(client, 'ALLOWANCE'), [client]);
  const own = [...group.allowances, ...group.left_out];
  if (state.status === 'loading') return <LoadingState lines={3} />;
  // Without the right to payroll the names are those this group shows; a group on the full wage shows none.
  if (state.status === 'failed' && (state.failure.kind !== 'denied' || own.length === 0)) {
    return state.failure.kind === 'denied' ? <InlineMessage tone="warning">{t('settings.leavePay.noList')}</InlineMessage> : <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  }
  const on = state.status === 'ready' ? state.data.items.filter(({ code, stopped_at }) => code !== 'BASIC' && stopped_at === null) : [];
  const known = new Map([...own, ...on].map((one) => [one.code, one]));
  return (
    <fieldset className="flex flex-col gap-1 ps-6">
      <legend className="mb-1 text-sm font-medium">{t('settings.leavePay.allowances')}</legend>
      {[...known.values()].map((one) => (
        <label key={one.code} className="flex items-center gap-2 text-sm max-md:min-h-11">
          <input type="checkbox" className="size-4 accent-primary" checked={codes.includes(one.code)} onChange={({ target }) => onChange(target.checked ? [...codes, one.code] : codes.filter((code) => code !== one.code))} />
          {pick(one.name_ar, one.name_en ?? '')}
        </label>
      ))}
    </fieldset>
  );
}
