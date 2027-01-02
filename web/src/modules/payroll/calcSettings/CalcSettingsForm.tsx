import { Building2Icon, UsersIcon } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { changeSettings } from './calcSettingsApi';
import {
  type CalculationSettings,
  SETTINGS,
  type Setting,
  type Stated,
  changeOf,
  hasChoice,
  isInherited,
  notOffered,
  offeredOf,
  statedOf,
  valueOf,
} from './calcSettingsModel';
import { useValueText } from './calcSettingsUi';

const linkClasses = 'underline underline-offset-4 hover:no-underline';

type Done = 'saved' | 'followsCompany' | 'unchanged';

/** The cards of the settings of the company or of one pay group, with what a change does and one button for all. */
export function CalcSettingsForm({
  settings,
  company,
  groupId,
  mayChange,
  latest,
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
  const doneRef = useRef<HTMLDivElement>(null);
  const refused = notOffered(failure);
  const anyChoice = SETTINGS.some((setting) => hasChoice(settings, setting));

  // What happened is said where a screen reader hears it, and the keyboard goes on from there.
  useEffect(() => {
    if (done || failure) doneRef.current?.focus();
  }, [done, failure]);

  async function save(next: Stated, outcomeText: Done) {
    if (saving) return;
    setDone(null);
    setFailure(null);
    const change = changeOf(settings, next);
    if (Object.keys(change).length === 0) {
      setDone('unchanged');
      return;
    }
    setSaving(true);
    const outcome = await changeSettings(client, groupId, change);
    setSaving(false);
    if (outcome.ok) {
      setDraft(statedOf(outcome.data));
      onSaved(outcome.data);
      setDone(outcomeText);
    } else {
      setUnread(outcome.unread);
      setFailure(outcome.failure);
    }
  }

  return (
    <form
      noValidate
      className="flex flex-col gap-7"
      onSubmit={(event) => {
        event.preventDefault();
        void save(draft, 'saved');
      }}
    >
      <InlineMessage tone="info">
        <p className="font-semibold">{t('calc.effect.title')}</p>
        <p>{t('calc.effect.next')}</p>
        <p>{t('calc.effect.open')}</p>
        {latest === undefined ? null : <FromMonth latest={latest} />}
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
          onPick={(value) => {
            setDone(null);
            setDraft((before) => ({ ...before, [setting]: value }));
          }}
          onFollowCompany={() => void save({ ...statedOf(settings), [setting]: null }, 'followsCompany')}
        />
      ))}
      <div ref={doneRef} tabIndex={-1} className="outline-none">
        {done ? (
          <InlineMessage tone={done === 'unchanged' ? 'info' : 'success'} role="status">
            {t(`calc.done.${done}`)}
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
        ) : failure ? (
          <SaveFailureMessage failure={failure} denied={t('calc.denied')} />
        ) : null}
      </div>
      {mayChange && anyChoice ? (
        <div>
          <Button type="submit" className="max-md:h-11 max-md:w-full" aria-disabled={saving || undefined}>
            {saving ? t('calc.saving') : t('calc.save')}
          </Button>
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
  );
}

function SettingCard({
  setting,
  settings,
  company,
  isGroup,
  mayChange,
  saving,
  stated,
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
        <fieldset className="flex flex-col gap-2.5">
          <legend className="mb-1 text-sm font-semibold">{t(isGroup ? 'calc.chooseGroup' : 'calc.choose')}</legend>
          {isGroup ? (
            <Choice
              name={setting}
              checked={picked === null}
              label={companyValue ? t('calc.asCompanyNow', { value: companyValue }) : t('calc.asCompany')}
              about={t('calc.asCompanyHint')}
              onChange={() => onPick(null)}
            />
          ) : null}
          {offered.map((value) => (
            <Choice
              key={value}
              name={setting}
              checked={picked === value}
              label={text.label(setting, value)}
              about={text.about(setting, value)}
              onChange={() => onPick(value)}
            />
          ))}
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
    </section>
  );
}

function Choice({ name, checked, label, about, onChange }: { name: string; checked: boolean; label: string; about: string; onChange: () => void }) {
  const id = useId();
  return (
    <label className="flex cursor-pointer items-start justify-between gap-4 rounded-card border border-border px-4 py-3.5 text-sm hover:bg-muted has-checked:border-foreground has-checked:hover:bg-card">
      <span>
        <span id={`${id}-name`} className="font-semibold">
          {label}
        </span>
        <span id={`${id}-about`} className="block text-muted-foreground">
          {about}
        </span>
      </span>
      {/* The name is the value; what it means is its description, not a part of the name. */}
      <input
        type="radio"
        name={name}
        className="mt-0.5 size-4.5 shrink-0 accent-primary"
        checked={checked}
        onChange={onChange}
        aria-labelledby={`${id}-name`}
        aria-describedby={`${id}-about`}
      />
    </label>
  );
}

/** From which run on a change of this group counts, by its latest run. */
function FromMonth({ latest }: { latest: PayrollRun | null }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (!latest) return <p>{t('paySettings.effect.first')}</p>;
  return <p>{t('paySettings.effect.after', { month: monthLabel(latest.month), next: monthLabel(shiftMonth(latest.month, 1)) })}</p>;
}
