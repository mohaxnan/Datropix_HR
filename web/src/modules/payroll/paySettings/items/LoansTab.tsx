import { HistoryIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { ApiFailureState, DeniedState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { cn } from '@/lib/utils';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { loansApi } from '@/modules/loans/loansApi';
import type { LoanPolicyEntityList } from '@/modules/loans/loanTypes';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { formatSettingValue } from '@/modules/settings/SettingControl';
import { SettingsHistory } from '@/modules/settings/SettingsHistory';
import { CHOICES, errorsByKey, i18nKeyOf, type SettingView } from '@/modules/settings/settingsModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { FactStrips, SettingsCard } from '../SettingsHead';
import { saveSettings, useCompanySettings } from './companySettings';
import { EntityLoanTypes } from './EntityLoanTypes';
import { EntityPolicyForm } from './EntityPolicyForm';
import { entityHistory, scopesOf } from './entityPolicy';
import { useItemName } from './itemName';
import { LeaveQuestion } from './LeaveQuestion';
import { LoanTypes } from './LoanTypes';
import { NEW_ITEM } from './itemPaths';
import { LoanPlaces, useAskedType } from './loanPage';
import { ADVANCE_KEY, checkPolicy, LOAN_FIELDS, REACHES_RUNNING, type LoanDrafts, type LoanField, type LoanKey, savedText } from './loanPolicy';

/** The rules that stand over the table; the others have a card of their own. */
const MAIN: readonly LoanKey[] = ['loans.max_wage_multiple', 'loans.wage_basis', 'loans.one_active'];
const HISTORY_KEYS = [...LOAN_FIELDS.map(({ key }) => key as string), ADVANCE_KEY];

/** The loans tab, or in its place the page of one type of loan. `head` goes with the tab. */
export function LoansTab({ head }: { head: ReactNode }) {
  const [page, setPage] = useState<HTMLElement | null>(null);
  const [action, setAction] = useState<HTMLElement | null>(null);
  const [open, onPage] = useState(false);
  const places = useMemo(() => ({ page, action, onAction: setAction, onPage }), [page, action]);
  return (
    <LoanPlaces value={places}>
      <div ref={setPage} className="flex flex-col empty:hidden" />
      <div hidden={open}>
        {head}
        <Loans />
      </div>
    </LoanPlaces>
  );
}

/** The rules for new loan requests, and the types of loan there are. */
function Loans() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const scopes = useApiLoad(() => loansApi.policyEntities(client), [client]);
  const company = useCompanySettings();
  const { setData: setEntities } = scopes;
  const refresh = useCallback(async () => {
    const now = await callApi(() => loansApi.policyEntities(client));
    if (now.ok) setEntities(now.data);
  }, [client, setEntities]);
  if (scopes.state.status === 'loading' || company.state.status === 'loading') return <LoadingState lines={6} />;
  if (scopes.state.status === 'failed') {
    const { failure } = scopes.state;
    return failure.kind === 'denied' ? <DeniedState description={t('paySettings.loans.denied')} /> : <ApiFailureState failure={failure} onRetry={scopes.reload} />;
  }
  const entities = scopes.state.data;
  // Who looks after some legal entities only does not read the values of the company.
  if (!entities.reads_company) return <Rules entities={entities} settings={[]} onSettings={() => undefined} onEntity={refresh} />;
  if (company.state.status === 'failed') return <ApiFailureState failure={company.state.failure} onRetry={company.reload} />;
  const data = company.state.data;
  // The server lists only what this reader may read.
  if (!data.settings.some(({ group }) => group === 'LOANS')) return <DeniedState description={t('paySettings.loans.denied')} />;
  return <Rules entities={entities} settings={data.settings} onSettings={(fresh) => company.setData({ ...data, settings: fresh })} onEntity={refresh} />;
}

/** Both forms; what is typed and not saved is not lost without a question (another tab, a link, Back, a reload). */
function Rules({ entities, settings, onSettings, onEntity }: PartProps & EntityProps) {
  const { t } = usePayrollTranslation();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const [typed, setTyped] = useState({ policy: false, limits: false });
  // Leaving may end on this tab again (a result of the search): the forms start anew.
  const [round, setRound] = useState(0);
  const guard = useLeaveGuard(typed.policy || typed.limits, '/admin/settings');
  const setPolicyTyped = useCallback((policy: boolean) => setTyped((now) => ({ ...now, policy })), []);
  const setLimitsTyped = useCallback((limits: boolean) => setTyped((now) => ({ ...now, limits })), []);
  return (
    <div key={round} className="flex flex-col gap-6">
      <LoansCard key={focusKey} entities={entities} onEntity={onEntity} settings={settings} onSettings={onSettings} typed={typed.policy} onTyped={setPolicyTyped} />
      {settings.length > 0 ? (
      <SettingsCard id="pay-loan-limits" title={t('paySettings.loans.limits')} about={`${entities.items.length > 1 ? `${t('paySettings.loans.entity.limitsAbout')} ` : ''}${t('paySettings.loans.policyAbout')}`}>
        <PolicyForm fields={LOAN_FIELDS.filter((field) => !MAIN.includes(field.key))} settings={settings} onSettings={onSettings} onTyped={setLimitsTyped} />
      </SettingsCard>
      ) : null}
      <LeaveQuestion guard={guard} text={t('paySettings.loans.leave.text')} onLeave={() => setRound((now) => now + 1)} />
    </div>
  );
}

interface PartProps {
  settings: SettingView[];
  onSettings: (settings: SettingView[]) => void;
}

interface EntityProps {
  /** The legal entities this reader may see the loan rules of. */
  entities: LoanPolicyEntityList;
  /** What one of them states has changed. */
  onEntity: () => void;
}

interface Typed {
  /** Something is typed here that is not saved. */
  onTyped: (typed: boolean) => void;
  /** A save is under way. */
  onBusy?: (busy: boolean) => void;
}

/** Some of the rules, with a save of their own. */
function PolicyForm({ fields: asked, settings, onSettings, onTyped, onBusy }: PartProps & Typed & { fields: readonly LoanField[] }) {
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

  const fields = asked.filter(({ key }) => settings.some((setting) => setting.key === key));
  const settingOf = (key: string) => settings.find((setting) => setting.key === key);
  const mayChange = fields.every(({ key }) => settingOf(key)?.can_change);
  const { changes, errors } = checkPolicy(settings, drafts);
  const refused = failure ? errorsByKey(failure.details, changes) : {};
  const dirty = changes.length > 0 || Object.keys(errors).length > 0;
  const label = (key: string) => ta(`settings.key.${i18nKeyOf(key)}.label`);

  useEffect(() => {
    onTyped(dirty);
    return () => onTyped(false);
  }, [dirty, onTyped]);

  useEffect(() => {
    onBusy?.(saving);
    return () => onBusy?.(false);
  }, [saving, onBusy]);

  // From the search of the settings: to the field that was looked for.
  useEffect(() => {
    const box = focusKey ? form.current?.querySelector<HTMLElement>(`[data-setting="${CSS.escape(focusKey)}"]`) : null;
    if (!box) return;
    box.scrollIntoView?.({ block: 'center' });
    box.querySelector<HTMLElement>('input, select')?.focus({ preventScroll: true });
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
      setNotice({ tone: 'success', text: savedNotice() });
    } else if (outcome.kind === 'stale') {
      const theirs = new Set(outcome.changed.map(({ key }) => key));
      setDrafts((now) => Object.fromEntries(Object.entries(now).filter(([key]) => !theirs.has(key))));
      setNotice({ tone: 'warning', text: t('paySettings.items.save.stale', { names: outcome.changed.map(({ key }) => label(key)).join(t('paySettings.people.separator')) }) });
    } else {
      setNotice({ tone: 'warning', text: t(outcome.settings ? 'paySettings.items.save.notSaved' : 'paySettings.items.save.unknown') });
    }
  }

  /** What was saved, and whom each of it reaches. */
  function savedNotice(): string {
    const reaching = changes.filter(({ key }) => REACHES_RUNNING.includes(key as LoanKey));
    if (reaching.length === 0) return t('paySettings.loans.saved');
    return [
      t('paySettings.loans.savedPolicy'),
      ...reaching.map(({ key }) => t(`paySettings.loans.savedReach.${i18nKeyOf(key)}`)),
      ...(reaching.length < changes.length ? [t('paySettings.loans.savedRest')] : []),
    ].join(' ');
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
    const limits = field.kind === 'choice' ? {} : field.kind === 'money' ? { min: formatSettingValue(ta, key, field.min), max: formatSettingValue(ta, key, field.max) } : { min: field.min, max: field.max };
    const error = problem
      ? t(`paySettings.loans.${problem}`, limits)
      : refused[key]
        ? ta(`settings.error.${refused[key]}`, { defaultValue: ta('settings.error.generic') })
        : undefined;
    const options =
      field.kind === 'select'
        ? Array.from({ length: field.max - field.min + 1 }, (_, index) => field.min + index)
        : field.kind === 'choice'
          ? (CHOICES[key]?.values ?? [])
          : null;
    // The number and the wage it counts stand side by side: the help of the second says what both mean, for the wage chosen now.
    const hint =
      field.kind === 'select' ? undefined : field.kind === 'choice' ? t(`paySettings.loans.wageAbout.${String(shown)}`) : ta(`settings.key.${i18nKeyOf(key)}.desc`);
    return (
      <div key={key} data-setting={key}>
        <Field label={field.kind === 'choice' ? t('paySettings.loans.wageBasis') : label(key)} hint={hint} error={error}>
          {(props) =>
            options ? (
              <Select {...props} name={key} value={String(shown)} disabled={saving} onChange={(event) => type(key, event.target.value)}>
                {options.map((value) => (
                  <option key={value} value={value}>
                    {formatSettingValue(ta, key, value)}
                  </option>
                ))}
              </Select>
            ) : (
              <Input {...props} name={key} inputMode={field.kind === 'money' ? 'decimal' : 'numeric'} value={String(shown)} disabled={saving} onChange={(event) => type(key, event.target.value)} />
            )
          }
        </Field>
      </div>
    );
  }

  if (!mayChange) {
    return (
      <>
        <p className="text-sm text-muted-foreground">{t('paySettings.loans.readOnly')}</p>
        <FactStrips facts={fields.map(({ key }) => ({ label: label(key), value: formatSettingValue(ta, key, settingOf(key)?.value) }))} />
      </>
    );
  }
  const boxes = fields.filter(({ kind }) => kind !== 'flag');
  /** The general policy: two values and one box, in one line where there is room. */
  const inLine = boxes.length === 2 && fields.length === 3;
  const flags = fields.filter(({ kind }) => kind === 'flag').map(control);
  return (
    <form ref={form} noValidate onSubmit={(event) => void save(event)} className="flex flex-col gap-4">
      <div className={cn('grid gap-x-6 gap-y-4 md:grid-cols-2', inLine && 'xl:grid-cols-3')}>
        {boxes.map(control)}
        <div className={cn('flex flex-col gap-1', inLine ? 'max-xl:md:col-span-2 xl:pt-8' : 'md:col-span-2')}>{flags}</div>
      </div>
      <div role="status" aria-live="polite" className="empty:hidden">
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
  );
}

/** The general policy over the types of loan: of the company, or of the legal entity that is chosen. */
function LoansCard({ entities, onEntity, settings, onSettings, typed, onTyped }: PartProps & EntityProps & Typed & { typed: boolean }) {
  const { t } = usePayrollTranslation();
  const { t: ta } = useAdminTranslation();
  const nameOf = useItemName();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const [history, setHistory] = useState(false);
  // As the page opened: saving does not take the choice away. The search of the settings looks for a value of the company.
  // The names of a type are the company's too.
  const asked = useAskedType();
  const { onAction } = useContext(LoanPlaces);
  const [scopes] = useState(() => scopesOf(entities, (focusKey !== null && HISTORY_KEYS.includes(focusKey)) || (asked !== null && asked !== NEW_ITEM)));
  const [chosen, setChosen] = useState(scopes.first);
  /** Where he wants to go while something is not saved; undefined = nowhere. */
  const [wanted, setWanted] = useState<string | null>();
  const [busy, setBusy] = useState(false);
  const entity = scopes.entities.find(({ id }) => id === chosen);
  // Of all he can see, also those he may not change.
  const withOwn = entities.items.filter(({ edited }) => edited).map(nameOf);
  // The only one there is can have a setting of its own too.
  const perEntity = entities.items.length > 1 || withOwn.length > 0;
  const choices = scopes.entities.length + (scopes.company ? 1 : 0);
  function choose(next: string | null) {
    setChosen(next);
    // It names who has a setting of his own: somebody else may have changed that since the page opened.
    if (next === null) onEntity();
  }
  return (
    <SettingsCard
      id="pay-loan-kinds"
      title={t('paySettings.items.tab.loans')}
      about={t('paySettings.loans.kindsAbout')}
      action={
        <div className="flex flex-wrap items-center gap-3">
          <Button type="button" variant="outline" className="max-md:h-11" onClick={() => setHistory(true)}>
            <HistoryIcon aria-hidden="true" />
            {ta('settings.history')}
          </Button>
          <span ref={onAction} className="empty:hidden" />
        </div>
      }
    >
      {scopes.entities.length > 0 && choices > 1 ? (
        <Field label={t('paySettings.loans.entity.pick')} className="max-w-md">
          {(props) => (
            <Select
              {...props}
              name="legal_entity"
              value={chosen ?? ''}
              disabled={busy}
              onChange={({ target }) => {
                const next = target.value || null;
                if (typed) setWanted(next);
                else choose(next);
              }}
            >
              {scopes.entities.map((one) => (
                <option key={one.id} value={one.id}>
                  {nameOf(one)}
                </option>
              ))}
              {scopes.company ? <option value="">{t('paySettings.loans.entity.company')}</option> : null}
            </Select>
          )}
        </Field>
      ) : null}
      <section aria-labelledby="pay-loan-policy" className="flex flex-col gap-3 rounded-input bg-muted p-4">
        <h3 id="pay-loan-policy" className="text-sm font-semibold">
          {t('paySettings.loans.policy')}
        </h3>
        {entity ? (
          <EntityPolicyForm key={entity.id} entity={entity} onTyped={onTyped} onBusy={setBusy} onSaved={onEntity} />
        ) : (
          <>
            {scopes.entities.length > 0 ? (
              <InlineMessage>{withOwn.length > 0 ? t('paySettings.loans.entity.companySome', { names: withOwn.join(t('paySettings.people.separator')) }) : t('paySettings.loans.entity.companyAll')}</InlineMessage>
            ) : null}
            <PolicyForm fields={LOAN_FIELDS.filter(({ key }) => MAIN.includes(key))} settings={settings} onSettings={onSettings} onTyped={onTyped} onBusy={setBusy} />
          </>
        )}
      </section>
      {entity ? (
        <EntityLoanTypes key={`types ${entity.id}`} entity={entity} mayAdd={settings.some(({ group, can_change }) => group === 'LOANS' && can_change)} onSaved={onEntity} />
      ) : (
        <LoanTypes settings={settings} onSettings={onSettings} perEntity={perEntity} />
      )}
      {entity ? (
        <SettingsHistory key={`history ${entity.id}`} open={history} onOpenChange={setHistory} keys={MAIN} source={entityHistory(entity.id, t('paySettings.loans.entity.unset'))} />
      ) : (
        <SettingsHistory open={history} onOpenChange={setHistory} keys={HISTORY_KEYS} />
      )}
      <LeaveQuestion
        guard={{
          asking: wanted !== undefined,
          stay: () => setWanted(undefined),
          leave: () => {
            choose(wanted ?? null);
            setWanted(undefined);
          },
        }}
        text={t('paySettings.loans.entity.leave')}
        go={t('paySettings.loans.entity.leaveGo')}
      />
    </SettingsCard>
  );
}
