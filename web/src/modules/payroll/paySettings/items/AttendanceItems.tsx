import { PencilIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { ATTENDANCE_SOURCE_KEY, OVERTIME_DAY_KEY, type SettingView } from '@/modules/settings/settingsModel';
import { sectionDef } from '@/modules/settings/settingsSections';
import { TIME_PATHS } from '@/modules/time/paths';
import type { AttendanceItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { useServerSentence } from './AttendanceItemPage';
import { AttendanceSwitchDialog } from './AttendanceSwitchDialog';
import { type Said, SaidMessage } from './ItemsCard';
import { useAttendanceItems, useGroupSource } from './attendanceItemChanges';
import { DEDUCTS, MISSING_PUNCH_KEY, SWITCHED, type Switched, isSwitched, ruleKeyOf } from './attendanceRules';
import { mayReadSettings, useCompanySettings } from './companySettings';
import { type AttendanceCode, attendanceItemHref } from './itemPaths';
import { ItemsTable, type ItemState, type ItemRow, RowSwitch } from './itemsUi';
import { lineNames, missingPunchNames } from './lineNames';
import { SettingSwitchDialog } from './SettingSwitchDialog';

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

/** The pencil of a row that is changed on another page: it leads to that setting, or to the form of the item. */
function EditLink({ href, name, label: own, formOf }: { href: string; name: string; /** Another word for where it leads. */ label?: string; /** It opens the form of this item, and has the focus again after it. */ formOf?: string }) {
  const { t } = usePayrollTranslation();
  const label = own ?? t('paySettings.items.editSetting', { name });
  return (
    <Button asChild variant="ghost" size="icon" className="max-md:size-11">
      <Link href={href} title={label} data-form-of={formOf}>
        <PencilIcon aria-hidden="true" />
        <span className="sr-only">{label}</span>
      </Link>
    </Button>
  );
}

/** The amount comes from a formula that can be changed here. `from`: whose it is. */
function Formula({ words, from }: { words: string; from?: string }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      <span className="block">{t('paySettings.items.basis.FORMULA')}</span>
      <span className="block text-muted-foreground">{words}</span>
      {from ? <span className="block font-medium">{from}</span> : null}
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
  const mayReadPolicy = can(PERMISSION.timeAttendanceRead);
  const payroll = sectionDef('PAYROLL');
  const row: ItemRow = {
    key: 'OVERTIME',
    ...lineNames('OVERTIME'),
    state: 'on',
    basis: t('paySettings.items.basis.OVERTIME'),
    about: t('paySettings.items.what.OVERTIME'),
    actions: (
      <>
        {mayReadPolicy ? <EditLink href={TIME_PATHS.policies} name={t('line.OVERTIME')} label={t('paySettings.items.openPolicy')} /> : null}
        <LockedSwitch name={t('line.OVERTIME')} />
      </>
    ),
  };
  return (
    <SettingsCard id="pay-attendance-additions" title={t('paySettings.items.fromAttendance')} about={t('paySettings.items.fromAttendanceAdds')}>
      <ItemsTable label={t('paySettings.items.fromAttendance')} rows={[row]} basis />
      {mayReadPolicy ? null : <p className="text-sm text-muted-foreground">{t('paySettings.items.policyBy')}</p>}
      {payroll?.readCodes.some(can) ? (
        <Link href={`${payroll.href}?focus=${OVERTIME_DAY_KEY}`} className="inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
          {t('paySettings.items.hours')}
        </Link>
      ) : null}
    </SettingsCard>
  );
}

interface Scope {
  /** The pay group whose deductions are shown, and its name; empty: the company. */
  group: string;
  groupName: string;
  /** How the last change ended, here or on the form of an item. */
  said: Said | null;
  onSaid: (said: Said | null) => void;
  /** The item whose form was left: its pencil has the focus again. */
  returnTo: string | null;
  /** The pay group is not there any more. */
  onGone: () => void;
}

/** What attendance, leave and violations take from a wage: each kind, whether it does today, what it is priced from, and its switch. */
export function AttendanceDeductions(props: Scope) {
  return mayReadSettings(usePermissions().can, PERMISSION.timeShiftManage) ? <WithSettings {...props} /> : <Frame {...props} settings={[]} />;
}

function WithSettings(props: Scope) {
  const { t } = usePayrollTranslation();
  const { state, reload, setData } = useCompanySettings();
  const [asked, setAsked] = useState<{ kind: Switched; on: boolean } | null>(null);
  if (state.status !== 'ready') {
    return (
      <Frame {...props} settings={null}>
        {state.status === 'loading' ? <LoadingState lines={5} /> : <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />}
      </Frame>
    );
  }
  const { settings } = state.data;
  const source = settings.find(({ key }) => key === ATTENDANCE_SOURCE_KEY)?.value;
  return (
    <>
      <Frame
        {...props}
        settings={settings}
        onSwitch={(kind, on) => {
          props.onSaid(null);
          setAsked({ kind, on });
        }}
      />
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
            props.onSaid({ tone: 'success', text: t(asked.on ? 'paySettings.items.turn.onDone' : 'paySettings.items.turn.offDone', { name: t(`line.${asked.kind}`) }) });
          }}
        />
      ) : null}
    </>
  );
}

