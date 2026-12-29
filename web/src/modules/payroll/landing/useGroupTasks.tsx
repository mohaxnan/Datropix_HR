import { type ReactNode, Suspense, lazy, useState } from 'react';
import { navigate } from '@/app/router';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMonthLabel } from '@/modules/time/timeUi';
import { RunExclusions, useRunExclusions } from '../holds/RunExclusions';
import { NewRunDialog } from '../NewRunDialog';
import { type PayGroup, hasGroupChoice, hasOwnGroups } from '../payGroups/payGroupsModel';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import type { useLegalEntities } from '../payrollUi';
import { SideDrawer } from '../run/SideDrawer';
import { RunToast, type Said } from '../run/RunToast';
import { wasLocked } from '../trial/trialModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { LandingData } from './landingData';
import { RunPeople } from './RunPeople';

const PeoplePicker = lazy(() => import('../payGroups/PeoplePicker').then((module) => ({ default: module.PeoplePicker })));
const SkipRunDialog = lazy(() => import('../skip/SkipRunDialog').then((module) => ({ default: module.SkipRunDialog })));
const BankFileDialog = lazy(() => import('../bankFile/BankFileDialog').then((module) => ({ default: module.BankFileDialog })));

export type GroupTask =
  | { what: 'start' | 'trial'; group: PayGroup; month: string }
  /** Asked for by a link: the group, and with several legal entities the entity too, may still be open. */
  | { what: 'startAny'; entity: string | null; group: string | null; month: string }
  | { what: 'place'; group: PayGroup }
  /** `name`: of the group of the run. */
  | { what: 'people'; run: PayrollRun; name: string }
  | { what: 'skip' | 'leftOut' | 'bankFile'; run: PayrollRun };

export interface GroupTasks {
  open: (task: GroupTask) => void;
  /** Runs may be started and months skipped: he has the right, and the legal entity of the group can be named to him. */
  mayRun: (group: PayGroup) => boolean;
  /** The link asks for a run of a group that is gone or off: nothing was opened. */
  lostGroup: boolean;
  /** Reads the months never run again. */
  retryMonths: () => void;
  /** A trial run may still be made for the group, as far as the page knows. */
  mayTry: (group: PayGroup) => boolean;
  /** The settings of the groups are worth opening: there is something to read, or he may change them. */
  maySettings: boolean;
  /** The dialogs and the short message; stands outside of what is read again, so a dialog outlives a reload. */
  dialogs: ReactNode;
}

const NONE: LandingData = { groups: [], runs: [] };

