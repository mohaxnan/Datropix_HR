import { PencilIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { ATTENDANCE_SOURCE_KEY, type SettingView } from '@/modules/settings/settingsModel';
import { sectionDef } from '@/modules/settings/settingsSections';
import { TIME_PATHS } from '@/modules/time/paths';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { mayReadSettings, useCompanySettings } from './companySettings';
import { ItemsTable, type ItemState, type ItemRow, RowSwitch } from './itemsUi';
import { lineNames, missingPunchNames } from './lineNames';
import { SettingSwitchDialog } from './SettingSwitchDialog';

const LATE = 'payroll.late_deduction';
const EARLY = 'payroll.early_leave_deduction';
const SHORT = 'payroll.short_hours_deduction';
const MISSING_PUNCH = 'payroll.missing_punch_deduction';
const DEDUCTS = 'MINUTE_RATE';

/** The deductions a company turns on: the setting, and the line of the payslip it makes. */
const SWITCHED = { LATE, EARLY_LEAVE: EARLY, SHORT_HOURS: SHORT } as const;
type Switched = keyof typeof SWITCHED;

/**
 * What the switch does, by where a run takes attendance from (server: `attendance::sheet::scope_of`, `payroll::attendance_month`,
 * the lock in `payroll::runs`). A confirmed sheet keeps the rule it was confirmed with, for all three kinds. Taken live, only
 * lateness is deducted, by the rule of now in every run that is not locked. Not readable for this reader: both cases are said.
 */
function effectsOf(t: ReturnType<typeof usePayrollTranslation>['t'], kind: Switched, on: boolean, source: unknown): string[] {
  const turn = (key: string) => t(`paySettings.items.turn.${key}`);
  const everyone = turn('everyone');
  if (source === 'CONFIRMED_SHEET') return [turn(on ? kind : 'offEffect.sheet'), everyone, turn('reach.sheet')];
  if (source === 'LIVE' && kind === 'LATE') return [turn(on ? kind : 'offEffect.live'), everyone, turn('reach.live')];
  if (source !== undefined) return [...(on ? [] : [turn('offEffect.nothing')]), t(kind === 'LATE' ? 'paySettings.items.waits.source' : 'paySettings.items.waits.sheet'), everyone];
  return [
    ...(on ? [turn(kind)] : []),
    everyone,
    turn(on ? 'reach.depends' : 'offEffect.depends'),
    `${turn('reach.ifSheet')} ${turn('reach.sheet')}`,
    ...(kind === 'LATE' ? [`${turn('reach.ifLive')} ${turn('reach.live')}`, turn('reach.ifNone')] : [turn('reach.ifOther')]),
  ];
}

/** The pencil of a row that is changed on another page: it leads to that setting. */
function EditLink({ href, name, label: own }: { href: string; name: string; /** Another word for where it leads. */ label?: string }) {
  const { t } = usePayrollTranslation();
  const label = own ?? t('paySettings.items.editSetting', { name });
  return (
    <Button asChild variant="ghost" size="icon" className="max-md:size-11">
      <Link href={href} title={label}>
        <PencilIcon aria-hidden="true" />
        <span className="sr-only">{label}</span>
      </Link>
    </Button>
  );
}

/** The amount comes from a formula of ours; its words say what it does. */
function Formula({ words }: { words: string }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      <span className="block">{t('paySettings.items.basis.FORMULA')}</span>
      <span className="block text-muted-foreground">{words}</span>
    </>
  );
}

/** It always counts: the law or the contract gives it, or a page of its own says when. Who turns nothing on or off here sees no switch. */
function LockedSwitch({ name }: { name: string }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.settingsUpdate) && !can(PERMISSION.payrollComponentManage)) return null;
  return <RowSwitch on label={t('paySettings.items.useLocked', { name })} />;
}

/** What attendance adds to a wage. */
export function AttendanceAdditions() {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const row: ItemRow = {
    key: 'OVERTIME',
    ...lineNames('OVERTIME'),
    state: 'on',
    basis: <Formula words={t('paySettings.items.basis.OVERTIME')} />,
    about: t('paySettings.items.what.OVERTIME'),
    actions: (
      <>
        {can(PERMISSION.timeAttendanceRead) ? <EditLink href={TIME_PATHS.policies} name={t('line.OVERTIME')} label={t('paySettings.items.openPolicy')} /> : null}
        <LockedSwitch name={t('line.OVERTIME')} />
      </>
    ),
  };
  return (
    <SettingsCard id="pay-attendance-additions" title={t('paySettings.items.fromAttendance')} about={t('paySettings.items.fromAttendanceAdds')}>
      <ItemsTable label={t('paySettings.items.fromAttendance')} rows={[row]} basis />
    </SettingsCard>
  );
}

/** What attendance, leave and violations take from a wage: each kind, whether it does today, and the switch where there is one. */
export function AttendanceDeductions() {
  return mayReadSettings(usePermissions().can, PERMISSION.timeShiftManage) ? <WithSettings /> : <Frame settings={[]} />;
}

