import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { mayListRoute } from '@/app/routePermissions';
import { InlineMessage, Select, focusRingClasses } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { ATTENDANCE_SOURCE_KEY } from '@/modules/settings/settingsModel';
import { FactStrips, SettingsCard } from '../paySettings/SettingsHead';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type AttendanceSource, type GroupSettings, SHARE_DAYS, SOURCES, type Sharing, outOfRange } from './groupSettingsModel';
import { payDaysAfter } from './cutoffModel';
import { SaveLine } from './SaveLine';
import type { Editing } from './useSavedPart';

const linkClasses = cn('rounded-input text-foreground underline underline-offset-4 hover:no-underline', focusRingClasses);

/** A row that turns something on or off: its words at the start, the switch at the end. */
export function SwitchRow({ label, hint, checked, disabled, onChange }: { label: string; hint?: string; checked: boolean; disabled: boolean; onChange: (on: boolean) => void }) {
  const id = useId();
  return (
    <div className="flex items-center justify-between gap-4 max-md:min-h-11">
      <div className="min-w-0">
        <label htmlFor={id} className="block text-sm font-semibold">
          {label}
        </label>
        {hint ? (
          <p id={`${id}-hint`} className="text-sm text-muted-foreground">
            {hint}
          </p>
        ) : null}
      </div>
      <Switch id={id} aria-describedby={hint ? `${id}-hint` : undefined} checked={checked} disabled={disabled} onCheckedChange={onChange} />
    </div>
  );
}

/** A named choice in one line; `wrong`: why the server did not take it. */
export function ChoiceRow({ label, value, disabled, wrong, onChange, children }: { label: string; value: string; disabled: boolean; wrong?: string; onChange: (value: string) => void; children: ReactNode }) {
  const id = useId();
  return (
    <div className="rounded-input bg-muted px-3.5 py-2 text-sm">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1.5">
        <label htmlFor={id} className="text-muted-foreground">
          {label}
        </label>
        <Select id={id} className="w-auto max-w-full min-w-44 font-semibold max-md:h-11" value={value} disabled={disabled} aria-invalid={wrong ? true : undefined} aria-describedby={wrong ? `${id}-wrong` : undefined} onChange={(event) => onChange(event.target.value)}>
          {children}
        </Select>
      </div>
      {wrong ? (
        <p id={`${id}-wrong`} className="mt-1 text-xs font-medium text-danger-fg">
          {wrong}
        </p>
      ) : null}
    </div>
  );
}

const refusalOf = (editing: Editing<never> | Editing<unknown>) => (editing.note?.kind === 'refused' ? editing.note.failure : null);

/** The day the salaries are transferred, among the facts of the group. */
export function PayDayRow({ settings, editing }: { settings: GroupSettings; editing: Editing<number | null> }) {
  const { t } = usePayrollTranslation();
  const say = (day: number | null) => (day === null ? t('paySettings.payDay.none') : t('paySettings.payDay.monthly', { n: day }));
  if (!settings.may_change) return <FactStrips facts={[{ label: t('paySettings.payDay.name'), value: say(settings.pay_day) }]} />;
  const wrong = outOfRange(refusalOf(editing as Editing<unknown>), 'pay_day') ? t('paySettings.payDay.range') : undefined;
  return (
    <>
      <ChoiceRow label={t('paySettings.payDay.name')} value={editing.value === null ? '' : String(editing.value)} disabled={editing.saving} wrong={wrong} onChange={(value) => editing.change(value ? Number(value) : null)}>
        <option value="">{say(null)}</option>
        {payDaysAfter(settings.cutoff_day, editing.value).map((day) => (
          <option key={day} value={day}>
            {say(day)}
          </option>
        ))}
      </ChoiceRow>
      <p className="text-sm text-muted-foreground">{t('paySettings.payDay.about')}</p>
      <SaveLine editing={editing} of="setting" refused={wrong} onSave={() => void editing.save()} now={<p>{say(editing.saved)}</p>} />
    </>
  );
}

/** Where the runs of the group take attendance from: its own choice, or the company's. */
export function AttendanceCard({ settings, editing }: { settings: GroupSettings; editing: Editing<AttendanceSource | null> }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const company = settings.company_attendance_source;
  /** What the switch took away: turned on again it comes back. */
  const [before, setBefore] = useState<{ source: AttendanceSource | null } | null>(null);
  const say = (source: AttendanceSource | null) => (source ? t(`paySettings.sheet.value.${source}`) : t('paySettings.sheet.company', { value: t(`paySettings.sheet.value.${company}`) }));
  const title = t('paySettings.sheet.title');
  if (!settings.may_change) {
    return (
      <SettingsCard id="pay-group-attendance" title={title}>
        <FactStrips facts={[{ label: t('paySettings.sheet.source'), value: say(settings.attendance_source) }]} />
      </SettingsCard>
    );
  }
  const { value } = editing;
  // While it is saved they stay as they are and take nothing new: a locked one would lose the focus.
  const put = (next: AttendanceSource | null) => void editing.put(next);
  return (
    <SettingsCard id="pay-group-attendance" title={title}>
      <SwitchRow
        label={t('paySettings.sheet.include')}
        hint={t('paySettings.sheet.includeHint')}
        checked={(value ?? company) !== 'NONE'}
        disabled={false}
        // Turned on it has its choice of before; where that is not known it follows the company, unless the company itself takes nothing.
        onChange={(on) => {
          if (!on) setBefore({ source: value });
          put(!on ? 'NONE' : before && (before.source ?? company) !== 'NONE' ? before.source : company === 'NONE' ? 'CONFIRMED_SHEET' : null);
        }}
      />
      <ChoiceRow label={t('paySettings.sheet.source')} value={value ?? ''} disabled={false} onChange={(next) => put((next || null) as AttendanceSource | null)}>
        <option value="">{say(null)}</option>
        {SOURCES.map((source) => (
          <option key={source} value={source}>
            {say(source)}
          </option>
        ))}
      </ChoiceRow>
      <p className="text-sm text-muted-foreground">
        {value === null ? t('paySettings.sheet.followsAbout', { value: t(`paySettings.sheet.value.${company}`) }) : t('paySettings.sheet.ownAbout')}{' '}
        {value === null && (can(PERMISSION.settingsRead) || can(PERMISSION.timeShiftManage)) ? (
          <Link href={`/admin/settings/attendance?focus=${ATTENDANCE_SOURCE_KEY}`} className={linkClasses}>
            {t('paySettings.sheet.link')}
          </Link>
        ) : null}
      </p>
      <p className="text-sm text-muted-foreground">{t('paySettings.sheet.from')}</p>
      {editing.sending ? (
        <p role="status" className="text-sm text-muted-foreground">
          {t('paySettings.team.saving')}
        </p>
      ) : null}
      <SaveLine editing={editing} of="setting" atOnce onSave={() => void editing.save()} now={<p>{say(editing.saved)}</p>} />
    </SettingsCard>
  );
}