function Frame({
  group,
  groupName,
  said,
  onSaid,
  returnTo,
  onGone,
  settings,
  onSwitch,
  children,
}: Scope & {
  /** null = not read yet: only the frame; a setting that is missing in it is not for this reader. */
  settings: readonly SettingView[] | null;
  /** The company's switch of a deduction that is a company setting. */
  onSwitch?: (kind: Switched, on: boolean) => void;
  children?: ReactNode;
}) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const sentenceOf = useServerSentence();
  const list = useAttendanceItems(group);
  const groupSource = useGroupSource(group);
  const [asked, setAsked] = useState<AttendanceItem | null>(null);
  const attendance = sectionDef('ATTENDANCE');
  const mayChange = can(PERMISSION.payrollComponentManage);
  const settingOf = (key: string) => settings?.find((setting) => setting.key === key);
  const source = group ? groupSource : settingOf(ATTENDANCE_SOURCE_KEY)?.value;
  const itemOf = (code: string) => (list.state.status === 'ready' ? list.state.data.items.find((one) => one.code === code) : undefined);
  const shown = settings !== null && list.state.status !== 'loading';

  // Back from the form of an item, the reader is where he was; a message takes the focus itself.
  const back = useRef(returnTo);
  useEffect(() => {
    if (!shown || !back.current) return;
    if (!said) document.querySelector<HTMLElement>(`[data-form-of="${back.current}"]`)?.focus();
    back.current = null;
  }, [shown, said]);

  const toSetting = (key: string | null, name: string) => (key && attendance?.readCodes.some(can) ? <EditLink href={`${attendance.href}?focus=${key}`} name={name} /> : null);
  /** The form of the item; who may not change it there still finds the setting of attendance. */
  const edit = (code: AttendanceCode) => {
    const name = t(`line.${code}`);
    return mayChange && itemOf(code) ? <EditLink href={attendanceItemHref(code, group)} formOf={code} name={name} label={`${t('paySettings.items.act.edit')}: ${name}`} /> : toSetting(ruleKeyOf(code), name);
  };
  const basisOf = (code: AttendanceCode | 'DISCIPLINARY_DEDUCTION') => {
    const item = itemOf(code);
    return item ? <Formula words={sentenceOf(item)} from={group && !item.base_inherited ? t('paySettings.items.amount.own') : undefined} /> : t(`paySettings.items.basis.${code}`);
  };
  const row = (code: AttendanceCode | 'DISCIPLINARY_DEDUCTION', state: ItemState, actions?: ReactNode, notes: ReadonlyArray<string | false | undefined> = []): ItemRow => ({
    key: code,
    ...lineNames(code),
    state,
    basis: basisOf(code),
    about: (
      <>
        <span className="block">{t(`paySettings.items.what.${code}`)}</span>
        {notes.map((note) => (note ? <span key={note} className="mt-1 block font-medium">{note}</span> : null))}
      </>
    ),
    actions,
  });

  function switched(code: Switched | 'ABSENCE'): ItemRow {
    const item = itemOf(code);
    const setting = isSwitched(code) && !group ? settingOf(SWITCHED[code]) : undefined;
    const on = setting ? setting.value === DEDUCTS : item?.enabled;
    // Turned on is not enough: early leave and short hours are taken only from the confirmed sheet, the others from any source.
    const reaches = code === 'LATE' || code === 'ABSENCE' ? source !== 'NONE' : source === 'CONFIRMED_SHEET';
    const name = t(`line.${code}`);
    const label = t('paySettings.items.use', { name });
    return row(
      code,
      on === undefined ? 'unknown' : !on ? 'off' : source === undefined ? 'unknown' : reaches ? 'on' : 'off',
      <>
        {edit(code)}
        {item?.may_switch && mayChange ? (
          <RowSwitch
            on={item.enabled}
            label={label}
            onPress={() => {
              onSaid(null);
              setAsked(item);
            }}
          />
        ) : isSwitched(code) && setting?.can_change && onSwitch ? (
          <RowSwitch on={on === true} label={label} onPress={() => onSwitch(code, !on)} />
        ) : null}
      </>,
      [group !== '' && item?.enabled_inherited === false && t('paySettings.items.amount.ownSwitch'), on === true && source !== undefined && !reaches && t(reachesNot(code))],
    );
  }
  const reachesNot = (code: Switched | 'ABSENCE') => (code === 'LATE' || code === 'ABSENCE' ? 'paySettings.items.waits.source' : 'paySettings.items.waits.sheet');

  /** What the switch of a pay group does, or that of absence. */
  function effectsHere({ code, enabled }: AttendanceItem): string[] {
    const kind = code as Switched | 'ABSENCE';
    const idle = source !== undefined && (kind === 'LATE' || kind === 'ABSENCE' ? source === 'NONE' : source !== 'CONFIRMED_SHEET');
    return [
      t(enabled ? 'paySettings.items.turn.offEffect.stays' : `paySettings.items.turn.${kind}`),
      ...(idle ? [t(reachesNot(kind))] : []),
      group ? t('paySettings.items.turn.onlyGroup', { group: groupName }) : t('paySettings.items.turn.everyone'),
      ...(group && isSwitched(kind) ? [t('paySettings.items.turn.onlyGroupSheet')] : []),
      t('paySettings.items.turn.reach.runs'),
    ];
  }

  return (
    <SettingsCard id="pay-attendance-deductions" title={t('paySettings.items.fromAttendance')} about={t('paySettings.items.fromAttendanceTakes')}>
      <SaidMessage said={said} />
      {children ?? (shown ? null : <LoadingState lines={5} />)}
      {shown && list.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          <p>{t('paySettings.items.amount.failed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={list.reload}>
            {t('landing.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {shown ? (
        <ItemsTable
          label={t('paySettings.items.fromAttendance')}
          basis
          rows={[
            row('UNPAID_LEAVE', 'on', <>{edit('UNPAID_LEAVE')}<LockedSwitch name={t('line.UNPAID_LEAVE')} /></>),
            row('SICK_LEAVE_REDUCED', 'on', <>{edit('SICK_LEAVE_REDUCED')}<LockedSwitch name={t('line.SICK_LEAVE_REDUCED')} /></>),
            {
              key: 'MISSING_PUNCH',
              ...missingPunchNames,
              state: 'off',
              about: t('paySettings.items.what.MISSING_PUNCH'),
              actions: toSetting(MISSING_PUNCH_KEY, t('paySettings.items.missingPunch')),
            },
            switched('LATE'),
            switched('EARLY_LEAVE'),
            switched('SHORT_HOURS'),
            switched('ABSENCE'),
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
      {asked ? (
        <AttendanceSwitchDialog
          item={asked}
          name={t(`line.${asked.code as Switched}`)}
          effects={effectsHere(asked)}
          onClose={() => setAsked(null)}
          onGone={() => {
            setAsked(null);
            onSaid({ tone: 'warning', text: t('paySettings.items.amount.gone') });
            onGone();
          }}
          onSaved={(item) => {
            setAsked(null);
            if (list.state.status === 'ready') list.setData({ ...list.state.data, items: list.state.data.items.map((one) => (one.code === item.code ? item : one)) });
            onSaid({ tone: 'success', text: t(item.enabled ? 'paySettings.items.turn.onDone' : 'paySettings.items.turn.offDone', { name: t(`line.${item.code as Switched}`) }) });
          }}
        />
      ) : null}
    </SettingsCard>
  );
}
