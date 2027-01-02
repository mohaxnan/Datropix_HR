import { type ReactNode, Suspense, lazy, useState } from 'react';
import { navigate } from '@/app/router';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMonthLabel } from '@/modules/time/timeUi';
import { RunExclusions, useRunExclusions } from '../holds/RunExclusions';
import { NewRunDialog } from '../NewRunDialog';
import { type PayGroup, hasGroupChoice, hasOwnGroups } from '../payGroups/payGroupsModel';
import { windowOffered } from '../payGroups/cutoffModel';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import type { useLegalEntities } from '../payrollUi';
import { SideDrawer } from '../run/SideDrawer';
import { RunToast, type Said } from '../run/RunToast';
import { wasLocked } from '../trial/trialModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import type { LandingData } from './landingData';
import { AddedPeople } from './AddedPeople';
import { RunActivity } from './RunActivity';
import { GroupMembers } from './GroupMembers';
import { RunPeople } from './RunPeople';
import { useGroupRights } from '../groupRights';
import { RunPeopleOf } from '../run/RunPeopleOf';

const PeoplePicker = lazy(() => import('../payGroups/PeoplePicker').then((module) => ({ default: module.PeoplePicker })));
const MonthWindowDialog = lazy(() => import('../payGroups/WindowDialog').then((module) => ({ default: module.MonthWindowDialog })));
const SkipRunDialog = lazy(() => import('../skip/SkipRunDialog').then((module) => ({ default: module.SkipRunDialog })));
const UnskipDialog = lazy(() => import('../skip/SkippedRun').then((module) => ({ default: module.UnskipDialog })));
const BankFileDialog = lazy(() => import('../bankFile/BankFileDialog').then((module) => ({ default: module.BankFileDialog })));

export type GroupTask =
  | { what: 'start' | 'trial'; group: PayGroup; month: string }
  /** Asked for by a link: the group, and with several legal entities the entity too, may still be open. */
  | { what: 'startAny'; entity: string | null; group: string | null; month: string }
  | { what: 'place'; group: PayGroup }
  /** The last attendance day of this month alone (T-0288). */
  | { what: 'window'; group: PayGroup; month: string }
  /** `name`: of the group of the run. */
  | { what: 'people'; run: PayrollRun; name: string }
  /** The people of the group in a month whose run is not calculated yet, and its list of those left out, which is not known by then. */
  | { what: 'members' | 'leftOutLater'; group: PayGroup; month: string; name: string }
  | { what: 'skip' | 'unskip' | 'leftOut' | 'bankFile' | 'activity' | 'added'; run: PayrollRun };

export interface GroupTasks {
  open: (task: GroupTask) => void;
  /** Runs may be started: he has the right in this group, and with the right of the company the legal entity can be named to him. */
  mayRun: (group: PayGroup) => boolean;
  /** Months skipped and people moved: with the right of the whole company only. */
  mayManage: (group: PayGroup) => boolean;
  /** The last attendance day of the month may be changed: until its run is sent. */
  mayWindow: (group: PayGroup, run: PayrollRun | null) => boolean;
  /** The link asks for a run of a group that is gone or off: nothing was opened. */
  lostGroup: boolean;
  /** Reads the months never run again. */
  retryMonths: () => void;
  /** A trial run may still be made for the group, as far as the page knows. */
  mayTry: (group: PayGroup) => boolean;
  /** The settings of the group are worth opening: there is something to read, or he may change them. */
  maySettings: boolean;
  /** The dialogs and the short message; stands outside of what is read again, so a dialog outlives a reload. */
  dialogs: ReactNode;
}

const NONE: LandingData = { groups: [], runs: [] };

