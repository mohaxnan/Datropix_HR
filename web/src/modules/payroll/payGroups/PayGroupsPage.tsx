import { BanknoteIcon, CircleMinusIcon, PlusIcon, SettingsIcon, UsersIcon } from 'lucide-react';
import { useEffect } from 'react';
import { Link, navigate } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { monthOf } from '@/modules/leave/leaveModel';
import { useGroupPeople } from '../landing/landingData';
import { RolesGate, useGroupRights } from '../groupRights';
import { EntitiesFailure, useRowName } from '../landing/parts';
import { SettingsHead } from '../paySettings/SettingsHead';
import { PAYROLL_PATHS } from '../paths';
import { useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type PayGroup, groupsOf } from './payGroupsModel';
import { usePayGroups } from './PayGroupUi';
import { usePaidInSar } from './usePaidInSar';
import '@/modules/payroll/words/settings';
import '@/modules/payroll/words/work';

/**
 * `/payroll/pay-groups` — the first page of the payroll settings (T-0280 S1): a card for each pay group (T-0250 S1) with
 * how many people it pays this month and the way to its settings; a payroll manager of a group finds his groups. With one group alone its page opens at once. Under them the settings that hold for all groups.
 */
export function PayGroupsPage() {
  return (
    <RolesGate needsRole>
      <Groups />
    </RolesGate>
  );
}

function Groups() {
  const { t } = usePayrollTranslation();
  const mayManage = usePermissions().can(PERMISSION.payrollRunManage);
  const entities = useLegalEntities();
  const { load, groups } = usePayGroups();
  const nameOf = useRowName(entities, groups);
  const month = monthOf(useTodayCivilDate());
  const { people, failed } = useGroupPeople(month);
  const inSar = usePaidInSar();
  // There is nothing to choose between: its page has what this one would show besides.
  const only = load.state.status === 'ready' && groups.length === 1 ? groups[0]!.id : null;
  useEffect(() => {
    if (only) navigate(PAYROLL_PATHS.payGroup(only), { replace: true });
  }, [only]);

  // Every legal entity has its section; a group of an entity the list above does not hold is still shown.
  const entityIds = [...new Set([...entities.list.map(({ id }) => id), ...groups.map((group) => group.legal_entity_id)])];
  const waiting = only !== null || load.state.status === 'loading' || entities.load.state.status === 'loading';
  const several = entityIds.length > 1;
  // Whoever may not read the legal entities finds his groups in one list: there is no name to part them by.
  const { byRole } = useGroupRights();
  const unnamed = byRole && entities.load.state.status === 'ready' && entities.list.length === 0;
  const sections = unnamed ? [{ id: 'mine', name: t('paySettings.menu.groups'), own: groups }] : entityIds.map((id) => ({ id, name: entities.name(id), own: groupsOf(groups, id) }));

  return (
    <>
      <SettingsHead
        first
        title={t('paySettings.menu.groups')}
        actions={
          mayManage && load.state.status === 'ready' && entityIds.length > 0 ? <NewGroupButton /> : null
        }
      />
      {load.state.status === 'failed' ? (
        <ApiFailureState failure={load.state.failure} onRetry={load.reload} />
      ) : waiting ? (
        <LoadingState lines={6} />
      ) : entityIds.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('groups.emptyTitle')} description={t('groups.empty')} />
      ) : (
        <>
          <EntitiesFailure entities={entities} />
          <div className="flex flex-col gap-8">
            {sections.map(({ id, name, own }) => (
                <section key={id} aria-labelledby={`pay-groups-${id}`}>
                  <h2 id={`pay-groups-${id}`} className={several && !unnamed ? 'mb-3 text-lg font-semibold wrap-anywhere' : 'sr-only'}>
                    {name}
                  </h2>
                  {own.length === 0 ? (
                    <p className="text-sm text-muted-foreground">{t('groups.noneYet')}</p>
                  ) : (
                    <ul className="grid max-w-242 gap-5 sm:grid-cols-2 xl:grid-cols-3">
                      {own.map((group) => (
                        <GroupCard key={group.id} group={group} name={nameOf(group).name} people={people?.get(group.id) ?? null} asked={people !== null} failed={failed} inSar={inSar} />
                      ))}
                    </ul>
                  )}
                </section>
            ))}
            {byRole ? null : <EveryGroupCard />}
          </div>
        </>
      )}
    </>
  );
}

