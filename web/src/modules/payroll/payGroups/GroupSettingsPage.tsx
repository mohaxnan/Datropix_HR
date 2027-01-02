import { SearchXIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Link, useLocationSearch, usePathname } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
import { useCurrentInView } from '@/lib/useCurrentInView';
import { cn } from '@/lib/utils';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { sectionDef } from '@/modules/settings/settingsSections';
import { RolesGate, useGroupRights } from '../groupRights';
import { type LandingData, useLandingData } from '../landing/landingData';
import { useRowName } from '../landing/parts';
import { SettingsHead } from '../paySettings/SettingsHead';
import { PAYROLL_PATHS, PAY_GROUP_PARTS, type PayGroupPart, readPayGroupPart, readPayGroupPath } from '../paths';
import { useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { GroupCalc, calcLinks } from './GroupCalc';
import { GroupData } from './GroupData';
import { GroupPeople } from './GroupPeople';
import { GroupTeam } from './GroupTeam';
import { EveryGroupCard, NewGroupButton } from './PayGroupsPage';
import type { PayGroup } from './payGroupsModel';
import '@/modules/payroll/words/settings';
import '@/modules/payroll/words/work';

/** `/payroll/pay-groups/<id>` — the settings of one pay group in parts (`?part=`), as the approved design has them (T-0280 S1). */
export function GroupSettingsPage() {
  const id = readPayGroupPath(usePathname());
  if (!id) return <NotFoundPage />;
  return (
    <RolesGate key={id} group={id}>
      <Group id={id} />
    </RolesGate>
  );
}

interface Said {
  message: string;
  /** False: something was not done, or is not known. */
  complete: boolean;
}

const NO_GROUPS: PayGroup[] = [];

function Group({ id }: { id: string }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const entities = useLegalEntities();
  const { state, reload, setData } = useLandingData(id);
  const data = state.status === 'ready' ? state.data : null;
  const group = data?.groups.find((one) => one.id === id) ?? null;
  const nameOf = useRowName(entities, data?.groups ?? NO_GROUPS);
  const { byRole } = useGroupRights();
  // The page of the groups leads here when there is no other: what stands there for all of them stands here then.
  const alone = data !== null && data.groups.length === 1 && group !== null;
  const [done, setDone] = useState<Said | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);

  // What was done is said where a screen reader hears it, and the keyboard goes on from there.
  useEffect(() => {
    if (done) doneRef.current?.focus();
  }, [done]);

  // A part with nothing to show this reader has no entry; its address opens the first one.
  const shown: Record<PayGroupPart, boolean> = {
    data: true,
    people: true,
    roles: true,
    calc: calcLinks(can, (card) => sectionDef(card)?.readCodes.some(can) ?? false, id).length > 0,
  };
  const wanted = readPayGroupPart(useLocationSearch());
  const part = shown[wanted] ? wanted : 'data';
  // The settings home is not open to him: there is no path to it.
  const ownPagesOnly = useSelfServiceOnly();
  const strip = useCurrentInView<HTMLElement>(part);
  // As the list of runs names it, and whose it is: every legal entity has a main group (q976-13).
  const { name, beside } = group && entities.load.state.status !== 'loading' ? nameOf(group) : { name: null, beside: null };
  const named = beside ? `${name} — ${beside}` : name;

  function changed(after: PayGroup, message: string) {
    if (data) setData({ ...data, groups: data.groups.map((one) => (one.id === after.id ? after : one)) } satisfies LandingData);
    setDone({ message, complete: true });
  }

  if (data && !group) {
    return (
      <>
        <SettingsHead title={t('calc.goneTitle')} />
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
      </>
    );
  }

  return (
    <>
      <SettingsHead first={ownPagesOnly} title={named ? t('paySettings.group.title', { group: named }) : t('paySettings.group.untitled')} part={t(`paySettings.part.${part}`)} actions={alone && can(PERMISSION.payrollRunManage) ? <NewGroupButton /> : null} />
      {state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : (
        <div className="mx-auto flex max-w-248 flex-col gap-6 lg:flex-row lg:gap-17.5">
          <nav ref={strip} aria-label={t('paySettings.group.parts')} className="shrink-0 overflow-x-auto lg:sticky lg:top-6 lg:w-45 lg:self-start lg:overflow-visible">
            <ul className="flex lg:flex-col lg:border-s lg:border-border">
              {PAY_GROUP_PARTS.filter((one) => shown[one]).map((one) => (
                <li key={one} className="shrink-0">
                  <Link
                    href={PAYROLL_PATHS.payGroup(id, one)}
                    aria-current={one === part ? 'page' : undefined}
                    onClick={() => setDone(null)}
                    className={cn(
                      'flex min-h-9 items-center px-3 text-sm whitespace-nowrap max-lg:min-h-11 max-lg:border-b-2 lg:mb-1 lg:-ms-0.5 lg:border-s-2',
                      one === part ? 'border-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
                      focusRingClasses,
                    )}
                  >
                    {t(`paySettings.part.${one}`)}
                  </Link>
                </li>
              ))}
            </ul>
          </nav>
          <div className="min-w-0 grow">
            <div ref={doneRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none">
              {done ? (
                <InlineMessage tone={done.complete ? 'success' : 'warning'} className="mb-5 whitespace-pre-line">
                  {done.message}
                </InlineMessage>
              ) : null}
            </div>
            {!data || !group ? (
              <LoadingState lines={8} />
            ) : part === 'people' ? (
              <GroupPeople group={group} groups={data.groups} runs={data.runs} entity={entities.name(group.legal_entity_id)} onOpen={() => setDone(null)} onPlaced={(message, complete) => setDone({ message, complete })} />
            ) : part === 'roles' ? (
              <GroupTeam groupId={group.id} />
            ) : part === 'calc' ? (
              <GroupCalc groupId={group.id} />
            ) : (
              <div className="flex flex-col gap-7">
                <GroupData group={group} runs={data.runs} entity={entities.name(group.legal_entity_id)} onOpen={() => setDone(null)} onChanged={changed} />
                {alone && !byRole ? <EveryGroupCard /> : null}
              </div>
            )}
          </div>
        </div>
      )}
    </>
  );
}