/** What can be done with a group and its runs from the landing page and from the page of the group: one set of dialogs for both. */
export function useGroupTasks({ data, entities, first = null, onFirstDone, onChanged, retryMonths }: { data: LandingData | null; entities: ReturnType<typeof useLegalEntities>; /** Open at once. */ first?: GroupTask | null; onFirstDone?: () => void; /** The runs are read again. */ onChanged: () => void; retryMonths: () => void }): GroupTasks {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { can } = usePermissions();
  const mayManage = can(PERMISSION.payrollRunManage);
  const [task, setTask] = useState<GroupTask | null>(mayManage ? first : null);
  const [said, setSaid] = useState<Said | null>(null);
  /** Groups the server refused a trial run for in this visit (409 LIVE_RUN_LOCKED). */
  const [refusedTrial, setRefusedTrial] = useState<readonly string[]>([]);
  const { groups, runs } = data ?? NONE;
  const say = (text: string) => setSaid((before) => ({ id: (before?.id ?? 0) + 1, text }));

  // T-0244 S9, T-0250 S1: a trial run only before the first lock of the group.
  const lockedGroups = new Set(runs.flatMap((run) => (wasLocked(run) && run.pay_group_id ? [run.pay_group_id] : [])));

  function close() {
    if (task?.what === 'startAny') onFirstDone?.();
    setTask(null);
  }

  const allEntities = entities.list.map(({ id }) => ({ id, name: entities.name(id) }));
  const isNamed = (entityId: string | null) => allEntities.some(({ id }) => id === entityId);
  const mayRun = (group: PayGroup) => mayManage && isNamed(group.legal_entity_id);

  // A link is followed before anything is read. Its dialog waits for all of it: without the groups the run would be made
  // for the default group, without a word.
  const linked = task?.what === 'startAny' ? task : null;
  const ready = data !== null && entities.load.state.status === 'ready';
  const linkedGroup = linked?.group ? (groups.find((group) => group.id === linked.group && group.active && isNamed(group.legal_entity_id)) ?? null) : null;
  const lostGroup = ready && !!linked?.group && !linkedGroup;
  const creating = task && (task.what === 'start' || task.what === 'trial' || (task.what === 'startAny' && ready && !lostGroup)) ? task : null;
  const wanted = !creating
    ? null
    : creating.what === 'startAny'
      ? { entity: linkedGroup?.legal_entity_id ?? (isNamed(creating.entity) ? creating.entity : null), group: linkedGroup?.id ?? null }
      : { entity: creating.group.legal_entity_id, group: creating.group.id };

  return {
    open: (next) => setTask(next),
    mayRun,
    lostGroup,
    retryMonths,
    mayTry: (group) => mayRun(group) && group.active && !lockedGroups.has(group.id) && !refusedTrial.includes(group.id),
    maySettings: mayManage || hasOwnGroups(groups),
    dialogs: (
      <>
        <RunToast said={said} />
        {creating && wanted ? (
          <NewRunDialog
            trial={creating.what === 'trial'}
            entities={creating.what === 'startAny' ? allEntities : allEntities.filter(({ id }) => id === wanted.entity)}
            // With several entities HR chooses: a run of the wrong one is easy to miss (walk 8).
            defaultEntity={wanted.entity ?? (allEntities.length === 1 ? allEntities[0]!.id : '')}
            defaultMonth={creating.month}
            groups={groups}
            defaultGroup={wanted.group}
            lockedGroups={lockedGroups}
            onTrialRefused={(id) => {
              const refused = groups.filter((group) => group.id === id || (group.legal_entity_id === id && !hasGroupChoice(groups, id)));
              setRefusedTrial((before) => [...before, ...refused.map((group) => group.id)]);
            }}
            heldByTrial={(entityId, month, groupId) =>
              runs.some((run) => run.is_trial === true && run.legal_entity_id === entityId && run.month === month && (!groupId || run.pay_group_id === groupId))
            }
            onClose={close}
            onCreated={(run) => navigate(PAYROLL_PATHS.run(run.id))}
          />
        ) : null}
        <Suspense fallback={null}>
          {task?.what === 'place' ? (
            <PeoplePicker
              group={task.group}
              entity={entities.name(task.group.legal_entity_id)}
              onClose={close}
              onPlaced={(message) => {
                close();
                say(message);
                onChanged();
              }}
            />
          ) : task?.what === 'skip' ? (
            <SkipRunDialog
              run={task.run}
              onClose={close}
              onSkipped={(next) => {
                close();
                say(t('landing.skipped', { month: monthLabel(next.month) }));
                onChanged();
              }}
              onRefused={() => {
                close();
                onChanged();
              }}
            />
          ) : task?.what === 'bankFile' ? (
            <BankFileDialog run={task.run} onClose={close} />
          ) : null}
        </Suspense>
        {task?.what === 'people' ? <RunPeople run={task.run} group={task.name} groupId={task.run.pay_group_id ?? null} settings={mayManage || hasOwnGroups(groups)} onClose={close} /> : null}
        {task?.what === 'leftOut' ? <LeftOut run={task.run} onClose={close} /> : null}
      </>
    ),
  };
}

/** The people the run does not pay, with the reason and the way to put it right: the panel of the run page. */
function LeftOut({ run, onClose }: { run: PayrollRun; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const exclusions = useRunExclusions(run);
  return (
    <SideDrawer title={t('runPage.leftOut')} description={exclusions.total ? t('exclusions.lead') : undefined} onClose={onClose}>
      {/* A held salary is paid again on the page of the run, where its figures are. */}
      <RunExclusions run={run} exclusions={exclusions} outdated={run.needs_recalculation} onPayAgain={null} />
    </SideDrawer>
  );
}
