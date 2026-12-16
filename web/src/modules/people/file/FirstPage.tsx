import { CircleAlertIcon, CircleCheckIcon, CircleDashedIcon, ChevronLeftIcon, ClockIcon, LockIcon, type LucideIcon, TreePalmIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { useRoleName, useRoleNamesFor } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { useLeaveTypes } from '@/modules/leave/leaveUi';
import { useTaskTitle } from '@/modules/tasks/tasksUi';
import { TIME_PATHS } from '@/modules/time/paths';
import { Clock } from '@/modules/time/timeUi';
import { PEOPLE_PATHS } from '../paths';
import { peopleApi } from '../peopleApi';
import { Badge, DetailList, Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { FilePart } from './fileUi';
import type { FileSection } from './FileOverview';
import {
  ENDING_TAB,
  type EmployeeOverview,
  type EndingItem,
  type FileGap,
  GAP_PLACE,
  type OverviewPartState,
  type PresenceStatus,
  mergeOverview,
  splitGaps,
} from './overviewModel';

const linkClasses = 'rounded-input text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';
const rowClasses = 'flex min-h-12 flex-wrap items-center justify-between gap-x-3 gap-y-1 border-b border-border py-2 text-sm last:border-b-0';

/** A new try of the page for one part. The server has one call for all of it. */
interface Again {
  /** The part whose button was pressed last. */
  part: string | null;
  busy: boolean;
  /** The last try brought no answer, or the part failed again. */
  failed: boolean;
  run: (part: string) => void;
}

/**
 * What HR sees first in a person's file (T-0210): where he is today, his job, what is missing, what ends
 * soon and what waits. Every part stands on its own: closed, failed or open.
 */
export function FirstPage({ employeeId, mayWrite, onOpen }: { employeeId: string; mayWrite: boolean; onOpen: (section: FileSection) => void }) {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => peopleApi.getOverview(client, employeeId), [client, employeeId]);
  const [again, setAgain] = useState<Omit<Again, 'run'>>({ part: null, busy: false, failed: false });
  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  const data = state.data;

  async function run(part: string) {
    if (again.busy) return;
    setAgain({ part, busy: true, failed: false });
    const outcome = await callApi(() => peopleApi.getOverview(client, employeeId));
    if (outcome.ok) setData(mergeOverview(data, outcome.data));
    setAgain({ part, busy: false, failed: true });
  }
  const parts = { data, again: { ...again, run: (part: string) => void run(part) }, onOpen };
  return (
    <div className="grid items-start gap-4 lg:grid-cols-2">
      <Today {...parts} />
      <Job {...parts} />
      <Missing {...parts} mayWrite={mayWrite} />
      <Ending {...parts} />
      <Requests {...parts} />
      <Tasks {...parts} />
    </div>
  );
}

interface PartProps {
  data: EmployeeOverview;
  again: Again;
  onOpen: (section: FileSection) => void;
}

/** The content of a part that is open; otherwise that it is closed or could not be loaded, and nothing more. */
function PartBody({ name, state, label, again, children }: { name: string; state: OverviewPartState; label: string; again: Again; children: ReactNode }) {
  const { t } = usePeopleTranslation();
  if (state === 'OPEN') return children;
  if (state === 'CLOSED') {
    return (
      <p className="flex items-start gap-2 text-sm text-muted-foreground">
        <LockIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        {t('first.closed', { part: label })}
      </p>
    );
  }
  const mine = again.part === name;
  const busy = mine && again.busy;
  return (
    <InlineMessage tone="warning">
      <p role={mine ? 'status' : undefined}>{t(busy ? 'first.trying' : mine && again.failed ? 'first.failedAgain' : 'first.failed', { part: label })}</p>
      {/* Not disabled while it runs: the focus stays on it. */}
      <Button type="button" variant="outline" size="sm" className="mt-2 max-sm:h-11" aria-disabled={again.busy} onClick={() => again.run(name)}>
        {t('first.again')} <span className="sr-only">{label}</span>
      </Button>
    </InlineMessage>
  );
}

/** Says that the part came after another try, and keeps the focus there: its button is gone. */
const useArrived = (again: Again, part: string, state: OverviewPartState) => {
  const { t } = usePeopleTranslation();
  return again.part === part && !again.busy && state === 'OPEN' ? t('first.arrived') : null;
};

function OpenButton({ label, name, onClick }: { label: string; name?: string; onClick: () => void }) {
  return (
    <Button type="button" variant="outline" size="sm" className="max-sm:h-11" onClick={onClick}>
      {label} {name ? <span className="sr-only">{name}</span> : null}
    </Button>
  );
}

// --- today -----------------------------------------------------------------------------------------

const STATUS_LOOK: Record<PresenceStatus, { tone: 'success' | 'warning' | 'danger' | 'muted' | 'info'; icon: LucideIcon }> = {
  AT_WORK: { tone: 'success', icon: CircleCheckIcon },
  CHECKED_OUT: { tone: 'muted', icon: CircleCheckIcon },
  NOT_CHECKED_IN: { tone: 'warning', icon: ClockIcon },
  ABSENT: { tone: 'danger', icon: CircleAlertIcon },
  ON_LEAVE: { tone: 'info', icon: TreePalmIcon },
  HOLIDAY: { tone: 'info', icon: TreePalmIcon },
  DAY_OFF: { tone: 'muted', icon: CircleDashedIcon },
  NOT_SCHEDULED: { tone: 'muted', icon: CircleDashedIcon },
  EXEMPT: { tone: 'muted', icon: CircleDashedIcon },
  NOT_EMPLOYED: { tone: 'muted', icon: CircleDashedIcon },
};

function Today({ data, again }: PartProps) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { status, attendance, leave } = data.today;
  const look = status ? (STATUS_LOOK[status] ?? STATUS_LOOK.NOT_SCHEDULED) : null;
  const arrived = [useArrived(again, 'attendance', attendance.state), useArrived(again, 'leave', leave.state)].find(Boolean) ?? null;
  const employed = status !== 'NOT_EMPLOYED';
  /** Nobody expects a check-in, so a missing one is not said. */
  const free = status === 'ON_LEAVE' || status === 'HOLIDAY' || status === 'DAY_OFF' || status === 'EXEMPT';
  return (
    <FilePart title={t('first.today.title')} description={dates.civil(data.as_of)} notice={arrived}>
      {look ? (
        <p>
          <Badge tone={look.tone} icon={look.icon}>
            {t(`first.today.status.${status}`)}
          </Badge>
        </p>
      ) : (
        <p className="text-sm">{t('first.today.unknown')}</p>
      )}
      {employed ? (
        <PartBody name="attendance" state={attendance.state} label={t('first.today.attendance')} again={again}>
          <div className={rowClasses}>
            <span className="flex flex-wrap gap-x-4 gap-y-1">
              {attendance.check_in ? (
                <span>
                  {t('first.today.in')} <Clock instant={attendance.check_in} />
                </span>
              ) : free ? (
                <span>{t('first.today.attendance')}</span>
              ) : (
                <span>{t('first.today.noCheckIn')}</span>
              )}
              {attendance.check_out ? (
                <span>
                  {t('first.today.out')} <Clock instant={attendance.check_out} />
                </span>
              ) : null}
              {attendance.shift_start && attendance.shift_end ? (
                <span className="text-muted-foreground">
                  {t('first.today.hours')} <Clock instant={attendance.shift_start} /> {t('first.today.until')} <Clock instant={attendance.shift_end} />
                </span>
              ) : null}
            </span>
            <Link href={TIME_PATHS.employeeMonth(data.employee.id, data.as_of.slice(0, 7))} className={linkClasses}>
              {t('first.today.month')}
            </Link>
          </div>
        </PartBody>
      ) : null}
      {employed || leave.current ? (
        <PartBody name="leave" state={leave.state} label={t('first.today.leave')} again={again}>
          <div className={rowClasses}>
            <span className="flex flex-col gap-1">
              {leave.current ? <LeaveLine text={t('first.today.onLeave')} item={leave.current} /> : null}
              {leave.next ? <LeaveLine text={t('first.today.nextLeave')} item={leave.next} /> : null}
              {leave.current || leave.next ? null : <span>{t('first.today.noLeave')}</span>}
            </span>
            <Link href="/leave/calendar" className={linkClasses}>
              {t('first.today.calendar')}
            </Link>
          </div>
        </PartBody>
      ) : null}
    </FilePart>
  );
}

