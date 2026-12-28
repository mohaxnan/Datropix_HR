import {
  AlertTriangleIcon,
  ArrowDownIcon,
  ArrowUpIcon,
  CircleCheckIcon,
  CircleDashedIcon,
  CircleDotIcon,
  CircleMinusIcon,
  ClockIcon,
  FlameIcon,
  type LucideIcon,
  MinusIcon,
  PauseCircleIcon,
  ShieldCheckIcon,
  ShieldOffIcon,
  UsersIcon,
} from 'lucide-react';
import type { ReactNode } from 'react';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, Ltr, useMyMembershipId, usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import { shortRef } from '@/modules/approvals/approvalsForms';
import { closureTone, isDueToday, overdueDays, titleKeyOf } from './tasksModel';
import type {
  EmployeeRef,
  TaskClosure,
  TaskListItem,
  TaskMember,
  TaskPriority,
  TaskRecordType,
  TaskRoleRef,
  TaskSource,
  TaskState,
} from './tasksTypes';
import { useTasksTranslation } from './useTasksTranslation';

export { Ltr };

const STATE_LOOK: Record<TaskState, { tone: 'info' | 'warning' | 'success' | 'muted'; icon: LucideIcon }> = {
  OPEN: { tone: 'info', icon: CircleDashedIcon },
  IN_PROGRESS: { tone: 'info', icon: CircleDotIcon },
  WAITING: { tone: 'warning', icon: PauseCircleIcon },
  DONE: { tone: 'success', icon: CircleCheckIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** The state badge: icon shape + text (never colour alone). */
export function StateBadge({ state }: { state: TaskState }) {
  const { t } = useTasksTranslation();
  const look = STATE_LOOK[state] ?? STATE_LOOK.OPEN;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`state.${state}`)}
    </Badge>
  );
}

const PRIORITY_ICON: Record<TaskPriority, LucideIcon> = {
  LOW: ArrowDownIcon,
  NORMAL: MinusIcon,
  HIGH: ArrowUpIcon,
  URGENT: FlameIcon,
};

/** Priority as text + icon (spec 11 §1: never colour only). «عادية» is shown only where asked (`always`). */
export function PriorityText({ priority, always = false }: { priority: TaskPriority; always?: boolean }) {
  const { t } = useTasksTranslation();
  if (priority === 'NORMAL' && !always) return null;
  const Icon = PRIORITY_ICON[priority] ?? MinusIcon;
  const strong = priority === 'HIGH' || priority === 'URGENT';
  return (
    <span className={`inline-flex items-center gap-1 text-xs ${strong ? 'font-semibold text-foreground' : 'text-muted-foreground'}`}>
      <Icon className="size-3.5" aria-hidden="true" />
      {t('priority.line', { priority: t(`priority.${priority}`) })}
    </span>
  );
}

const CLOSURE_ICON: Record<TaskClosure, LucideIcon> = {
  PROVEN: ShieldCheckIcon,
  CHECKLIST: CircleCheckIcon,
  SELF: CircleCheckIcon,
  UNPROVEN: ShieldOffIcon,
  MANUAL: CircleMinusIcon,
  SOURCE_CANCELLED: CircleMinusIcon,
  WINDOW_ENDED: ClockIcon,
};

/** How a closed task closed: «مُثبتة بالسجل», «أُغلقت دون إثبات», «انتهت المهلة»… */
export function ClosureChip({ closedAs }: { closedAs: TaskClosure }) {
  const { t } = useTasksTranslation();
  return (
    <Badge tone={closureTone(closedAs)} icon={CLOSURE_ICON[closedAs] ?? CircleCheckIcon}>
      {t(`closure.${closedAs}`)}
    </Badge>
  );
}

/** Overdue / due today / due soon / waiting in a pool — the derived flags of spec 11 §0.2. */
export function TaskFlags({ task }: { task: Pick<TaskListItem, 'state' | 'overdue_days' | 'due_soon' | 'in_pool'> }) {
  const { t } = useTasksTranslation();
  const late = overdueDays(task);
  const flags: ReactNode[] = [];
  if (late !== null) {
    flags.push(
      <Badge key="late" tone="danger" icon={AlertTriangleIcon}>
        {t('flag.overdue', { count: late })}
      </Badge>,
    );
  } else if (isDueToday(task)) {
    flags.push(
      <Badge key="today" tone="warning" icon={ClockIcon}>
        {t('flag.due_today')}
      </Badge>,
    );
  } else if (task.due_soon && task.state !== 'DONE' && task.state !== 'CANCELLED') {
    flags.push(
      <Badge key="soon" tone="info" icon={ClockIcon}>
        {t('flag.due_soon')}
      </Badge>,
    );
  }
  if (task.in_pool && task.state !== 'DONE' && task.state !== 'CANCELLED') {
    flags.push(
      <Badge key="pool" tone="muted" icon={UsersIcon}>
        {t('flag.pool')}
      </Badge>,
    );
  }
  return flags.length ? <span className="flex flex-wrap gap-1.5">{flags}</span> : null;
}