/** Whether, when and how the employees of the group get their payslips. */
export function SharingCard({ settings, editing }: { settings: GroupSettings; editing: Editing<Sharing> }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const mailId = useId();
  const byPayDay = settings.pay_day !== null;
  const after = (days: number | null) =>
    days === null ? t('paySettings.sharing.atLock') : days === 0 ? t(byPayDay ? 'paySettings.sharing.payDay' : 'paySettings.sharing.lockDay') : t('paySettings.sharing.days', { count: days });
  const facts = (sharing: Sharing) => [
    { label: t('paySettings.sharing.see'), value: t(sharing.enabled ? 'paySettings.sharing.yes' : 'paySettings.sharing.no') },
    ...(sharing.enabled
      ? [
          { label: t('paySettings.sharing.after'), value: after(sharing.share_after_days) },
          { label: t('paySettings.sharing.mailShort'), value: t(sharing.email ? 'paySettings.sharing.yes' : 'paySettings.sharing.no') },
        ]
      : []),
  ];
  const counted = t(byPayDay ? 'paySettings.sharing.fromPayDay' : 'paySettings.sharing.fromLock');
  const noMail = settings.email_ready ? null : (
    <InlineMessage tone="warning">
      {t('paySettings.sharing.mailOff')}{' '}
      {mayListRoute('/admin/email', can) ? (
        <Link href="/admin/email" className={linkClasses}>
          {t('paySettings.sharing.mailLink')}
        </Link>
      ) : null}
    </InlineMessage>
  );
  if (!settings.may_change) {
    const { payslip_sharing: sharing } = settings;
    return (
      <SettingsCard id="pay-group-sharing" title={t('paySettings.sharing.title')}>
        <FactStrips facts={facts(sharing)} />
        {sharing.enabled ? <p className="text-sm text-muted-foreground">{counted}</p> : null}
        {sharing.enabled && sharing.email ? noMail : null}
      </SettingsCard>
    );
  }
  const { value, saved, saving, change } = editing;
  const wrong = outOfRange(refusalOf(editing as Editing<unknown>), 'payslip_sharing.share_after_days') ? t('paySettings.sharing.range') : undefined;
  return (
    <SettingsCard id="pay-group-sharing" title={t('paySettings.sharing.title')}>
      <SwitchRow label={t('paySettings.sharing.enabled')} checked={value.enabled} disabled={saving} onChange={(enabled) => change({ ...value, enabled })} />
      {value.enabled !== saved.enabled ? (
        <InlineMessage tone="warning" role="status">
          {t(value.enabled ? 'paySettings.sharing.onEffect' : 'paySettings.sharing.offEffect')}
        </InlineMessage>
      ) : value.enabled ? null : (
        <p className="text-sm text-muted-foreground">{t('paySettings.sharing.isOff')}</p>
      )}
      {value.enabled ? (
        <>
          <ChoiceRow
            label={t('paySettings.sharing.after')}
            value={value.share_after_days === null ? '' : String(value.share_after_days)}
            disabled={saving}
            wrong={wrong}
            onChange={(next) => change({ ...value, share_after_days: next ? Number(next) : null })}
          >
            <option value="">{after(null)}</option>
            {SHARE_DAYS.map((days) => (
              <option key={days} value={days}>
                {after(days)}
              </option>
            ))}
          </ChoiceRow>
          <p className="text-sm text-muted-foreground">{counted}</p>
          {value.share_after_days !== saved.share_after_days ? <InlineMessage tone="info">{t('paySettings.sharing.daysEffect')}</InlineMessage> : null}
          <div className="flex items-start gap-2.5 text-sm">
            <span className="flex h-5 items-center max-md:h-11">
              <input
                id={mailId}
                type="checkbox"
                className="block size-4 accent-primary"
                aria-describedby={`${mailId}-hint`}
                checked={value.email}
                disabled={saving}
                onChange={(event) => change({ ...value, email: event.target.checked })}
              />
            </span>
            <div className="min-w-0">
              <label htmlFor={mailId} className="flex font-semibold max-md:min-h-11 max-md:items-center">
                {t('paySettings.sharing.mail')}
              </label>
              <p id={`${mailId}-hint`} className="text-muted-foreground">
                {t('paySettings.sharing.mailHint')}
              </p>
            </div>
          </div>
          {value.email ? noMail : null}
        </>
      ) : null}
      <SaveLine editing={editing} of="setting" refused={wrong} onSave={() => void editing.save()} now={<FactStrips facts={facts(saved)} />} />
    </SettingsCard>
  );
}
