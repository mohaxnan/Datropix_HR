import { Building2Icon, SearchXIcon, UsersIcon } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge } from '@/modules/approvals/approvalsUi';
import { useGroupName, usePayGroups } from '../payGroups/PayGroupUi';
import { PAYROLL_PATHS, readGroupQuery } from '../paths';
import { useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { calcSettingsApi } from './calcSettingsApi';
import {
  type CalculationSettings,
  SETTINGS,
  type Setting,
  type Stated,
  hasChoice,
  inputOf,
  isInherited,
  notOffered,
  offeredOf,
  sameStated,
  statedOf,
  valueOf,
} from './calcSettingsModel';
import { useValueText } from './calcSettingsUi';

const linkClasses = 'text-primary underline-offset-4 hover:underline';

/**
 * `/payroll/calculation-settings` — how the wage of a day and a month worked in part are calculated (T-0251 S1):
 * the company's settings, and with `?group=<id>` those of one pay group, each marked as its own or as following the
 * company. Readers (`payroll.run.read`) see what is in force; a change needs `payroll.component.manage`. Only the
 * values the server offers can be chosen: with one value offered the page says what holds and asks nothing.
 */
export function CalculationSettingsPage() {
  const groupId = readGroupQuery(useLocationSearch());
  return groupId ? <GroupSettings key={groupId} groupId={groupId} /> : <SettingsView groupId={null} company={null} />;
}

/** One pay group: its name and legal entity above, and the company's settings beside its own. */
function GroupSettings({ groupId }: { groupId: string }) {
  const client = useApiClient();
  const groupName = useGroupName();
  const entities = useLegalEntities();
  const { groups } = usePayGroups();
  const group = groups.find(({ id }) => id === groupId);
  // A group that follows the company shows the company's value; the choice "as the company" names it.
  const company = useApiLoad(() => calcSettingsApi.read(client, null), [client]);
  return (
    <SettingsView
      groupId={groupId}
      company={company.state.status === 'ready' ? company.state.data : null}
      about={group ? { name: groupName(group), entity: entities.name(group.legal_entity_id) } : undefined}
    />
  );
}

function SettingsView({
  groupId,
  company,
  about,
}: {
  groupId: string | null;
  /** The company's settings beside those of a group; null for the company itself, or while they are not read. */
  company: CalculationSettings | null;
  /** The group of the page, once its name is known. */
  about?: { name: string; entity: string };
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const mayChange = usePermissions().can(PERMISSION.payrollComponentManage);
  const own = useApiLoad(() => calcSettingsApi.read(client, groupId), [client, groupId]);

  return (
    <>
      <PageHeader
        title={groupId ? t('calc.groupTitle') : t('calc.title')}
        subtitle={
          groupId ? (
            <>
              {about ? (
                <span className="flex flex-wrap items-center gap-x-2">
                  <bdi className="font-semibold text-foreground">{about.name}</bdi>
                  <span aria-hidden="true">·</span>
                  <bdi>{about.entity}</bdi>
                </span>
              ) : null}
              <span className="block">{t('calc.groupSubtitle')}</span>
            </>
          ) : (
            t('calc.subtitle')
          )
        }
      />
      <p className="mb-4 flex flex-wrap gap-x-6 gap-y-1 text-sm">
        <Link href={PAYROLL_PATHS.payGroups} className={linkClasses}>
          {t('groups.manage')}
        </Link>
        {groupId ? (
          <Link href={PAYROLL_PATHS.calculationSettings()} className={linkClasses}>
            {t('calc.toCompany')}
          </Link>
        ) : null}
        <Link href={PAYROLL_PATHS.runs} className={linkClasses}>
          {t('groups.backToRuns')}
        </Link>
      </p>
      {own.state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : own.state.status === 'failed' ? (
        groupId && own.state.failure.code === 'NOT_FOUND' ? (
          <EmptyState
            icon={SearchXIcon}
            title={t('calc.goneTitle')}
            description={t('calc.gone')}
            action={
              <Button asChild variant="outline">
                <Link href={PAYROLL_PATHS.payGroups}>{t('groups.manage')}</Link>
              </Button>
            }
          />
        ) : (
          <ApiFailureState failure={own.state.failure} onRetry={own.reload} />
        )
      ) : (
        <SettingsForm settings={own.state.data} company={company} groupId={groupId} mayChange={mayChange} onSaved={own.setData} onStale={own.reload} />
      )}
    </>
  );
}

type Done = 'saved' | 'followsCompany' | 'unchanged';

function SettingsForm({
  settings,
  company,
  groupId,
  mayChange,
  onSaved,
  onStale,
}: {
  settings: CalculationSettings;
  /** The company's settings beside those of a group; null for the company itself, or when they could not be read. */
  company: CalculationSettings | null;
  groupId: string | null;
  mayChange: boolean;
  onSaved: (after: CalculationSettings) => void;
  /** The offered values changed meanwhile: read the settings again. */
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [draft, setDraft] = useState<Stated>(() => statedOf(settings));
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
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
    if (sameStated(next, statedOf(settings))) {
      setDone('unchanged');
      return;
    }
    setSaving(true);
    const outcome = await callApi(() => calcSettingsApi.save(client, groupId, inputOf(next)));
    setSaving(false);
    if (outcome.ok) {
      setDraft(statedOf(outcome.data));
      onSaved(outcome.data);
      setDone(outcomeText);
    } else {
      setFailure(outcome.failure);
    }
  }

  return (
    <form
      noValidate
      className="flex max-w-3xl flex-col gap-6"
      onSubmit={(event) => {
        event.preventDefault();
        void save(draft, 'saved');
      }}
    >
      <InlineMessage tone="info">
        <p className="font-semibold">{t('calc.effect.title')}</p>
        <p>{t('calc.effect.next')}</p>
        <p>{t('calc.effect.open')}</p>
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
        {failure && refused.length > 0 ? (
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
    <section aria-labelledby={heading} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <h2 id={heading} className="text-lg font-semibold">
        {t(`calc.${setting}.title`)}
      </h2>
      <p className="text-sm text-muted-foreground">{t(`calc.${setting}.about`)}</p>
      <p className="text-sm text-muted-foreground">{t(`calc.${setting}.not`)}</p>
      <dl className="rounded-input bg-muted px-4 py-3 text-sm">
        <dt className="text-xs text-muted-foreground">{t('calc.inForce')}</dt>
        <dd>
          <span className="flex flex-wrap items-center gap-2">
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
          </span>
          <span className="mt-1 block">{text.about(setting, inForce)}</span>
          {isGroup ? <span className="mt-1 block text-muted-foreground">{t(inherited ? 'calc.source.companyHint' : 'calc.source.ownHint')}</span> : null}
        </dd>
      </dl>
      {choice ? (
        <fieldset className="flex flex-col gap-1">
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
    <label className="flex min-h-(--control-height) cursor-pointer items-start gap-2 rounded-input px-2 py-2 text-sm hover:bg-muted">
      {/* The name is the value; what it means is its description, not a part of the name. */}
      <input
        type="radio"
        name={name}
        className="mt-0.5 size-4 shrink-0 accent-primary"
        checked={checked}
        onChange={onChange}
        aria-labelledby={`${id}-name`}
        aria-describedby={`${id}-about`}
      />
      <span>
        <span id={`${id}-name`} className="font-medium">
          {label}
        </span>
        <span id={`${id}-about`} className="block text-muted-foreground">
          {about}
        </span>
      </span>
    </label>
  );
}