/** Only for somebody who has a leave: the names of the leave types are a call of their own. */
function LeaveLine({ text, item }: { text: string; item: NonNullable<EmployeeOverview['today']['leave']['current']> }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { types, name } = useLeaveTypes();
  return (
    <span>
      {text} {types.state.status === 'loading' ? '…' : name(item.leave_type_code)}
      <span className="block text-muted-foreground">{t('first.today.range', { from: dates.civil(item.start_date), to: dates.civil(item.end_date) })}</span>
    </span>
  );
}

// --- job -------------------------------------------------------------------------------------------

function Job({ data: { job, hire_date }, onOpen }: PartProps) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick, locale } = useBilingual();
  const name = (item: { name_ar: string; name_en: string } | null) => (item ? pick(item.name_ar, item.name_en) : null);
  const { contract, manager, next_change: next } = job;
  return (
    <FilePart
      title={t('first.job.title')}
      action={
        <Button type="button" variant="ghost" size="sm" onClick={() => onOpen('job')}>
          {t('job.details')}
          <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
        </Button>
      }
    >
      <DetailList
        columns={2}
        items={[
          { label: t('job.field.POSITION'), value: name(job.position) },
          { label: t('job.field.ORG_UNIT'), value: name(job.org_unit) },
          {
            label: t('job.field.MANAGER'),
            value: manager ? (
              <Link href={PEOPLE_PATHS.employee(manager.id)} className={linkClasses}>
                {pick(manager.full_name_ar, manager.full_name_en)}
              </Link>
            ) : (
              t('first.job.noManager')
            ),
          },
          { label: t('job.field.WORK_LOCATION'), value: name(job.work_location) },
          { label: t('profile.field.legalEntity'), value: name(job.legal_entity) },
          { label: t('profile.field.hireDate'), value: dates.civil(hire_date) },
          {
            label: t('first.job.contract'),
            value: contract ? (
              <>
                {t(`contractType.${contract.contract_type}`)}
                {contract.end_date ? <span className="block text-muted-foreground">{t('first.job.until', { date: dates.civil(contract.end_date) })}</span> : null}
              </>
            ) : null,
          },
        ]}
      />
      {next ? (
        <InlineMessage tone="info">
          <p className="font-medium">{t('job.next', { date: dates.civil(next.effective_date) })}</p>
          <p>{next.fields.map((field) => t(`job.field.${field}`)).join(locale === 'ar' ? '، ' : ', ')}</p>
        </InlineMessage>
      ) : null}
    </FilePart>
  );
}

