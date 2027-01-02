import { CircleCheckIcon, CircleMinusIcon, PencilIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { LeaveUnsaved } from '@/components/common/LeaveUnsaved';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { GroupCalcSettings } from '../calcSettings/CalculationSettingsPage';
import type { RestOfPage } from '../calcSettings/CalcSettingsForm';
import { FactStrips, SettingsCard } from '../paySettings/SettingsHead';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { RenameGroupDialog, SwitchGroupDialog } from './GroupDialogs';
import { AttendanceCard, PayDayRow, SharingCard } from './GroupSettingsCards';
import { CutoffRow } from './CutoffRow';
import { cutoffShown } from './cutoffModel';
import { CUTOFF, type GroupSettings, PAY_DAY, SHARING, SOURCE } from './groupSettingsModel';
import { payGroupsApi } from './payGroupsApi';
import { usePaidInSar } from './usePaidInSar';
import type { PayGroup } from './payGroupsModel';
import { Riyal, useGroupName } from './PayGroupUi';
import { LeaveQuestion } from './SaveLine';
import { useSavedPart } from './useSavedPart';

interface DataProps {
  group: PayGroup;
  runs: readonly PayrollRun[];
  entity: string;
  /** A dialog opens. */
  onOpen: () => void;
  onChanged: (after: PayGroup, message: string) => void;
}

/** The first part: the names and days of the group, its currency, where attendance comes from, its payslips, how a day's wage is calculated, and whether it is on. */
export function GroupData(props: DataProps) {
  const client = useApiClient();
  const groupId = props.group.id;
  const { state, reload, setData } = useApiLoad(() => payGroupsApi.settings(client, groupId), [client, groupId]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'ready') return <Settings {...props} settings={state.data} onSettings={setData} />;
  // The rest of the part does not depend on them.
  return <WithoutSettings {...props} below={<ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />} />;
}

function Settings({ settings, onSettings, ...props }: DataProps & { settings: GroupSettings; onSettings: (after: GroupSettings) => void }) {
  const { t } = usePayrollTranslation();
  /** While the button at the end saves: each part is sent in its turn, as it stood at the press. */
  const [saving, setSaving] = useState(false);
  const payDay = useSavedPart(PAY_DAY, settings, onSettings, saving);
  const cutoff = useSavedPart(CUTOFF, settings, onSettings, saving);
  const source = useSavedPart(SOURCE, settings, onSettings, saving);
  const sharing = useSavedPart(SHARING, settings, onSettings, saving);
  /** The day of the cut-off whose next months he saw: it is not saved before. */
  const [seen, setSeen] = useState<number | null | undefined>(undefined);
  const [calcUnsaved, setCalcUnsaved] = useState(false);
  const above = [
    { name: t('paySettings.cutoff.name'), editing: cutoff, ready: seen === cutoff.value },
    { name: t('paySettings.payDay.name'), editing: payDay, ready: true },
    { name: t('paySettings.sheet.title'), editing: source, ready: true },
    { name: t('paySettings.sharing.title'), editing: sharing, ready: true },
  ];
  const unsaved = above.filter(({ editing }) => editing.dirty);
  const guard = useLeaveGuard(unsaved.length > 0 || calcUnsaved, PAYROLL_PATHS.payGroups);

  /** One after the other: they have one version. What is not saved says why at its own place. */
  async function saveAbove() {
    let now = settings;
    const saved: string[] = [];
    setSaving(true);
    for (const { name, editing, ready } of unsaved) {
      if (!ready) continue;
      const came = await editing.saveAfter(now);
      now = came.now;
      if (came.done) saved.push(name);
    }
    setSaving(false);
    return saved;
  }
  return (
    <>
      <Cards
        {...props}
        payDay={
          <>
            {cutoffShown(settings) ? <CutoffRow settings={settings} editing={cutoff} seen={seen} onSeen={setSeen} onSettings={onSettings} /> : null}
            <PayDayRow settings={settings} editing={payDay} />
          </>
        }
        below={
          <>
            <AttendanceCard settings={settings} editing={source} />
            <SharingCard settings={settings} editing={sharing} />
          </>
        }
        rest={{ unsaved: unsaved.map(({ name }) => name), save: saveAbove }}
        onCalcUnsaved={setCalcUnsaved}
      />
      <LeaveQuestion guard={guard} />
    </>
  );
}

/** Only the calculation can be changed then. */
function WithoutSettings(props: DataProps & { below: ReactNode }) {
  const [unsaved, setUnsaved] = useState(false);
  return (
    <>
      <Cards {...props} onCalcUnsaved={setUnsaved} />
      <LeaveUnsaved when={unsaved} home={PAYROLL_PATHS.payGroups} />
    </>
  );
}

function Cards({ group, runs, entity, onOpen, onChanged, payDay, below, rest, onCalcUnsaved }: DataProps & { payDay?: ReactNode; /** What the group chooses for itself. */ below: ReactNode; /** What the button at the end saves with its own. */ rest?: RestOfPage; onCalcUnsaved?: (unsaved: boolean) => void }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const mayManage = usePermissions().can(PERMISSION.payrollRunManage);
  const [task, setTask] = useState<'rename' | 'switch' | null>(null);
  // A trial run holds no month and pays nobody: it says nothing about when a change counts.
  const latest = runs.filter((run) => !run.is_trial).reduce<PayrollRun | null>((last, run) => (last && last.month >= run.month ? last : run), null);

  function open(next: 'rename' | 'switch') {
    onOpen();
    setTask(next);
  }
  function saved(after: PayGroup, message: string) {
    setTask(null);
    onChanged(after, message);
  }

  return (
    <div className="flex flex-col gap-7">
      <SettingsCard
        id="pay-group-info"
        title={t('paySettings.data.title')}
        action={
          mayManage ? (
            <Button type="button" variant="outline" className="max-md:h-11" onClick={() => open('rename')}>
              <PencilIcon aria-hidden="true" />
              {t('groups.rename')}
            </Button>
          ) : null
        }
      >
        <FactStrips
          facts={[
            { label: t('paySettings.data.name'), value: <bdi>{group.name_ar}</bdi> },
            { label: t('groups.form.nameEn'), value: group.name_en ? <bdi lang="en">{group.name_en}</bdi> : <span className="font-normal text-muted-foreground">{t('groups.noEnglish')}</span> },
            // Not named to who may not read the legal entities.
            ...(entity === '—' ? [] : [{ label: t('groups.form.entity'), value: <bdi>{entity}</bdi> }]),
          ]}
        />
        <p className="text-sm text-muted-foreground">{t('paySettings.data.nameEffect')}</p>
        {payDay}
      </SettingsCard>

      <CurrencyCard />
      {below}
      <GroupCalcSettings groupId={group.id} latest={latest} rest={rest} onUnsaved={onCalcUnsaved} />

      <SettingsCard
        id="pay-group-state"
        title={t('paySettings.data.state')}
        action={
          group.active ? (
            <Badge tone="success" icon={CircleCheckIcon}>
              {t('groups.on')}
            </Badge>
          ) : (
            <Badge tone="muted" icon={CircleMinusIcon}>
              {t('groups.off')}
            </Badge>
          )
        }
      >
        <div className="flex flex-wrap items-center justify-between gap-3 text-sm">
          <p className="min-w-0 grow basis-60 text-muted-foreground">{t(group.is_default ? 'groups.defaultHint' : group.active ? 'groups.switch.offAbout' : 'groups.offHint')}</p>
          {/* The default group is always on (409 DEFAULT_GROUP): the switch is not offered for it. */}
          {mayManage && !group.is_default ? (
            <Button type="button" variant="outline" className="max-md:h-11" onClick={() => open('switch')}>
              {t(group.active ? 'groups.switch.confirmOff' : 'groups.switch.confirmOn')}
            </Button>
          ) : null}
        </div>
      </SettingsCard>

      {task === 'rename' ? (
        <RenameGroupDialog group={group} onClose={() => setTask(null)} onSaved={(after) => saved(after, t('groups.done.renamed', { name: groupName(after) }))} />
      ) : task === 'switch' ? (
        <SwitchGroupDialog group={group} onClose={() => setTask(null)} onSaved={(after) => saved(after, t(after.active ? 'groups.done.on' : 'groups.done.off', { name: groupName(after) }))} />
      ) : null}
    </div>
  );
}

/** The currency is one for the whole company, so it is read here and never chosen for a group. */
function CurrencyCard() {
  const { t } = usePayrollTranslation();
  if (!usePaidInSar()) return null;
  return (
    <SettingsCard id="pay-group-currency" title={t('paySettings.currency.title')} action={<Riyal />}>
      <p className="text-sm text-muted-foreground">{t('paySettings.currency.about')}</p>
    </SettingsCard>
  );
}
