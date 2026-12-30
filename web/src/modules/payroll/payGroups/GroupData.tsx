import { CircleCheckIcon, CircleMinusIcon, PencilIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { GroupCalcSettings } from '../calcSettings/CalculationSettingsPage';
import { FactStrips, SettingsCard } from '../paySettings/SettingsHead';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { RenameGroupDialog, SwitchGroupDialog } from './GroupDialogs';
import { AttendanceCard, PayDayRow, SharingCard } from './GroupSettingsCards';
import { type GroupSettings, PAY_DAY, SHARING, SOURCE } from './groupSettingsModel';
import { payGroupsApi } from './payGroupsApi';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';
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

/** The first part: the names, the pay day and the state of the group, where attendance comes from, its payslips, and how a day's wage is calculated. */
export function GroupData(props: DataProps) {
  const client = useApiClient();
  const groupId = props.group.id;
  const { state, reload, setData } = useApiLoad(() => payGroupsApi.settings(client, groupId), [client, groupId]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'ready') return <Settings {...props} settings={state.data} onSettings={setData} />;
  // The rest of the part does not depend on them.
  return <Cards {...props} below={<ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />} />;
}

function Settings({ settings, onSettings, ...props }: DataProps & { settings: GroupSettings; onSettings: (after: GroupSettings) => void }) {
  const payDay = useSavedPart(PAY_DAY, settings, onSettings);
  const source = useSavedPart(SOURCE, settings, onSettings);
  const sharing = useSavedPart(SHARING, settings, onSettings);
  const guard = useLeaveGuard(payDay.dirty || source.dirty || sharing.dirty, PAYROLL_PATHS.payGroups);
  return (
    <>
      <Cards
        {...props}
        payDay={<PayDayRow settings={settings} editing={payDay} />}
        below={
          <>
            <AttendanceCard settings={settings} editing={source} />
            <SharingCard settings={settings} editing={sharing} />
          </>
        }
      />
      <LeaveQuestion guard={guard} />
    </>
  );
}

function Cards({ group, runs, entity, onOpen, onChanged, payDay, below }: DataProps & { payDay?: ReactNode; /** What the group chooses for itself. */ below: ReactNode }) {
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

      <CurrencyCard />
      {below}
      <GroupCalcSettings groupId={group.id} latest={latest} />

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
  const { can } = usePermissions();
  return can(PERMISSION.settingsRead) || can(PERMISSION.timeShiftManage) ? <Currency /> : null;
}

function Currency() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => client.GET('/v1/tenancy/settings'), [client]);
  // Not read, or a currency this page has no words for: the page of the setting tells it.
  if (state.status !== 'ready' || state.data.settings.find(({ key }) => key === 'general.currency')?.value !== 'SAR') return null;
  return (
    <SettingsCard id="pay-group-currency" title={t('paySettings.currency.title')}>
      <FactStrips facts={[{ label: t('paySettings.currency.name'), value: t('paySettings.currency.SAR') }]} />
      <p className="text-sm text-muted-foreground">{t('paySettings.currency.about')}</p>
    </SettingsCard>
  );
}
