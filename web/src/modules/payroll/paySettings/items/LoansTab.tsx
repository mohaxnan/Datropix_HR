import { HistoryIcon } from 'lucide-react';
import { type ReactNode, type RefObject, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { ApiFailureState, DeniedState, LoadingSpinner, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { InfoMark } from '@/components/ui/info-mark';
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
import { CHOICES, errorsByKey, i18nKeyOf, type SettingChange, type SettingView } from '@/modules/settings/settingsModel';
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
import { ADVANCE_KEY, AMOUNTS, checkPolicy, isNumber, LOAN_FIELDS, REACHES_RUNNING, type LoanDrafts, type LoanField, type LoanKey, savedText, wageOption } from './loanPolicy';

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
  if (scopes.state.status === 'loading' || company.state.status === 'loading') return <LoadingSpinner />;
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

/** Both parts; what is typed and could not be saved is not lost without a question (another tab, a link, Back, a reload). */
function Rules({ entities, settings, onSettings, onEntity }: PartProps & EntityProps) {
  const { t } = usePayrollTranslation();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const [typed, setTyped] = useState(false);
  const line = useRef<Promise<void>>(Promise.resolve());
  // Leaving may end on this tab again (a result of the search): the forms start anew.
  const [round, setRound] = useState(0);
  const guard = useLeaveGuard(typed, '/admin/settings');
  return (
    <div key={round} className="flex flex-col gap-6">
      <LoansCard key={focusKey} entities={entities} onEntity={onEntity} settings={settings} onSettings={onSettings} line={line} />
      {settings.length > 0 ? (
      <SettingsCard id="pay-loan-limits" title={t('paySettings.loans.limits')} mark={
          <InfoMark label={t('paySettings.items.more.info', { name: t('paySettings.loans.limits') })}>
            {entities.items.length > 1 ? <p>{t('paySettings.loans.entity.limitsAbout')}</p> : null}
            <p>{t('paySettings.loans.policyAbout')}</p>
          </InfoMark>
        }
      >
        <PolicyForm fields={LOAN_FIELDS.filter((field) => !MAIN.includes(field.key))} settings={settings} onSettings={onSettings} line={line} onTyped={setTyped} />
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

/** The saves of the company's rules, one after the other: each starts from the answer of the one before it. */
type SaveLine = RefObject<Promise<void>>;

/** `all` but for what still stands in it as it was `sent`. */
const without = (all: LoanDrafts, sent: LoanDrafts): LoanDrafts => Object.fromEntries(Object.entries(all).filter(([key, value]) => sent[key as LoanKey] !== value));

/** Some of the rules. Each is saved as soon as it is chosen; a number when the reader leaves its field or presses Enter. */
function PolicyForm({ fields: asked, settings, onSettings, line, onTyped, onBusy }: PartProps & { fields: readonly LoanField[]; line: SaveLine; /** Something is typed here that is not saved. */ onTyped?: (typed: boolean) => void; /** A save is under way. */ onBusy?: (busy: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const { t: ta } = useAdminTranslation();
  const client = useApiClient();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const form = useRef<HTMLFormElement>(null);
  const [drafts, setDrafts] = useState<LoanDrafts>({});
  /** What is on its way, as it was typed. */
  const [sending, setSending] = useState<LoanDrafts>({});
  /** Numbers that were left: what is wrong with them is said. */
  const [left, setLeft] = useState<readonly LoanKey[]>([]);
  const [refusal, setRefusal] = useState<{ failure: ApiFailure; changes: SettingChange[] } | null>(null);
  const [notice, setNotice] = useState<{ tone: 'success' | 'warning'; text: string } | null>(null);
  // A save that waited its turn starts from what is so then, not from what was drawn when it was asked for.
  const now = useRef<{ settings: SettingView[]; drafts: LoanDrafts; sending: LoanDrafts }>({ settings, drafts: {}, sending: {} });
  useEffect(() => {
    now.current.settings = settings;
  }, [settings]);

  const fields = asked.filter(({ key }) => settings.some((setting) => setting.key === key));
  const settingOf = (key: string) => settings.find((setting) => setting.key === key);
  const mayChange = fields.every(({ key }) => settingOf(key)?.can_change);
  const { changes, errors } = checkPolicy(settings, drafts);
  const refused = refusal ? errorsByKey(refusal.failure.details, refusal.changes) : {};
  const saving = Object.keys(sending).length > 0;
  const typed = Object.keys(errors).length > 0 || changes.some(({ key }) => sending[key as LoanKey] === undefined);
  const label = (key: string) => ta(`settings.key.${i18nKeyOf(key)}.label`);

  useEffect(() => {
    onTyped?.(typed);
    return () => onTyped?.(false);
  }, [typed, onTyped]);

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

  function put(next: LoanDrafts) {
    now.current.drafts = next;
    setDrafts(next);
  }

  function underWay(next: LoanDrafts) {
    now.current.sending = next;
    setSending(next);
  }

  function type(key: LoanKey, value: string | boolean) {
    setNotice(null);
    setRefusal(null);
    setLeft((before) => before.filter((one) => one !== key));
    put({ ...now.current.drafts, [key]: value });
  }

  /** Back to the saved value, unless something else was typed since. */
  const drop = (sent: LoanDrafts) => put(without(now.current.drafts, sent));

  /** The field is done: what stands in it is saved, if it is a value and another one than before. */
  function commit(key: LoanKey) {
    const draft = now.current.drafts[key];
    if (draft === undefined || draft === now.current.sending[key]) return;
    // The smallest and the largest amount are right or wrong together, so they are saved together.
    const both = AMOUNTS.includes(key) ? AMOUNTS : [key];
    const { errors: wrong } = checkPolicy(now.current.settings, now.current.drafts);
    if (both.some((one) => wrong[one])) {
      setLeft((before) => [...before, ...both]);
      return;
    }
    const sent: LoanDrafts = Object.fromEntries(Object.entries(now.current.drafts).filter(([one]) => both.includes(one as LoanKey)));
    underWay({ ...now.current.sending, ...sent });
    line.current = line.current.then(async () => {
      await save(sent);
      underWay(without(now.current.sending, sent));
    });
  }

  async function save(sent: LoanDrafts) {
    const { settings: seen } = now.current;
    const wanted = checkPolicy(seen, sent).changes;
    if (wanted.length === 0) {
      drop(sent);
      return;
    }
    const outcome = await saveSettings(client, seen, wanted);
    if (outcome.kind !== 'failed' && outcome.settings) {
      now.current.settings = outcome.settings;
      onSettings(outcome.settings);
    }
    if (outcome.kind === 'saved') {
      drop(sent);
      setNotice({ tone: 'success', text: savedNotice(wanted) });
      return;
    }
    // A choice goes back to what is saved. A number that was typed stays, to be put right or sent again.
    drop(outcome.kind === 'stale' ? sent : Object.fromEntries(Object.entries(sent).filter(([key]) => LOAN_FIELDS.some((field) => field.key === key && !isNumber(field)))));
    if (outcome.kind === 'failed') {
      setNotice(null);
      setRefusal({ failure: outcome.failure, changes: wanted });
    } else if (outcome.kind === 'stale') setNotice({ tone: 'warning', text: t('paySettings.items.save.stale', { names: outcome.changed.map(({ key }) => label(key)).join(t('paySettings.people.separator')) }) });
    else setNotice({ tone: 'warning', text: t(outcome.settings ? 'paySettings.items.save.notSaved' : 'paySettings.items.save.unknown') });
  }

  /** What was saved, and whom each of it reaches. */
  function savedNotice(saved: readonly SettingChange[]): string {
    const reaching = saved.filter(({ key }) => REACHES_RUNNING.includes(key as LoanKey));
    if (reaching.length === 0) return t('paySettings.loans.saved');
    return [t('paySettings.loans.savedPolicy'), ...reaching.map(({ key }) => t(`paySettings.loans.savedReach.${i18nKeyOf(key)}`))].join(' ');
  }

  function choose(key: LoanKey, value: string | boolean) {
    type(key, value);
    commit(key);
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
            onChange={(on) => choose(key, several ? !on : on)}
          />
        </div>
      );
    }
    const problem = left.includes(key) ? errors[key] : undefined;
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
    const hint = isNumber(field) ? ta(`settings.key.${i18nKeyOf(key)}.desc`) : undefined;
    return (
      <div key={key} data-setting={key}>
        <Field
          label={field.kind === 'choice' ? t('paySettings.loans.wageBasis') : label(key)}
          mark={
            // The number and the wage it counts stand side by side: the mark of the second says what both mean, for the wage chosen now.
            field.kind === 'choice' ? (
              <InfoMark label={t('paySettings.items.more.info', { name: t('paySettings.loans.wageBasis') })}>
                <p>{t(`paySettings.loans.wageAbout.${String(shown)}`)}</p>
              </InfoMark>
            ) : undefined
          }
          hint={hint}
          error={error}
        >
          {(props) =>
            options ? (
              <Select {...props} name={key} value={String(shown)} onChange={(event) => choose(key, event.target.value)}>
                {options.map((value) => (
                  <option key={value} value={value}>
                    {wageOption(ta, key, value)}
                  </option>
                ))}
              </Select>
            ) : (
              <Input
                {...props}
                name={key}
                inputMode={field.kind === 'money' ? 'decimal' : 'numeric'}
                value={String(shown)}
                onChange={(event) => type(key, event.target.value)}
                onBlur={() => commit(key)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter') commit(key);
                  // Back to what is saved.
                  else if (event.key === 'Escape' && drafts[key] !== undefined && sending[key] === undefined) {
                    event.preventDefault();
                    setRefusal(null);
                    drop({ [key]: drafts[key] });
                  }
                }}
              />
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
    <form ref={form} noValidate onSubmit={(event) => event.preventDefault()} className="flex flex-col gap-4">
      <div className={cn('grid gap-x-6 gap-y-4 md:grid-cols-2', inLine && 'xl:grid-cols-3')}>
        {boxes.map(control)}
        <div className={cn('flex flex-col gap-1', inLine ? 'max-xl:md:col-span-2 xl:pt-8' : 'md:col-span-2')}>{flags}</div>
      </div>
      <div role="status" aria-live="polite" className="empty:hidden">
        {saving ? <InlineMessage>{ta('common.saving')}</InlineMessage> : notice ? <InlineMessage tone={notice.tone}>{notice.text}</InlineMessage> : null}
      </div>
      {refusal && !saving ? <SaveFailureMessage failure={refusal.failure} /> : null}
    </form>
  );
}

/** The general policy over the types of loan: of the company, or of the legal entity that is chosen. */
function LoansCard({ entities, onEntity, settings, onSettings, line }: PartProps & EntityProps & { line: SaveLine }) {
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
  /** The head of the policy, with what is to know about it behind a mark. */
  const heading = (about: ReactNode) => (
    <div className="flex items-center gap-1">
      <h3 id="pay-loan-policy" className="text-sm font-semibold">
        {t('paySettings.loans.policy')}
      </h3>
      {about ? <InfoMark label={t('paySettings.items.more.info', { name: t('paySettings.loans.policy') })}>{about}</InfoMark> : null}
    </div>
  );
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
              onChange={({ target }) => choose(target.value || null)}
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
        {entity ? (
          <EntityPolicyForm key={entity.id} entity={entity} heading={heading} onBusy={setBusy} onSaved={onEntity} />
        ) : (
          <>
            {heading(
              scopes.entities.length > 0 ? (
                <p>{withOwn.length > 0 ? t('paySettings.loans.entity.companySome', { names: withOwn.join(t('paySettings.people.separator')) }) : t('paySettings.loans.entity.companyAll')}</p>
              ) : null,
            )}
            <PolicyForm fields={LOAN_FIELDS.filter(({ key }) => MAIN.includes(key))} settings={settings} onSettings={onSettings} line={line} onBusy={setBusy} />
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
    </SettingsCard>
  );
}
