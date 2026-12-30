import { CircleCheckIcon, CircleMinusIcon, PencilIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { ATTENDANCE_SOURCE_KEY } from '@/modules/settings/settingsModel';
import { GroupCalcSettings } from '../calcSettings/CalculationSettingsPage';
import { FactStrips, SettingsCard } from '../paySettings/SettingsHead';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { RenameGroupDialog, SwitchGroupDialog } from './GroupDialogs';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';

/** The first part: the names and the state of the group, where attendance comes from, and how a day's wage is calculated. */
export function GroupData({ group, runs, entity, onOpen, onChanged }: { group: PayGroup; runs: readonly PayrollRun[]; entity: string; /** A dialog opens. */ onOpen: () => void; onChanged: (after: PayGroup, message: string) => void }) {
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

      <CompanyFacts />
      <GroupCalcSettings groupId={group.id} latest={latest} />

      {task === 'rename' ? (
        <RenameGroupDialog group={group} onClose={() => setTask(null)} onSaved={(after) => saved(after, t('groups.done.renamed', { name: groupName(after) }))} />
      ) : task === 'switch' ? (
        <SwitchGroupDialog group={group} onClose={() => setTask(null)} onSaved={(after) => saved(after, t(after.active ? 'groups.done.on' : 'groups.done.off', { name: groupName(after) }))} />
      ) : null}
    </div>
  );
}

const SOURCES: readonly unknown[] = ['CONFIRMED_SHEET', 'LIVE', 'NONE'];

/** What the runs of every group share: settings of the whole company, so they are read here and changed on their own page. */
function CompanyFacts() {
  const { can } = usePermissions();
  return can(PERMISSION.settingsRead) || can(PERMISSION.timeShiftManage) ? <CompanyCards /> : null;
}

function CompanyCards() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => client.GET('/v1/tenancy/settings'), [client]);
  const valueOf = (key: string) => (state.status === 'ready' ? state.data.settings.find((one) => one.key === key)?.value : undefined);
  const currency = valueOf('general.currency');
  const source = valueOf(ATTENDANCE_SOURCE_KEY);
  // Not read, or a value this page has no words for: the page of the setting tells it.
  return (
    <>
      {currency === 'SAR' ? (
        <SettingsCard id="pay-group-currency" title={t('paySettings.currency.title')}>
          <FactStrips facts={[{ label: t('paySettings.currency.name'), value: t('paySettings.currency.SAR') }]} />
          <p className="text-sm text-muted-foreground">{t('paySettings.currency.about')}</p>
        </SettingsCard>
      ) : null}
      {SOURCES.includes(source) ? (
        <SettingsCard id="pay-group-attendance" title={t('paySettings.sheet.title')}>
          <FactStrips facts={[{ label: t('paySettings.sheet.source'), value: t(`paySettings.sheet.value.${String(source)}`) }]} />
          <p className="text-sm text-muted-foreground">
            {t('paySettings.sheet.about')}{' '}
            <Link href={`/admin/settings/attendance?focus=${ATTENDANCE_SOURCE_KEY}`} className="text-foreground underline underline-offset-4 hover:no-underline">
              {t('paySettings.sheet.link')}
            </Link>
          </p>
        </SettingsCard>
      ) : null}
    </>
  );
}