/** What holds for every group without a setting of its own. */
export function EveryGroupCard() {
  const { t } = usePayrollTranslation();
  return (
    <section aria-labelledby="pay-groups-all" className="max-w-160 rounded-card border border-border bg-card px-5 py-4">
      <h2 id="pay-groups-all" className="font-semibold">
        {t('paySettings.cards.company')}
      </h2>
      <p className="mt-1 text-sm text-muted-foreground">{t('paySettings.cards.companyAbout')}</p>
      <Link href={PAYROLL_PATHS.calculationSettings} className="mt-1 inline-flex items-center text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
        {t('calc.companyLink')}
      </Link>
    </section>
  );
}

/** The way to a new pay group. */
export function NewGroupButton() {
  const { t } = usePayrollTranslation();
  return (
    <Button asChild className="max-md:h-11">
      <Link href={PAYROLL_PATHS.newGroup}>
        <PlusIcon aria-hidden="true" />
        {t('groups.new')}
      </Link>
    </Button>
  );
}

function GroupCard({
  group,
  name,
  people,
  asked,
  failed,
  inSar,
}: {
  group: PayGroup;
  /** As the list of runs names it: a main group nobody renamed by its legal entity (q976-13). */
  name: string;
  /** How many people the group pays this month; null = not read, or the server does not count this group. */
  people: number | null;
  /** The numbers are here. */
  asked: boolean;
  failed: boolean;
  /** The currency is known. */
  inSar: boolean;
}) {
  const { t } = usePayrollTranslation();
  const main = t('paySettings.cards.main');
  const besides = group.is_default && name !== main ? main : null;
  return (
    <li className="flex flex-col gap-2 rounded-card border border-border bg-card p-3.5">
      <div className="flex min-h-22 flex-col items-center justify-center gap-1 rounded-card bg-muted px-3 py-5 text-center">
        <h3 className="font-semibold wrap-anywhere">
          <bdi>{name}</bdi>
        </h3>
        {besides ? <p className="text-control text-muted-foreground">{besides}</p> : null}
        {group.active ? null : (
          <Badge tone="muted" icon={CircleMinusIcon}>
            {t('groups.off')}
          </Badge>
        )}
      </div>
      <dl className="px-1 text-sm">
        <div className="flex min-h-9 items-center justify-between gap-3">
          <dt className="flex items-center gap-2.5 text-muted-foreground">
            <UsersIcon className="size-4.5" aria-hidden="true" />
            {t('paySettings.cards.people')}
          </dt>
          <dd className="tabular-nums">{people !== null ? people : failed ? t('paySettings.cards.unread') : asked ? t('paySettings.cards.notCounted') : '…'}</dd>
        </div>
        {inSar ? (
          <div className="flex min-h-9 items-center justify-between gap-3">
            <dt className="flex items-center gap-2.5 text-muted-foreground">
              <BanknoteIcon className="size-4.5" aria-hidden="true" />
              {t('paySettings.currency.name')}
            </dt>
            <dd className="flex items-center gap-1.5">
              <span aria-hidden="true">{'\u{1F1F8}\u{1F1E6}'}</span>
              {t('common.sar')}
            </dd>
          </div>
        ) : null}
      </dl>
      <Button asChild variant="outline" className="mt-auto w-full max-md:h-11">
        <Link href={PAYROLL_PATHS.payGroup(group.id)}>
          <SettingsIcon aria-hidden="true" />
          {t('paySettings.cards.settings')} <span className="sr-only">{name}</span>
        </Link>
      </Button>
    </li>
  );
}
