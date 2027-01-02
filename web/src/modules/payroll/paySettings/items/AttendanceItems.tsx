import { PencilIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingSpinner } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { InfoMark } from '@/components/ui/info-mark';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { ATTENDANCE_SOURCE_KEY, OVERTIME_DAY_KEY, type SettingView } from '@/modules/settings/settingsModel';
import { sectionDef } from '@/modules/settings/settingsSections';
import { TIME_PATHS } from '@/modules/time/paths';
import type { AttendanceItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { useSettingsGroup } from '../settingsGroup';
import { useServerSentence } from './AttendanceItemPage';
import { AttendanceSwitchDialog } from './AttendanceSwitchDialog';
import { type Said, SaidMessage } from './ItemsCard';
import { useAttendanceItems, useGroupSource } from './attendanceItemChanges';
import { SWITCHED, type Switched, deductsOf, isSwitched, ruleKeyOf } from './attendanceRules';
import { reachesNot, switchEffects } from './attendanceEffects';
import { mayReadSettings, useCompanySettings } from './companySettings';
import { type AttendanceCode, type AttendanceKind, attendanceItemHref, hasLongRule } from './itemPaths';
import { ItemsTable, type ItemState, type ItemRow, RowSwitch } from './itemsUi';
import { lineNames } from './lineNames';
import { SettingSwitchDialog } from './SettingSwitchDialog';

/**
 * What the switch does, by where a run takes attendance from (server: `attendance::sheet::scope_of`, `payroll::attendance_month`,
 * the lock in `payroll::runs`). A confirmed sheet keeps the rule it was confirmed with, for every kind. Taken live, only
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

/** It always counts: the law or the contract gives it, or a page of its own says when. Who turns nothing on or off here sees no switch. */
function LockedSwitch({ name }: { name: string }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.settingsUpdate) && !can(PERMISSION.payrollComponentManage)) return null;
  return <RowSwitch on label={t('paySettings.items.useLocked', { name })} />;
}

/** A deduction that was turned on is to be checked: there was no question before it. */
const turnedText = (t: ReturnType<typeof usePayrollTranslation>['t'], on: boolean, name: string, group?: string) =>
  [
    group ? t(on ? 'paySettings.items.groupSwitch.onDone' : 'paySettings.items.groupSwitch.offDone', { name, group }) : t(on ? 'paySettings.items.turn.onDone' : 'paySettings.items.turn.offDone', { name }),
    on ? t('paySettings.items.turn.checkAfter') : null,
  ]
    .filter(Boolean)
    .join(' ');

interface Scope {
  /** The pay group whose items are shown, and its name; empty: the company. */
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

/** What attendance adds to a wage: overtime, what its hour is priced from, and where the policy of its hours is. */
export function AttendanceAdditions(props: Scope) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const payroll = sectionDef('PAYROLL');
  return (
    <Frame
      {...props}
      kind="ADDITION"
      settings={[]}
      below={
        can(PERMISSION.timeAttendanceRead) && !payroll?.readCodes.some(can) ? undefined : <>
          {can(PERMISSION.timeAttendanceRead) ? null : <p>{t('paySettings.items.policyBy')}</p>}
          {payroll?.readCodes.some(can) ? (
            <Link href={`${payroll.href}?focus=${OVERTIME_DAY_KEY}`} className="inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
              {t('paySettings.items.hours')}
            </Link>
          ) : null}
        </>
      }
    />
  );
}

/** What attendance, leave and violations take from a wage: each kind, whether it does today, what it is priced from, and its switch. */
export function AttendanceDeductions(props: Scope) {
  return mayReadSettings(usePermissions().can, PERMISSION.timeShiftManage) ? <WithSettings {...props} /> : <Frame {...props} kind="DEDUCTION" settings={[]} />;
}