/** What can be done with a group and its runs from the landing page and from the page of the group: one set of dialogs for both. */
export function useGroupTasks({ data, entities, first = null, onFirstDone, onChanged, retryMonths }: { data: LandingData | null; entities: ReturnType<typeof useLegalEntities>; /** Open at once. */ first?: GroupTask | null; onFirstDone?: () => void; /** The runs are read again. */ onChanged: () => void; retryMonths: () => void }): GroupTasks {
  const { t } = usePayrollTranslation();
  const { t: words } = usePayrunTranslation();
  const monthLabel = useMonthLabel();
  const { can } = usePermissions();
  const { may, byRole } = useGroupRights();
  const mayManage = can(PERMISSION.payrollRunManage);
  const [task, setTask] = useState<GroupTask | null>(first);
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
  const mayOfCompany = (group: PayGroup) => mayManage && isNamed(group.legal_entity_id);
  // With a role alone the group is named, never its legal entity: that list is refused to him.
  const mayRun = (group: PayGroup) => (mayManage ? isNamed(group.legal_entity_id) : may('PREPARE', group.id));

  // A link is followed before anything is read. Its dialog waits for all of it: without the groups the run would be made
  // for the default group, without a word.
  const linked = task?.what === 'startAny' ? task : null;
  const ready = data !== null && (mayManage ? entities.load.state.status === 'ready' : entities.load.state.status !== 'loading');
  const linkedGroup = linked?.group ? (groups.find((group) => group.id === linked.group && group.active && mayRun(group)) ?? null) : null;
  // Without the right nothing was going to open, for a reader of the runs as for anybody.
  const mayStart = mayManage || groups.some(mayRun);
  const lostGroup = ready && mayStart && !!linked?.group && !linkedGroup;
  const creating = task && (task.what === 'start' || task.what === 'trial' || (task.what === 'startAny' && ready && mayStart && !lostGroup)) ? task : null;
  const wanted = !creating
    ? null
    : creating.what === 'startAny'
      ? { entity: linkedGroup?.legal_entity_id ?? (isNamed(creating.entity) ? creating.entity : null), group: linkedGroup?.id ?? null }
      : { entity: creating.group.legal_entity_id, group: creating.group.id };

  const maySettings = mayManage || byRole || hasOwnGroups(groups);

  return {
    open: (next) => setTask(next),
    mayRun,
    mayManage: mayOfCompany,
    mayWindow: (group, run) => group.active && may('CHANGE_SETTINGS', group.id) && windowOffered(run) && (!run || run.status === 'DRAFT' || run.status === 'CALCULATED'),
    lostGroup,
    retryMonths,
    mayTry: (group) => mayRun(group) && group.active && !lockedGroups.has(group.id) && !refusedTrial.includes(group.id),
    maySettings,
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
            groups={mayManage ? groups : groups.filter(mayRun)}
            byGroup={!mayManage}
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
              groups={groups}
              entity={entities.name(task.group.legal_entity_id)}
              onClose={close}
              onPlaced={(message) => {
                close();
                say(message);
                onChanged();
              }}
            />
          ) : task?.what === 'window' ? (
            <MonthWindowDialog
              groupId={task.group.id}
              month={task.month}
              onClose={close}
              onSaved={() => {
                close();
                say(t('landing.days.saved', { month: monthLabel(task.month) }));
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
          ) : task?.what === 'unskip' ? (
            <UnskipDialog
              run={task.run}
              onClose={close}
              onUnskipped={() => {
                close();
                say(t('skip.undo.done'));
                onChanged();
              }}
              onRefused={() => {
                close();
                onChanged();
              }}
            />
          ) : task?.what === 'bankFile' ? (
            <RunPeopleOf run={task.run}>
              <BankFileDialog run={task.run} onClose={close} />
            </RunPeopleOf>
          ) : null}
        </Suspense>
        {task?.what === 'people' ? <RunPeople run={task.run} group={task.name} groupId={task.run.pay_group_id ?? null} settings={maySettings} onClose={close} /> : null}
        {task?.what === 'members' ? <GroupMembers groupId={task.group.id} name={task.name} month={task.month} settings={maySettings} onClose={close} /> : null}
        {task?.what === 'leftOutLater' ? (
          <SideDrawer title={t('runPage.leftOut')} onClose={close}>
            <p className="text-sm">{words('timeline.leftOutLater')}</p>
          </SideDrawer>
        ) : null}
        {task?.what === 'activity' ? <RunActivity run={task.run} onClose={close} /> : null}
        {task?.what === 'added' ? <AddedPeople run={task.run} onClose={close} /> : null}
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