// --- missing ---------------------------------------------------------------------------------------

function Missing({ data, again, onOpen, mayWrite }: PartProps & { mayWrite: boolean }) {
  const { t } = usePeopleTranslation();
  const { missing } = data;
  const { gaps, noManager } = splitGaps(missing.items);
  const label = t('first.missing.title');
  const personalLabel = t('first.missing.personal');
  const arrived = [useArrived(again, 'missing', missing.state), useArrived(again, 'personal', missing.personal)].find(Boolean) ?? null;

  function action(gap: FileGap) {
    const place = GAP_PLACE[gap];
    // Whoever has left is not moved any more.
    if (!mayWrite || (place === 'job' && data.status !== 'ACTIVE')) return null;
    const name = t(`first.missing.item.${gap}`);
    if (gap === 'MANAGER' || gap === 'MANAGER_INACTIVE') return <OpenButton label={t('first.missing.setManager')} onClick={() => onOpen('job')} />;
    if (place !== 'form') return <OpenButton label={t('first.missing.add')} name={name} onClick={() => onOpen(place)} />;
    return (
      <Button asChild variant="outline" size="sm" className="max-sm:h-11">
        <Link href={PEOPLE_PATHS.editEmployee(data.employee.id)}>
          {t('first.missing.add')} <span className="sr-only">{name}</span>
        </Link>
      </Button>
    );
  }
  return (
    <FilePart title={label} notice={arrived}>
      <PartBody name="missing" state={missing.state} label={label} again={again}>
        {gaps.length > 0 ? (
          <ul aria-label={label}>
            {gaps.map((gap) => (
              <li key={gap} className={rowClasses}>
                {t(`first.missing.item.${gap}`)}
                {action(gap)}
              </li>
            ))}
          </ul>
        ) : (
          <p className="flex items-center gap-2 text-sm">
            <CircleCheckIcon className="size-4 shrink-0 text-success-fg" aria-hidden="true" />
            {t('first.missing.none')}
          </p>
        )}
        {noManager ? (
          <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground">
            <p className="min-w-0 flex-1 basis-48">{t('first.missing.noManager')}</p>
            {action('MANAGER')}
          </div>
        ) : null}
        {missing.personal === 'OPEN' ? null : (
          <PartBody name="personal" state={missing.personal} label={personalLabel} again={again}>
            {null}
          </PartBody>
        )}
      </PartBody>
    </FilePart>
  );
}

// --- ending ----------------------------------------------------------------------------------------

/** "in 12 days", "tomorrow", "5 days ago". Soon = within 30 days. */
function DaysLeft({ days }: { days: number }) {
  const { t } = usePeopleTranslation();
  const text =
    days === 0 ? t('first.ending.today') : days === 1 ? t('first.ending.tomorrow') : days > 0 ? t('first.ending.in', { count: days }) : t('first.ending.ago', { count: -days });
  return (
    <Badge tone={days < 0 ? 'danger' : days <= 30 ? 'warning' : 'muted'} icon={days < 0 ? CircleAlertIcon : ClockIcon}>
      {text}
    </Badge>
  );
}