function WithSettings(props: Scope) {
  const { t } = usePayrollTranslation();
  const { state, reload, setData } = useCompanySettings();
  const [asked, setAsked] = useState<{ kind: Switched; on: boolean; idle: boolean } | null>(null);
  if (state.status !== 'ready') {
    return (
      <Frame {...props} kind="DEDUCTION" settings={null}>
        {state.status === 'loading' ? <LoadingSpinner /> : <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />}
      </Frame>
    );
  }
  const { settings } = state.data;
  const source = settings.find(({ key }) => key === ATTENDANCE_SOURCE_KEY)?.value;
  return (
    <>
      <Frame
        {...props}
        kind="DEDUCTION"
        settings={settings}
        turning={asked?.kind}
        onSwitch={(kind, on, idle) => {
          if (asked) return;
          props.onSaid(null);
          setAsked({ kind, on, idle });
        }}
      />
      {asked ? (
        <SettingSwitchDialog
          // Turned off, it is missing for everybody it is taken from: that is asked first.
          atOnce={asked.on || asked.idle}
          title={t(asked.on ? 'paySettings.items.turn.on' : 'paySettings.items.turn.off', { name: t(`line.${asked.kind}`) })}
          warning={asked.on ? t('paySettings.items.turn.check') : undefined}
          effects={effectsOf(t, asked.kind, asked.on, source)}
          submitLabel={t(asked.on ? 'paySettings.items.turn.onAction' : 'paySettings.items.turn.offAction')}
          change={{ key: SWITCHED[asked.kind], value: asked.on ? deductsOf(asked.kind) : 'NONE' }}
          seen={settings}
          onClose={() => setAsked(null)}
          onFresh={(fresh) => setData({ ...state.data, settings: fresh })}
          onSaved={(fresh) => {
            setData({ ...state.data, settings: fresh });
            setAsked(null);
            props.onSaid({ tone: 'success', text: turnedText(t, asked.on, t(`line.${asked.kind}`)), stay: asked.on || asked.idle });
          }}
        />
      ) : null}
    </>
  );
}

