import { Building2Icon, UsersIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { Choice } from './Choice';
import { DayBasisChoice, DayCost } from './DayBasisChoice';
import { PartExample, PartMonthChoice } from './PartMonthChoice';
import { type ChangeOutcome, calcSettingsApi, saveChange } from './calcSettingsApi';
import {
  type CalculationSettings,
  type OpenRun,
  type Reach,
  SETTINGS,
  type Setting,
  type Stated,
  changeOf,
  hasChoice,
  holdsWith,
  isByParts,
  isInherited,
  notOffered,
  offeredOf,
  pairRefused,
  reachedBy,
  statedOf,
  takesParts,
  takesSetting,
  valueOf,
} from './calcSettingsModel';
import { useValueText } from './calcSettingsUi';

const linkClasses = 'underline underline-offset-4 hover:no-underline';

/** `savedOpen`: open runs take it as well. */
type Done = 'saved' | 'savedOpen' | 'followsCompany' | 'unchanged';
/** A change that reaches open runs, until he says yes. */
type Asked = { now: CalculationSettings; change: Partial<Stated>; reach: Reach; text: Done; keep: Partial<Stated> };

/** The other settings of the page this form stands on: the button saves them too. */
export interface RestOfPage {
  /** What is changed and not saved there, by name. */
  unsaved: readonly string[];
  /** Gives the names of what was saved. */
  save: () => Promise<string[]>;
}

/** The cards of the settings of the company or of one pay group, with what a change does and one button for all. */
export function CalcSettingsForm({
  settings,
  company,
  groupId,
  mayChange,
  latest,
  rest,
  onUnsaved,
  onSaved,
  onStale,
}: {
  settings: CalculationSettings;
  /** The company's settings beside those of a group; null for the company itself, or when they could not be read. */
  company: CalculationSettings | null;
  groupId: string | null;
  mayChange: boolean;
  /** For a group: its latest run, which keeps the values it was opened with; null = it has none yet. */
  latest?: PayrollRun | null;
  rest?: RestOfPage;
  /** Whether something here is changed and not saved: the page asks before it is left. */
  onUnsaved?: (unsaved: boolean) => void;
  onSaved: (after: CalculationSettings) => void;
  /** The offered values changed meanwhile: read the settings again. */
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [draft, setDraft] = useState<Stated>(() => statedOf(settings));
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The read before the save failed: nothing was sent. */
  const [unread, setUnread] = useState(false);
  const [done, setDone] = useState<Done | null>(null);
  const [asked, setAsked] = useState<Asked | null>(null);
  /** The runs of the last change that have to be calculated again. */
  const [again, setAgain] = useState<OpenRun[]>([]);
  /** What of the last change the open runs take. */
  const [taken, setTaken] = useState<Reach | null>(null);
  /** Somebody else changed the settings first: nothing was saved and the form shows what holds now. */
  const [changed, setChanged] = useState(false);
  /** Two choices that don't go together were to be saved: nothing was sent. */
  const [apart, setApart] = useState(false);
  /** What the last press saved of the rest of the page. */
  const [restSaved, setRestSaved] = useState<string[]>([]);
  /** The last press did not save all of the rest: each says why at its own place, which may be far up the page. */
  const [restLeft, setRestLeft] = useState(false);
  const doneRef = useRef<HTMLDivElement>(null);
  const refused = notOffered(failure);
  const anyChoice = SETTINGS.some((setting) => hasChoice(settings, setting));

  const mine = changeOf(settings, draft);
  const unsavedHere = SETTINGS.filter((setting) => setting in mine);
  const unsaved = [...(rest?.unsaved ?? []), ...unsavedHere.map((setting) => t(`calc.${setting}.title`))];
  const dirty = unsavedHere.length > 0;
  useEffect(() => {
    onUnsaved?.(dirty);
  }, [onUnsaved, dirty]);

  const above = groupId ? company : null;
  const basis = holdsWith(settings, draft, above, 'day_basis');
  const goApart = (next: Stated) => {
    const [day, part] = [holdsWith(settings, next, above, 'day_basis'), holdsWith(settings, next, above, 'proration')];
    return day !== null && part !== null && isByParts(part) && !takesParts(day);
  };

  // What happened is said where a screen reader hears it, and the keyboard goes on from there.
  useEffect(() => {
    if (done || failure || changed || apart || restSaved.length > 0) doneRef.current?.focus();
  }, [done, failure, changed, apart, restSaved]);

  function showNow(now: CalculationSettings) {
    setDraft(statedOf(now));
    onSaved(now);
    setChanged(true);
  }

  function quiet() {
    setDone(null);
    setFailure(null);
    setChanged(false);
    setApart(false);
    setRestSaved([]);
    setRestLeft(false);
  }

  /** The button at the end: everything that was changed on the page. */
  async function saveAll() {
    if (saving) return;
    quiet();
    if (rest && rest.unsaved.length > 0) {
      setSaving(true);
      const saved = await rest.save();
      setSaving(false);
      setRestSaved(saved);
      setRestLeft(saved.length < rest.unsaved.length);
      // What was not saved says so at its place, and beside the button.
      if (!dirty) return;
    }
    await save(draft, 'saved');
  }

  /** `keep`: other choices that were made here and are not part of this save. */
  async function save(next: Stated, text: Done, keep: Partial<Stated> = {}) {
    if (goApart(next)) {
      setApart(true);
      return;
    }
    const change = changeOf(settings, next);
    if (Object.keys(change).length === 0) {
      setDone('unchanged');
      return;
    }
    setSaving(true);
    // Which runs are open, and whether somebody changed the settings, is known only now.
    const read = await callApi(() => calcSettingsApi.read(client, groupId));
    if (!read.ok) {
      setSaving(false);
      setUnread(true);
      setFailure(read.failure);
      return;
    }
    const now = read.data;
    if ((now.version ?? 0) !== (settings.version ?? 0)) {
      setSaving(false);
      showNow(now);
      return;
    }
    const reach = reachedBy(now, change, above);
    if (reach.runs.length > 0) {
      setSaving(false);
      setAsked({ now, change, reach, text, keep });
      return;
    }
    await send({ now, change, reach, text, keep });
  }

  async function send({ now, change, reach, text, keep }: Asked) {
    setSaving(true);
    const outcome: ChangeOutcome = await saveChange(client, groupId, now, change);
    setSaving(false);
    setAsked(null);
    if (outcome.ok) {
      setDraft({ ...statedOf(outcome.data), ...keep });
      onSaved(outcome.data);
      setAgain(reach.runs.filter(({ status }) => status === 'CALCULATED'));
      setTaken(reach);
      setDone(reach.runs.length > 0 ? 'savedOpen' : text);
    } else if (outcome.now) showNow(outcome.now);
    else {
      setUnread(outcome.unread);
      setFailure(outcome.failure);
    }
  }

  const namesOf = ({ settings: some }: Reach) => some.map((setting) => t(`calc.${setting}.title`)).join(t('common.comma'));
  return (
    <>
      <form
        noValidate
        className="flex flex-col gap-7"
        onSubmit={(event) => {
          event.preventDefault();
          void saveAll();
        }}
      >
        <InlineMessage tone="info">
          <p className="font-semibold">{t('calc.effect.title')}</p>
          <p>{t('calc.effect.next')}</p>
          <p>{t('calc.effect.open')}</p>
          {latest === undefined || (latest && takesSetting(settings, latest.id, 'day_basis')) ? null : <FromMonth latest={latest} />}
        </InlineMessage>
        {mayChange ? null : <InlineMessage tone="info">{t('calc.readOnly')}</InlineMessage>}
        {SETTINGS.map((setting) => (
          <SettingCard
            key={setting}
            setting={setting}
            settings={settings}
            company={company}
            isGroup={groupId !== null}
            mayChange={mayChange}
            saving={saving}
            stated={draft[setting]}
            basis={basis}
            apart={goApart(draft)}
            groupId={groupId}
            onPick={(value) => {
              if (saving) return;
              setDone(null);
              setApart(false);
              setChanged(false);
              setDraft((before) => ({ ...before, [setting]: value }));
            }}
            onFollowCompany={() => {
              if (saving) return;
              quiet();
              const others = { ...mine };
              delete others[setting];
              void save({ ...statedOf(settings), [setting]: null }, 'followsCompany', others);
            }}
          />
        ))}
        <div ref={doneRef} tabIndex={-1} className="flex flex-col gap-3 outline-none">
          {restSaved.length > 0 ? (
            <InlineMessage tone="success" role="status">
              {t('calc.page.saved', { settings: restSaved.join(t('common.comma')) })} {changed || apart || failure ? t('calc.page.here') : null}
            </InlineMessage>
          ) : null}
          {done ? (
            <InlineMessage tone={done === 'unchanged' ? 'info' : 'success'} role="status">
              <p>{t(`calc.done.${done}`, { settings: taken ? namesOf(taken) : '' })}</p>
              {done === 'savedOpen' && taken?.mixed ? <p>{t('calc.ask.mixed')}</p> : null}
              {done !== 'unchanged' && again.length > 0 ? (
                <>
                  <p className="mt-1">{t('calc.done.again')}</p>
                  <ul className="list-disc ps-5">
                    {again.map((run) => (
                      <li key={run.run_id}>
                        <Link href={PAYROLL_PATHS.run(run.run_id)} className={linkClasses}>
                          <RunName run={run} />
                        </Link>
                      </li>
                    ))}
                  </ul>
                </>
              ) : null}
            </InlineMessage>
          ) : null}
          {changed ? (
            <InlineMessage tone="warning" role="alert">
              {t('calc.stale')}
            </InlineMessage>
          ) : null}
          {apart ? (
            <InlineMessage tone="danger" role="alert">
              {t('calc.pair.refused')}
            </InlineMessage>
          ) : null}
          {failure && unread ? (
            <InlineMessage tone="danger" role="alert">
              {t('calc.unread')}
            </InlineMessage>
          ) : failure && refused.length > 0 ? (
            <InlineMessage tone="danger" role="alert">
              <p>{t('calc.notOffered', { setting: refused.map((setting) => t(`calc.${setting}.title`)).join(t('common.comma')) })}</p>
              <Button type="button" variant="outline" size="sm" className="mt-2 max-md:h-11" onClick={onStale}>
                {t('calc.readAgain')}
              </Button>
            </InlineMessage>
          ) : pairRefused(failure) ? (
            <InlineMessage tone="danger" role="alert">
              <p>{t('calc.pair.refused')}</p>
              {groupId ? null : <p>{t('calc.pair.ofGroup')}</p>}
            </InlineMessage>
          ) : failure ? (
            <SaveFailureMessage failure={failure} denied={t('calc.denied')} />
          ) : null}
        </div>
        {mayChange && anyChoice ? (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
            <Button type="submit" className="max-md:h-11 max-md:w-full" aria-disabled={saving || undefined}>
              {saving ? t('calc.saving') : t('calc.save')}
            </Button>
            <p role="status" className="min-w-0 text-sm text-warning-fg empty:hidden">
              {unsaved.length > 0 && !saving ? t('calc.page.unsaved', { settings: unsaved.join(t('common.comma')) }) : null}
              {restLeft && !saving && (rest?.unsaved.length ?? 0) > 0 ? ` ${t('calc.page.why')}` : null}
            </p>
          </div>
        ) : null}
        {groupId ? null : (
          <p className="text-sm text-muted-foreground">
            {t('calc.perGroup')}{' '}
            <Link href={PAYROLL_PATHS.payGroups} className={linkClasses}>
              {t('calc.toGroups')}
            </Link>
          </p>
        )}
      </form>
      {asked ? (
        <FormDialog
          title={t('calc.ask.title')}
          saving={saving}
          failure={null}
          hasErrors={false}
          onClose={() => setAsked(null)}
          onSubmit={async () => {
            await send(asked);
            return false;
          }}
          submitLabel={t('calc.ask.save')}
        >
          <p className="text-sm">{t('calc.ask.about', { settings: namesOf(asked.reach) })}</p>
          {asked.reach.mixed ? <p className="text-sm">{t('calc.ask.mixed')}</p> : null}
          <ul className="flex list-disc flex-col gap-1 ps-5 text-sm">
            {asked.reach.runs.map((run) => (
              <li key={run.run_id}>
                <RunName run={run} /> <span className="text-muted-foreground">({t(run.status === 'CALCULATED' ? 'calc.ask.again' : 'calc.ask.atOnce')})</span>
              </li>
            ))}
          </ul>
          <p className="text-sm text-muted-foreground">{t('calc.ask.others')}</p>
        </FormDialog>
      ) : null}
    </>
  );
}

/** The month and the group of a run, and whether it is a trial. */
function RunName({ run }: { run: OpenRun }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const name = `${monthLabel(run.month)} · ${pick(run.pay_group_name_ar, run.pay_group_name_en ?? '')}`;
  return <bdi>{run.is_trial ? `${name} · ${t('calc.ask.trial')}` : name}</bdi>;
}

function SettingCard({
  setting,
  settings,
  company,
  isGroup,
  mayChange,
  saving,
  stated,
  basis,
  apart,
  groupId,
  onPick,
  onFollowCompany,
}: {
  setting: Setting;
  settings: CalculationSettings;
  company: CalculationSettings | null;
  isGroup: boolean;
  mayChange: boolean;
  saving: boolean;
  /** What the form states now: a value, or null = not stated here. */
  stated: string | null;
  /** The day basis as it is chosen now; null = the company's, which could not be read. */
  basis: string | null;
  /** The part month and the day basis chosen now don't go together. */
  apart: boolean;
  groupId: string | null;
  onPick: (value: string | null) => void;
  onFollowCompany: () => void;
}) {
  const { t } = usePayrollTranslation();
  const text = useValueText();
  const inForce = valueOf(settings, setting);
  const inherited = isInherited(settings, setting);
  const choice = mayChange && hasChoice(settings, setting);
  const offered = offeredOf(settings, setting);
  const heading = `calc-${setting}`;
  // Not stated: a group shows "as the company"; the company shows the value that holds.
  const picked = stated ?? (isGroup ? null : inForce);
  const companyValue = company ? text.label(setting, valueOf(company, setting)) : null;

  /** The part month of the example: what is chosen now, or what holds where nothing is stated. */
  const shownPart = stated ?? (company ? valueOf(company, setting) : inherited ? inForce : null);

  const asCompany = isGroup ? (
    <Choice name={setting} checked={picked === null} label={companyValue ? t('calc.asCompanyNow', { value: companyValue }) : t('calc.asCompany')} about={t('calc.asCompanyHint')} onChange={() => onPick(null)} />
  ) : null;

  return (
    <section aria-labelledby={heading} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 md:p-6">
      <h2 id={heading} className="text-lg font-semibold">
        {t(`calc.${setting}.title`)}
      </h2>
      <p className="text-sm text-muted-foreground">{t(`calc.${setting}.about`)}</p>
      <p className="text-sm text-muted-foreground">{t(`calc.${setting}.not`)}</p>
      <dl className="rounded-input bg-muted px-3.5 py-2.5 text-sm">
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1">
          <dt className="text-muted-foreground">{t('calc.inForce')}</dt>
          <dd className="flex flex-wrap items-center gap-2">
            <strong className="font-semibold">{text.label(setting, inForce)}</strong>
            {isGroup ? (
              inherited ? (
                <Badge tone="muted" icon={Building2Icon}>
                  {t('calc.source.company')}
                </Badge>
              ) : (
                <Badge tone="info" icon={UsersIcon}>
                  {t('calc.source.own')}
                </Badge>
              )
            ) : null}
          </dd>
        </div>
        {/* With a choice below, each value is explained there. */}
        {choice ? null : <dd className="mt-1">{text.about(setting, inForce)}</dd>}
        {isGroup ? <dd className="mt-1 text-muted-foreground">{t(inherited ? 'calc.source.companyHint' : 'calc.source.ownHint')}</dd> : null}
      </dl>
      {choice ? (
        <fieldset disabled={saving} className="flex flex-col gap-2.5">
          <legend className="mb-1 text-sm font-semibold">{t(isGroup ? 'calc.chooseGroup' : 'calc.choose')}</legend>
          {setting === 'day_basis' ? (
            <DayBasisChoice settings={settings} picked={picked} companyBasis={company ? valueOf(company, setting) : inherited ? inForce : null} lead={asCompany} onPick={onPick} />
          ) : setting === 'proration' ? (
            <PartMonthChoice settings={settings} picked={picked} basis={basis} apart={apart} lead={asCompany} onPick={onPick} />
          ) : (
            <>
              {asCompany}
              {offered.map((value) => (
                <Choice key={value} name={setting} checked={picked === value} label={text.label(setting, value)} about={text.about(setting, value)} onChange={() => onPick(value)} />
              ))}
            </>
          )}
        </fieldset>
      ) : hasChoice(settings, setting) ? null : (
        <>
          <p className="text-sm">{t(isGroup && !inherited && mayChange ? 'calc.oneOfferedOwn' : 'calc.oneOffered')}</p>
          {isGroup && !inherited && mayChange ? (
            <div>
              <Button type="button" variant="outline" className="max-md:h-11 max-md:w-full" aria-disabled={saving || undefined} onClick={onFollowCompany}>
                {t('calc.followCompany')} <span className="sr-only">({t(`calc.${setting}.title`)})</span>
              </Button>
            </div>
          ) : null}
        </>
      )}
      {setting === 'day_basis' && !choice ? <DayCost settings={settings} basis={inForce} /> : null}
      {setting === 'proration' && basis && shownPart && offered.includes(shownPart) && !apart ? <PartExample groupId={groupId} basis={basis} proration={shownPart} /> : null}
    </section>
  );
}

/** From which run on a change of this group counts, by its latest run. */
function FromMonth({ latest }: { latest: PayrollRun | null }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (!latest) return <p>{t('paySettings.effect.first')}</p>;
  return <p>{t('paySettings.effect.after', { month: monthLabel(latest.month), next: monthLabel(shiftMonth(latest.month, 1)) })}</p>;
}
