import { HistoryIcon } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { ApiFailureState, DeniedState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { formatSettingValue } from '@/modules/settings/SettingControl';
import { SettingsHistory } from '@/modules/settings/SettingsHistory';
import { errorsByKey, i18nKeyOf, type SettingView } from '@/modules/settings/settingsModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { FactStrips, SettingsCard } from '../SettingsHead';
import { saveSettings, useCompanySettings } from './companySettings';
import { ItemsTable, RowSwitch } from './itemsUi';
import { loanNames } from './lineNames';
import { ADVANCE_KEY, checkPolicy, LOAN_FIELDS, type LoanDrafts, type LoanField, savedText } from './loanPolicy';
import { SettingSwitchDialog } from './SettingSwitchDialog';

const HISTORY_KEYS = [...LOAN_FIELDS.map(({ key }) => key as string), ADVANCE_KEY];

/** The rules for new loan requests, and the kinds of loans there are. */
export function LoansTab() {
  const { t } = usePayrollTranslation();
  const { state, reload, setData } = useCompanySettings();
  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  const { settings } = state.data;
  // The server lists only what this reader may read.
  if (!settings.some(({ group }) => group === 'LOANS')) return <DeniedState description={t('paySettings.loans.denied')} />;
  const setSettings = (fresh: SettingView[]) => setData({ ...state.data, settings: fresh });
  return (
    <div className="flex flex-col gap-6">
      <LoanPolicy settings={settings} onSettings={setSettings} />
      <LoanKinds settings={settings} onSettings={setSettings} />
    </div>
  );
}

interface PartProps {
  settings: SettingView[];
  onSettings: (settings: SettingView[]) => void;
}

function LoanPolicy({ settings, onSettings }: PartProps) {
  const { t } = usePayrollTranslation();
  const { t: ta } = useAdminTranslation();
  const client = useApiClient();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const form = useRef<HTMLFormElement>(null);
  const [drafts, setDrafts] = useState<LoanDrafts>({});
  const [checked, setChecked] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<{ tone: 'success' | 'warning'; text: string } | null>(null);
  const [history, setHistory] = useState(false);

  const fields = LOAN_FIELDS.filter(({ key }) => settings.some((setting) => setting.key === key));
  const settingOf = (key: string) => settings.find((setting) => setting.key === key);
  const mayChange = fields.every(({ key }) => settingOf(key)?.can_change);
  const { changes, errors } = checkPolicy(settings, drafts);
  const refused = failure ? errorsByKey(failure.details, changes) : {};
  const dirty = changes.length > 0 || Object.keys(errors).length > 0;
  const label = (key: string) => ta(`settings.key.${i18nKeyOf(key)}.label`);

  // From the search of the settings: to the field that was looked for.
  useEffect(() => {
    const box = focusKey ? document.querySelector<HTMLElement>(`[data-setting="${CSS.escape(focusKey)}"]`) : null;
    if (!box) return;
    box.scrollIntoView?.({ block: 'center' });
    (box.matches('button') ? box : (box.querySelector<HTMLElement>('input, select') ?? box)).focus({ preventScroll: true });
  }, [focusKey]);

  function type(key: LoanField['key'], value: string | boolean) {
    setNotice(null);
    setFailure(null);
    setDrafts((now) => ({ ...now, [key]: value }));
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    if (saving || !dirty) return;
    setChecked(true);
    setNotice(null);
    setFailure(null);
    if (Object.keys(errors).length > 0) {
      requestAnimationFrame(() => form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    setSaving(true);
    const outcome = await saveSettings(client, settings, changes);
    setSaving(false);
    if (outcome.kind === 'failed') {
      setFailure(outcome.failure);
      return;
    }
    if (outcome.settings) onSettings(outcome.settings);
    if (outcome.kind === 'saved') {
      setDrafts({});
      setChecked(false);
      setNotice({ tone: 'success', text: t('paySettings.loans.saved') });
    } else if (outcome.kind === 'stale') {
      const theirs = new Set(outcome.changed.map(({ key }) => key));
      setDrafts((now) => Object.fromEntries(Object.entries(now).filter(([key]) => !theirs.has(key))));
      setNotice({ tone: 'warning', text: t('paySettings.items.save.stale', { names: outcome.changed.map(({ key }) => label(key)).join(t('paySettings.people.separator')) }) });
    } else {
      setNotice({ tone: 'warning', text: t(outcome.settings ? 'paySettings.items.save.notSaved' : 'paySettings.items.save.unknown') });
    }
  }

  function control(field: LoanField) {
    const { key } = field;
    const shown = drafts[key] ?? savedText(field, settingOf(key)?.value);
    if (field.kind === 'flag') {
      // Asked the other way round than it is kept: "several at a time" is easier to say yes to than "only one".
      const several = key === 'loans.one_active';
      return (
        <div key={key} data-setting={key}>
          <CheckboxField
            name={key}
            label={several ? t('paySettings.loans.several') : label(key)}
            checked={several ? shown !== true : shown === true}
            disabled={saving}
            onChange={(on) => type(key, several ? !on : on)}
          />
        </div>
      );
    }
    const problem = checked ? errors[key] : undefined;
    const limits = field.kind === 'money' ? { min: formatSettingValue(ta, key, field.min), max: formatSettingValue(ta, key, field.max) } : { min: field.min, max: field.max };
    const error = problem
      ? t(`paySettings.loans.${problem}`, limits)
      : refused[key]
        ? ta(`settings.error.${refused[key]}`, { defaultValue: ta('settings.error.generic') })
        : undefined;
    return (
      <div key={key} data-setting={key}>
        <Field label={label(key)} hint={ta(`settings.key.${i18nKeyOf(key)}.desc`)} error={error}>
          {(props) =>
            field.kind === 'select' ? (
              <Select {...props} name={key} value={String(shown)} disabled={saving} onChange={(event) => type(key, event.target.value)}>
                {Array.from({ length: field.max - field.min + 1 }, (_, index) => field.min + index).map((value) => (
                  <option key={value} value={value}>
                    {formatSettingValue(ta, key, value)}
                  </option>
                ))}
              </Select>
            ) : (
              <Input {...props} name={key} inputMode={field.kind === 'money' ? 'decimal' : 'numeric'} dir="ltr" className="text-start" value={String(shown)} disabled={saving} onChange={(event) => type(key, event.target.value)} />
            )
          }
        </Field>
      </div>
    );
  }

  return (
    <SettingsCard
      id="pay-loan-policy"
      title={t('paySettings.loans.policy')}
      about={t('paySettings.loans.policyAbout')}
      action={
        <Button type="button" variant="outline" className="max-md:h-11" onClick={() => setHistory(true)}>
          <HistoryIcon aria-hidden="true" />
          {ta('settings.history')}
        </Button>
      }
    >
      {mayChange ? (
        <form ref={form} noValidate onSubmit={(event) => void save(event)} className="flex flex-col gap-5">
          <div className="grid gap-x-6 gap-y-4 md:grid-cols-2">{fields.filter(({ kind }) => kind !== 'flag').map(control)}</div>
          <div className="flex flex-col gap-1">{fields.filter(({ kind }) => kind === 'flag').map(control)}</div>
          <div role="status" aria-live="polite">
            {notice ? <InlineMessage tone={notice.tone}>{notice.text}</InlineMessage> : null}
          </div>
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          <div className="flex flex-wrap items-center gap-3">
            <Button type="submit" className="max-md:h-11" disabled={!dirty || saving}>
              {saving ? ta('common.saving') : t('paySettings.loans.save')}
            </Button>
            {dirty && !saving ? (
              <Button
                type="button"
                variant="outline"
                className="max-md:h-11"
                onClick={() => {
                  setDrafts({});
                  setChecked(false);
                  setFailure(null);
                  setNotice(null);
                }}
              >
                {t('paySettings.cancel')}
              </Button>
            ) : null}
          </div>
        </form>
      ) : (
        <>
          <p className="text-sm text-muted-foreground">{t('paySettings.loans.readOnly')}</p>
          <FactStrips facts={fields.map(({ key }) => ({ label: label(key), value: formatSettingValue(ta, key, settingOf(key)?.value) }))} />
        </>
      )}
      <SettingsHistory open={history} onOpenChange={setHistory} keys={HISTORY_KEYS} />
    </SettingsCard>
  );
}

/** The two kinds there are. The salary advance can be turned off; a loan cannot. */
function LoanKinds({ settings, onSettings }: PartProps) {
  const { t } = usePayrollTranslation();
  const [asking, setAsking] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const advance = settings.find(({ key }) => key === ADVANCE_KEY);
  const on = advance?.value === true;
  const name = t('paySettings.loans.kind.ADVANCE');
  return (
    <SettingsCard id="pay-loan-kinds" title={t('paySettings.items.tab.loans')} about={t('paySettings.loans.kindsAbout')}>
      <div role="status" aria-live="polite">
        {done ? <InlineMessage tone="success">{done}</InlineMessage> : null}
      </div>
      <ItemsTable
        label={t('paySettings.items.tab.loans')}
        rows={[
          { key: 'LOAN', ...loanNames('LOAN'), state: 'on', about: t('paySettings.loans.what.LOAN') },
          {
            key: 'ADVANCE',
            ...loanNames('ADVANCE'),
            state: advance ? (on ? 'on' : 'off') : 'unknown',
            about: t('paySettings.loans.what.ADVANCE'),
            actions: advance?.can_change ? (
              <RowSwitch
                on={on}
                settingKey={ADVANCE_KEY}
                label={t('paySettings.items.use', { name })}
                onPress={() => {
                  setDone(null);
                  setAsking(true);
                }}
              />
            ) : undefined,
          },
        ]}
      />
      {asking ? (
        <SettingSwitchDialog
          title={t(on ? 'paySettings.items.turn.off' : 'paySettings.items.turn.on', { name })}
          effects={[t(on ? 'paySettings.loans.turnOff' : 'paySettings.loans.turnOn'), t('paySettings.loans.keeps')]}
          submitLabel={t(on ? 'paySettings.items.turn.offAction' : 'paySettings.items.turn.onAction')}
          change={{ key: ADVANCE_KEY, value: !on }}
          seen={settings}
          onClose={() => setAsking(false)}
          onFresh={onSettings}
          onSaved={(fresh) => {
            onSettings(fresh);
            setAsking(false);
            setDone(t(on ? 'paySettings.items.turn.offDone' : 'paySettings.items.turn.onDone', { name }));
          }}
        />
      ) : null}
    </SettingsCard>
  );
}