function Ending({ data: { ending }, again, onOpen }: PartProps) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const label = t('first.ending.title');
  const nameOf = (item: EndingItem) =>
    item.kind === 'IDENTITY_DOCUMENT' && item.document_type
      ? t(`docType.${item.document_type}`)
      : item.kind === 'QUALIFICATION' && item.qualification_subject
        ? item.qualification_subject
        : t(`first.ending.kind.${item.kind}`);
  return (
    <FilePart title={label} notice={useArrived(again, 'ending', ending.state)}>
      <PartBody name="ending" state={ending.state} label={label} again={again}>
        {ending.items.length > 0 ? (
          <ul aria-label={label}>
            {ending.items.map((item) => (
              <li key={`${item.kind}:${item.record_id}`} className={rowClasses}>
                <span className="flex min-w-0 flex-col">
                  <bdi>{nameOf(item)}</bdi>
                  <span className="text-muted-foreground">{dates.civil(item.date)}</span>
                </span>
                <span className="flex items-center gap-2">
                  <DaysLeft days={item.days_left} />
                  <OpenButton label={t('first.open')} name={nameOf(item)} onClick={() => onOpen(ENDING_TAB[item.kind])} />
                </span>
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-sm">{t('first.ending.none', { n: ending.within_days })}</p>
        )}
      </PartBody>
    </FilePart>
  );
}

// --- requests and tasks ----------------------------------------------------------------------------

function Requests({ data: { requests }, again }: PartProps) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const roleName = useRoleName(useRoleNamesFor(requests.items.map((item) => item.waits_for_role_code)));
  const label = t('first.requests.title');
  return (
    <FilePart title={label} notice={useArrived(again, 'requests', requests.state)}>
      <PartBody name="requests" state={requests.state} label={label} again={again}>
        {requests.items.length > 0 ? (
          <ul aria-label={label}>
            {requests.items.map((item) => {
              const waits = item.returned
                ? t('first.requests.returned')
                : item.waits_for
                  ? t('first.requests.waitsFor', { name: pick(item.waits_for.full_name_ar, item.waits_for.full_name_en) })
                  : item.waits_for_role_code
                    ? t('first.requests.waitsFor', { name: roleName(item.waits_for_role_code) })
                    : t('first.requests.waits');
              return (
                <li key={item.id} className={rowClasses}>
                  <span className="flex min-w-0 flex-col">
                    <Link href={APPROVALS_PATHS.request(item.id)} className={linkClasses}>
                      {pick(item.type_name_ar, item.type_name_en)}
                    </Link>
                    <span className="text-muted-foreground">{waits}</span>
                    <span className="text-xs text-muted-foreground">{t('first.requests.sent', { date: dates.instant(item.submitted_at) })}</span>
                  </span>
                  {item.overdue ? (
                    <Badge tone="danger" icon={CircleAlertIcon}>
                      {t('first.requests.overdue')}
                    </Badge>
                  ) : null}
                </li>
              );
            })}
          </ul>
        ) : (
          <p className="text-sm">{t('first.requests.none')}</p>
        )}
        {requests.more ? <p className="text-sm text-muted-foreground">{t('first.requests.more', { n: requests.items.length })}</p> : null}
      </PartBody>
    </FilePart>
  );
}

function Tasks({ data: { tasks, employee }, again }: PartProps) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const titleOf = useTaskTitle();
  const label = t('first.tasks.title');
  return (
    <FilePart title={label} notice={useArrived(again, 'tasks', tasks.state)}>
      <PartBody name="tasks" state={tasks.state} label={label} again={again}>
        {tasks.items.length > 0 ? (
          <ul aria-label={label}>
            {tasks.items.map((task) => (
              <li key={task.id} className={rowClasses}>
                <span className="flex min-w-0 flex-col">
                  <Link href={`/tasks/${encodeURIComponent(task.id)}`} className={linkClasses}>
                    <bdi>{titleOf({ ...task, subject: employee })}</bdi>
                  </Link>
                  <span className="text-muted-foreground">
                    {task.assignee ? t('first.tasks.with', { name: pick(task.assignee.full_name_ar, task.assignee.full_name_en) }) : t('first.tasks.noOne')}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    <Ltr>{task.number}</Ltr>
                    {task.due_on ? <> · {t('first.tasks.due', { date: dates.civil(task.due_on) })}</> : null}
                  </span>
                </span>
                {task.overdue_days && task.overdue_days > 0 ? (
                  <Badge tone="danger" icon={CircleAlertIcon}>
                    {t('first.tasks.late', { count: task.overdue_days })}
                  </Badge>
                ) : null}
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-sm">{t('first.tasks.none')}</p>
        )}
        {tasks.more ? <p className="text-sm text-muted-foreground">{t('first.tasks.more', { n: tasks.items.length })}</p> : null}
      </PartBody>
    </FilePart>
  );
}