function WithSettings() {
  const { t } = usePayrollTranslation();
  const { state, reload, setData } = useCompanySettings();
  const [asked, setAsked] = useState<{ kind: Switched; on: boolean } | null>(null);
  const [done, setDone] = useState<string | null>(null);
  if (state.status !== 'ready') {
    return (
      <Frame settings={null}>{state.status === 'loading' ? <LoadingState lines={5} /> : <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />}</Frame>
    );
  }
  const { settings } = state.data;
  const source = settings.find(({ key }) => key === ATTENDANCE_SOURCE_KEY)?.value;
  return (
    <>
      <Frame
        settings={settings}
        onSwitch={(kind, on) => {
          setDone(null);
          setAsked({ kind, on });
        }}
      >
        <div role="status" aria-live="polite">
          {done ? <InlineMessage tone="success">{done}</InlineMessage> : null}
        </div>
      </Frame>
      {asked ? (
        <SettingSwitchDialog
          title={t(asked.on ? 'paySettings.items.turn.on' : 'paySettings.items.turn.off', { name: t(`line.${asked.kind}`) })}
          warning={asked.on ? t('paySettings.items.turn.check') : undefined}
          effects={effectsOf(t, asked.kind, asked.on, source)}
          submitLabel={t(asked.on ? 'paySettings.items.turn.onAction' : 'paySettings.items.turn.offAction')}
          change={{ key: SWITCHED[asked.kind], value: asked.on ? DEDUCTS : 'NONE' }}
          seen={settings}
          onClose={() => setAsked(null)}
          onFresh={(fresh) => setData({ ...state.data, settings: fresh })}
          onSaved={(fresh) => {
            setData({ ...state.data, settings: fresh });
            setAsked(null);
            setDone(t(asked.on ? 'paySettings.items.turn.onDone' : 'paySettings.items.turn.offDone', { name: t(`line.${asked.kind}`) }));
          }}
        />
      ) : null}
    </>
  );
}

function Frame({
  settings,
  onSwitch,
  children,
}: {
  /** null = not read yet: only the frame; a setting that is missing in it is not for this reader. */
  settings: readonly SettingView[] | null;
  onSwitch?: (kind: Switched, on: boolean) => void;
  children?: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const attendance = sectionDef('ATTENDANCE');
  const settingOf = (key: string) => settings?.find((setting) => setting.key === key);
  const source = settingOf(ATTENDANCE_SOURCE_KEY)?.value;
  const edit = (key: string, name: string) => (attendance?.readCodes.some(can) ? <EditLink href={`${attendance.href}?focus=${key}`} name={name} /> : null);

  const wordsOf = (code: Parameters<typeof lineNames>[0]) => t(`paySettings.items.basis.${code}`, { defaultValue: '' });
  const row = (code: Parameters<typeof lineNames>[0], state: ItemState, actions?: ReactNode, note?: string): ItemRow => ({
    key: code,
    ...lineNames(code),
    state,
    basis: wordsOf(code) ? <Formula words={wordsOf(code)} /> : undefined,
    about: (
      <>
        <span className="block">{t(`paySettings.items.what.${code}`)}</span>
        {note ? <span className="mt-1 block font-medium">{note}</span> : null}
      </>
    ),
    actions,
  });

  function switched(kind: Switched): ItemRow {
    const setting = settingOf(SWITCHED[kind]);
    const on = setting?.value === DEDUCTS;
    // Turned on is not enough: early leave and short hours are taken only from the confirmed sheet, lateness from any source.
    const reaches = kind === 'LATE' ? source !== 'NONE' : source === 'CONFIRMED_SHEET';
    const name = t(`line.${kind}`);
    return row(
      kind,
      !setting || (on && source === undefined) ? 'unknown' : on && reaches ? 'on' : 'off',
      <>
        {edit(SWITCHED[kind], name)}
        {setting?.can_change && onSwitch ? <RowSwitch on={on} label={t('paySettings.items.use', { name })} onPress={() => onSwitch(kind, !on)} /> : null}
      </>,
      on && source !== undefined && !reaches ? t(kind === 'LATE' ? 'paySettings.items.waits.source' : 'paySettings.items.waits.sheet') : undefined,
    );
  }

  return (
    <SettingsCard id="pay-attendance-deductions" title={t('paySettings.items.fromAttendance')} about={t('paySettings.items.fromAttendanceTakes')}>
      {children}
      {settings ? (
        <ItemsTable
          label={t('paySettings.items.fromAttendance')}
          basis
          rows={[
            row('UNPAID_LEAVE', 'on', <LockedSwitch name={t('line.UNPAID_LEAVE')} />),
            row('SICK_LEAVE_REDUCED', 'on', <LockedSwitch name={t('line.SICK_LEAVE_REDUCED')} />),
            {
              key: 'MISSING_PUNCH',
              ...missingPunchNames,
              state: 'off',
              about: t('paySettings.items.what.MISSING_PUNCH'),
              actions: edit(MISSING_PUNCH, t('paySettings.items.missingPunch')),
            },
            switched('LATE'),
            switched('EARLY_LEAVE'),
            switched('SHORT_HOURS'),
            row('ABSENCE', source === undefined ? 'unknown' : source === 'NONE' ? 'off' : 'on', edit(ATTENDANCE_SOURCE_KEY, t('line.ABSENCE')), source === 'NONE' ? t('paySettings.items.waits.source') : undefined),
            row(
              'DISCIPLINARY_DEDUCTION',
              'on',
              <>
                {can(PERMISSION.disciplineRuleManage) ? <EditLink href="/discipline/table" name={t('line.DISCIPLINARY_DEDUCTION')} /> : null}
                <LockedSwitch name={t('line.DISCIPLINARY_DEDUCTION')} />
              </>,
            ),
          ]}
        />
      ) : null}
    </SettingsCard>
  );
}