function Frame({
  kind,
  group,
  groupName,
  said,
  onSaid,
  returnTo,
  onGone,
  settings,
  onSwitch,
  turning,
  below,
  children,
}: Scope & {
  kind: AttendanceKind;
  /** null = not read yet: only the frame; a setting that is missing in it is not for this reader. */
  settings: readonly SettingView[] | null;
  /** The company's switch of a deduction that is a company setting. */
  onSwitch?: (kind: Switched, on: boolean, /** On, it does nothing today. */ idle: boolean) => void;
  /** The one whose switch is on its way. */
  turning?: Switched;
  /** Behind the mark beside the title. */
  below?: ReactNode;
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

  const { stay } = useSettingsGroup();
  // Back from the form of an item, the reader is where he was; a message takes the focus itself.
  const back = useRef(returnTo);
  useEffect(() => {
    if (!shown || !back.current) return;
    if (!said) document.querySelector<HTMLElement>(`[data-form-of="${back.current}"]`)?.focus();
    back.current = null;
  }, [shown, said]);

  const toSetting = (key: string | null, name: string) => (key && attendance?.readCodes.some(can) ? <EditLink href={`${attendance.href}?focus=${key}`} name={name} /> : null);
  /** The form of the item; who may not change it there still finds the page or the setting that decides when it counts. */
  const edit = (code: AttendanceCode, elsewhere?: ReactNode) => {
    const name = t(`line.${code}`);
    return mayChange && itemOf(code) ? <EditLink href={stay(attendanceItemHref(code, group))} formOf={code} name={name} label={`${t('paySettings.items.act.edit')}: ${name}`} /> : (elsewhere ?? toSetting(ruleKeyOf(code), name));
  };
  const basisOf = (code: AttendanceCode) => {
    const item = itemOf(code);
    // The formula stands on the form of the item.
    return t(item ? 'paySettings.items.basis.FORMULA' : `paySettings.items.basis.${code}`);
  };
  /** `notes`: why it does not do what its switch says. */
  const row = (code: AttendanceCode, state: ItemState, actions?: ReactNode, notes: ReadonlyArray<string | false | undefined> = []): ItemRow => {
    const item = itemOf(code);
    const own = group !== '' && item ? [item.enabled_inherited === false && t('paySettings.items.amount.ownSwitch'), !item.base_inherited && t('paySettings.items.amount.own')] : [];
    // Who can open the form reads the formula and the whole rule there.
    const ofForm = mayChange ? [] : [item && sentenceOf(item), hasLongRule(code) && t(`paySettings.items.amount.rulesAbout.${code}`)];
    return {
      key: code,
      ...lineNames(code),
      state,
      basis: basisOf(code),
      about: <bdi className="block wrap-anywhere whitespace-pre-line">{item?.description ?? t(`paySettings.items.what.${code}`)}</bdi>,
      more: { tone: notes.some(Boolean) ? 'warning' : 'info', lines: [...notes, ...own, ...ofForm].filter(Boolean) },
      actions,
    };
  };

  function switched(code: Switched | 'ABSENCE'): ItemRow {
    const item = itemOf(code);
    const setting = isSwitched(code) && !group ? settingOf(SWITCHED[code]) : undefined;
    const on = setting && isSwitched(code) ? setting.value === deductsOf(code) : item?.enabled;
    // Turned on is not enough; not known when the list could not be read.
    const idle = item?.has_effect === false;
    const name = t(`line.${code}`);
    const label = t('paySettings.items.use', { name });
    return row(
      code,
      on === undefined ? 'unknown' : !on || idle ? 'off' : item ? 'on' : 'unknown',
      <>
        {edit(code)}
        {item?.may_switch && mayChange ? (
          <RowSwitch
            on={item.enabled}
            busy={asked?.code === code}
            label={label}
            onPress={() => {
              if (asked) return;
              onSaid(null);
              setAsked(item);
            }}
          />
        ) : isSwitched(code) && setting?.can_change && onSwitch ? (
          <RowSwitch on={on === true} busy={turning === code} label={label} onPress={() => onSwitch(code, !on, idle)} />
        ) : null}
      </>,
      [on === true && idle && t(reachesNot(code)), on === true && idle && !group && t('paySettings.items.waits.groups')],
    );
  }

  return (
    <SettingsCard id={kind === 'ADDITION' ? 'pay-attendance-additions' : 'pay-attendance-deductions'} title={t('paySettings.items.fromAttendance')} mark={shown && below ? <InfoMark label={t('paySettings.items.more.info', { name: t('paySettings.items.fromAttendance') })}>{below}</InfoMark> : undefined} about={t(kind === 'ADDITION' ? 'paySettings.items.fromAttendanceAdds' : 'paySettings.items.fromAttendanceTakes')}>
      <SaidMessage said={said} />
      {children ?? (shown ? null : <LoadingSpinner />)}
      {shown && list.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          <p>{t(`paySettings.items.amount.failed.${kind}`)}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={list.reload}>
            {t('landing.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {shown ? (
        <ItemsTable
          label={t('paySettings.items.fromAttendance')}
          height={kind === 'DEDUCTION' ? 'short' : 'normal'}
          basis
          // Overtime is always on.
          state={kind === 'DEDUCTION'}
          rows={
            kind === 'ADDITION'
              ? [
                  row(
                    'OVERTIME',
                    'on',
                    <>
                      {edit('OVERTIME', can(PERMISSION.timeAttendanceRead) ? <EditLink href={TIME_PATHS.policies} name={t('line.OVERTIME')} label={t('paySettings.items.openPolicy')} /> : null)}
                      <LockedSwitch name={t('line.OVERTIME')} />
                    </>,
                    [itemOf('OVERTIME')?.whole_formula === true && !itemOf('OVERTIME')?.may_write_formula && t('paySettings.items.amount.whole.keptShort')],
                  ),
                ]
              : [
                  row('UNPAID_LEAVE', 'on', <>{edit('UNPAID_LEAVE')}<LockedSwitch name={t('line.UNPAID_LEAVE')} /></>),
                  row('SICK_LEAVE_REDUCED', 'on', <>{edit('SICK_LEAVE_REDUCED')}<LockedSwitch name={t('line.SICK_LEAVE_REDUCED')} /></>),
                  switched('MISSING_PUNCH'),
                  switched('LATE'),
                  switched('EARLY_LEAVE'),
                  switched('SHORT_HOURS'),
                  switched('ABSENCE'),
                  row(
                    'DISCIPLINARY_DEDUCTION',
                    'on',
                    <>
                      {edit('DISCIPLINARY_DEDUCTION', can(PERMISSION.disciplineRuleManage) ? <EditLink href="/discipline/table" name={t('line.DISCIPLINARY_DEDUCTION')} /> : null)}
                      <LockedSwitch name={t('line.DISCIPLINARY_DEDUCTION')} />
                    </>,
                  ),
                ]
          }
        />
      ) : null}
      {asked && (asked.pay_group_id ?? '') === group ? (
        <AttendanceSwitchDialog
          item={asked}
          atOnce={!asked.enabled || asked.has_effect === false}
          name={t(`line.${asked.code as Switched}`)}
          effects={switchEffects(t, { code: asked.code as Switched | 'ABSENCE', was: asked.enabled, on: !asked.enabled, group: group ? groupName : null, hasEffect: asked.has_effect, source })}
          formHref={stay(attendanceItemHref(asked.code as AttendanceCode, group))}
          onClose={() => setAsked(null)}
          onGone={() => {
            setAsked(null);
            onSaid({ tone: 'warning', text: t('paySettings.items.amount.gone') });
            onGone();
          }}
          onSaved={(item) => {
            setAsked(null);
            if (list.state.status === 'ready') list.setData({ ...list.state.data, items: list.state.data.items.map((one) => (one.code === item.code ? item : one)) });
            const name = t(`line.${item.code as Switched}`);
            onSaid({ tone: 'success', text: turnedText(t, item.enabled, name, group ? groupName : undefined), stay: !asked.enabled || asked.has_effect === false });
          }}
        />
      ) : null}
    </SettingsCard>
  );
}