/**
 * The title as the viewer reads it: a seeded automatic title is a copy key rendered in his language with
 * the subject's name; an unknown key (or a key that needs a name the task does not carry) falls back to the
 * stored `title`.
 */
export function useTaskTitle() {
  const { t, i18n } = useTasksTranslation();
  const pick = usePick();
  return (task: { title: string; title_key: string | null; subject?: EmployeeRef | null }): string => {
    const key = titleKeyOf(task.title_key);
    if (!key || !i18n.exists(key, { ns: 'tasks' })) return task.title;
    const template = t(key, { skipInterpolation: true }) as string;
    if (template.includes('{{employee}}') && !task.subject) return task.title;
    const employee = task.subject ? pick(task.subject.full_name_ar, task.subject.full_name_en) : '';
    return t(key, { employee, defaultValue: task.title });
  };
}

/** "Fahd (test) · EMP-0001" or a short reference when the person has no employee record. */
export function useMemberText() {
  const { t } = useTasksTranslation();
  const person = usePersonLabel();
  const me = useMyMembershipId();
  return (member: TaskMember | null | undefined): string => {
    if (!member) return t('people.none');
    if (me && member.membership_id === me) return t('people.you');
    if (member.employee) return person(member.employee);
    return t('people.member', { ref: shortRef(member.membership_id) });
  };
}

export function useEmployeeText() {
  const person = usePersonLabel();
  return (employee: EmployeeRef | null | undefined): string | null => (employee ? person(employee) : null);
}

export function useRoleName() {
  const pick = usePick();
  return (role: TaskRoleRef | null | undefined): string => (role ? pick(role.name_ar, role.name_en) : '');
}

/** «المكلَّف»: a person, or «دور «…»» while the task waits in a pool. */
export function useAssigneeText() {
  const { t } = useTasksTranslation();
  const member = useMemberText();
  const role = useRoleName();
  return (task: Pick<TaskListItem, 'assignee' | 'pool_role' | 'in_pool'>): string => {
    if (task.in_pool && task.pool_role) return t('people.pool', { role: role(task.pool_role) });
    if (task.assignee) return member(task.assignee);
    if (task.pool_role) return t('people.pool', { role: role(task.pool_role) });
    return t('people.none');
  };
}

/** The code of a company's own request type is not a number anybody knows (T-0230). */
const knownNumber = (number?: string | null) => (number && !/^c_[0-9a-f]+$/i.test(number) ? number : null);

/** Source chip text: «سلفة» + the record number when known. */
export function SourceText({ source, number }: { source: TaskSource; number?: string | null }) {
  const { t } = useTasksTranslation();
  return (
    <span className="inline-flex flex-wrap items-center gap-1 text-sm">
      {t(`source.${source}`)}
      {knownNumber(number) ? <Ltr>{knownNumber(number)}</Ltr> : null}
    </span>
  );
}

export function useRecordName() {
  const { t } = useTasksTranslation();
  return (type: TaskRecordType, number?: string | null): string =>
    knownNumber(number) ? t('record.named', { type: t(`record.${type}`), number }) : t(`record.${type}`);
}

export { useIsWide } from '@/lib/useIsWide';

/** A remembered per-viewer choice (list / board). Storage may be blocked: then it is just not remembered. */
export function readStored(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function writeStored(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Not remembered; the choice still applies to this visit.
  }
}

/**
 * «النظام · قاعدة …» for a task the rules opened. The name of an exit plan can say why somebody leaves
 * (a plan per reason or per group), so a reader without `eos.exit.read` gets the generic words instead
 * (T-0258). The server still sends the name: hiding it there is a planned server slice.
 */
export function useRuleLabel() {
  const { t } = useTasksTranslation();
  const pick = usePick();
  const { can } = usePermissions();
  return (rule: { name_ar: string; name_en: string }, source: TaskSource | null | undefined): string => {
    if (source !== 'OFFBOARDING') return t('creator.system_rule', { rule: pick(rule.name_ar, rule.name_en) });
    return can(PERMISSION.eosExitRead) ? t('creator.system_plan', { plan: pick(rule.name_ar, rule.name_en) }) : t('creator.system_exit_plan');
  };
}
