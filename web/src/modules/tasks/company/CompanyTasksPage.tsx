import { ArrowRightIcon, CircleMinusIcon, EllipsisVerticalIcon, ListChecksIcon, PencilIcon, PlusIcon, TriangleAlertIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, InlineMessage, Select, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useIsWide } from '@/lib/useIsWide';
import { cn } from '@/lib/utils';
import { Badge, Notice, TableRegion, tdClasses, thClasses } from '@/modules/approvals/approvalsUi';
import { RuleFailure } from '../admin/RuleDialog';
import { RULES_PATH, isStale } from '../admin/ruleModel';
import { DeleteTask } from './DeleteTask';
import { RowDoer } from './RowDoer';
import { TaskDrawer } from './TaskDrawer';
import { UsedIn } from './UsedIn';
import { type CompanyTask, type Shown, companyTasksApi, groupsOf, isUnassigned, shownKey, shownNow } from './companyTasks';
import { useCompanyTasksWords } from './useCompanyTasksWords';

/** `/tasks/company` (T-0209): the tasks the company keeps, by area, and who does each of them. */
export function CompanyTasksPage() {
  const { t } = useCompanyTasksWords();
  const { can } = usePermissions();
  return (
    <>
      <Link href="/admin/settings" className="mb-2 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('back')}
      </Link>
      {can(PERMISSION.taskRuleManage) ? (
        <Tasks />
      ) : (
        <>
          <PageHeader title={t('title')} />
          <DeniedState title={t('denied')} headingLevel={2} />
        </>
      )}
    </>
  );
}

interface Actions {
  busy: string | null;
  onEdit: (task: CompanyTask) => void;
  onToggle: (task: CompanyTask) => void;
  onDelete: (task: CompanyTask) => void;
}

function Tasks() {
  const words = useCompanyTasksWords();
  const { t } = words;
  const client = useApiClient();
  const load = useApiLoad(() => companyTasksApi.list(client), [client]);
  const wide = useIsWide('(min-width: 1024px)');
  const [asked, setAsked] = useState<Shown | null>(null);
  const [drawer, setDrawer] = useState<{ task: CompanyTask | null } | null>(null);
  const [deleting, setDeleting] = useState<CompanyTask | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const { state } = load;
  const tasks = state.status === 'ready' ? state.data.items : [];
  const shown = shownNow(asked, tasks);

  function clear() {
    setNotice(null);
    setFailure(null);
  }

  /** The server orders the list: it is read again after a change, and the page stays meanwhile. */
  async function changed(text: string | null, saved?: CompanyTask) {
    setDrawer(null);
    setDeleting(null);
    setFailure(null);
    setNotice(text);
    // At once what the server answered: the next press then has the right version.
    if (saved && tasks.some((task) => task.id === saved.id)) load.setData({ items: tasks.map((task) => (task.id === saved.id ? saved : task)) });
    const fresh = await callApi(() => companyTasksApi.list(client));
    if (fresh.ok) load.setData(fresh.data);
    else load.reload();
  }

  async function toggle(task: CompanyTask) {
    clear();
    setBusy(task.id);
    const outcome = await callApi(() => companyTasksApi.setActive(client, task, !task.active));
    setBusy(null);
    if (!outcome.ok) {
      setDeleting(null);
      setFailure(outcome.failure);
      return;
    }
    await changed(t(outcome.data.active ? 'turned_on' : 'turned_off', { name: words.name(task) }), outcome.data);
  }

  /** As the list has it now: a refused delete reads the list again. */
  const latest = (task: CompanyTask) => tasks.find((one) => one.id === task.id) ?? task;

  const actions: Actions = {
    busy,
    onEdit: (task) => {
      clear();
      setDrawer({ task });
    },
    onToggle: (task) => void toggle(task),
    onDelete: (task) => {
      clear();
      setDeleting(task);
    },
  };
  const add = (label: string, size?: 'sm') => (
    <Button
      type="button"
      size={size}
      variant={size ? 'outline' : 'default'}
      onClick={() => {
        clear();
        setDrawer({ task: null });
      }}
    >
      <PlusIcon aria-hidden="true" />
      {label}
    </Button>
  );
  const rows = shown ? tasks.filter((task) => ('module' in shown ? task.module === shown.module : task.id === shown.task)) : [];
  const first = rows[0];
  const startsIn = shown && 'module' in shown ? shown.module : first?.module;

  return (
    <>
      <PageHeader title={t('title')} subtitle={t('subtitle')} />
      <Notice text={notice} />
      {failure ? (
        <RuleFailure
          failure={failure}
          staleText={t('stale')}
          onReload={() => {
            clear();
            load.reload();
          }}
        />
      ) : null}
      {state.status === 'loading' ? <LoadingState lines={6} label={t('loading')} /> : null}
      {state.status === 'failed' ? (
        state.failure.kind === 'denied' ? (
          <DeniedState title={t('denied')} headingLevel={2} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={load.reload} headingLevel={2} />
        )
      ) : null}
      {state.status === 'ready' && !shown ? <EmptyState icon={ListChecksIcon} title={t('empty')} description={t('empty_text')} action={add(t('add_task'))} headingLevel={2} /> : null}
      {shown ? (
        <>
          <Absent tasks={tasks} onShow={(task) => setAsked({ module: task.module })} />
          <div className={cn('rounded-card border border-border bg-card', wide && 'flex items-stretch')}>
            {wide ? (
              <SideList tasks={tasks} shown={shown} onShow={setAsked} add={add(t('add'), 'sm')} actions={actions} />
            ) : (
              <div className="flex items-end gap-3 border-b border-border p-4">
                <GroupSelect tasks={tasks} shown={shown} onShow={setAsked} />
                {add(t('add'), 'sm')}
              </div>
            )}
            <section aria-labelledby="company-tasks-shown" className="min-w-0 grow">
              <div className="border-b border-border px-4 py-4">
                <h2 id="company-tasks-shown" className="text-base font-semibold">
                  {'module' in shown ? words.module(shown.module) : t('custom')}
                </h2>
                <p className="text-sm text-muted-foreground">{t('pane_hint')}</p>
              </div>
              <TaskRows tasks={rows} wide={wide} actions={actions} onDoerSaved={(task, who) => void changed(t('assigned', { name: words.name(task), who }), task)} onReload={() => void changed(null)} />
            </section>
          </div>
        </>
      ) : null}
      {state.status === 'ready' ? (
        <p className="mt-4 text-sm text-muted-foreground">
          {t('how')}{' '}
          <Link href={RULES_PATH} className="text-primary underline-offset-4 hover:underline">
            {t('how_link')}
          </Link>
        </p>
      ) : null}
      {drawer ? (
        <TaskDrawer
          task={drawer.task}
          module={startsIn}
          onClose={() => setDrawer(null)}
          onReload={() => void changed(null)}
          onSaved={(saved) => {
            // A task moved to another group, or a new one, is where the page then stands.
            if (!shown || !('task' in shown) || shown.task !== saved.id) setAsked(drawer.task ? { module: saved.module } : { task: saved.id });
            void changed(t(drawer.task ? 'saved' : 'added', { name: words.name(saved) }), saved);
          }}
        />
      ) : null}
      {deleting ? (
        <DeleteTask
          task={latest(deleting)}
          busy={busy === deleting.id}
          onClose={() => setDeleting(null)}
          onTurnOff={() => void toggle(latest(deleting))}
          onDeleted={() => void changed(t('deleted', { name: words.name(deleting) }))}
          onRefused={async (refusal) => {
            if (isStale(refusal)) {
              setDeleting(null);
              setFailure(refusal);
              return;
            }
            const fresh = await callApi(() => companyTasksApi.list(client));
            if (fresh.ok) load.setData(fresh.data);
          }}
        />
      ) : null}
    </>
  );
}

/** Tasks that nobody would do today, said at the top: they may stand in a group that is not open. */
function Absent({ tasks, onShow }: { tasks: readonly CompanyTask[]; onShow: (task: CompanyTask) => void }) {
  const { t, name } = useCompanyTasksWords();
  const absent = tasks.filter((task) => task.active && task.assignee.missing);
  if (absent.length === 0) return null;
  return (
    <InlineMessage tone="warning" className="mb-4">
      <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
        {t('absent.title', { count: absent.length })}
        {absent.map((task) => (
          <button
            key={task.id}
            type="button"
            aria-label={t('absent.open_named', { name: name(task) })}
            onClick={() => onShow(task)}
            className={cn('cursor-pointer rounded-input font-medium underline underline-offset-4 max-md:min-h-11', focusRingClasses)}
          >
            {name(task)}
          </button>
        ))}
      </span>
    </InlineMessage>
  );
}

function SideList({ tasks, shown, onShow, add, actions }: { tasks: readonly CompanyTask[]; shown: Shown; onShow: (shown: Shown) => void; add: ReactNode; actions: Actions }) {
  const words = useCompanyTasksWords();
  const { t } = words;
  const custom = tasks.filter((task) => !task.ready_made);
  const customId = useId();
  const entry = (to: Shown, label: string, off = false) => {
    const open = shownKey(to) === shownKey(shown);
    return (
      <button
        type="button"
        aria-current={open ? 'true' : undefined}
        onClick={() => onShow(to)}
        className={cn(
          'flex min-h-9 min-w-0 grow cursor-pointer items-center gap-2 border-s-2 px-4 py-1.5 text-start text-sm',
          open ? 'border-primary font-semibold text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground',
          focusRingClasses,
          'focus-visible:ring-inset focus-visible:ring-offset-0',
        )}
      >
        <span className="min-w-0 wrap-anywhere">{label}</span>
        {off ? <span className="shrink-0 text-xs font-normal">({t('off')})</span> : null}
      </button>
    );
  };
  return (
    <nav aria-label={t('choose_group')} className="w-64 shrink-0 border-e border-border pb-4">
      <div className="mb-2 flex items-center justify-between gap-2 border-b border-border px-4 py-4">
        <h2 className="text-base font-semibold">{t('list')}</h2>
        {add}
      </div>
      <ul>
        {groupsOf(tasks).map(({ module }) => (
          <li key={module} className="flex">
            {entry({ module }, words.module(module))}
          </li>
        ))}
      </ul>
      {custom.length > 0 ? (
        <>
          <h3 id={customId} className="mx-4 mt-3 mb-1 border-t border-border pt-3 text-sm font-medium">
            {t('custom')}
          </h3>
          <ul aria-labelledby={customId}>
            {custom.map((task) => (
              <li key={task.id} className="flex items-center pe-2">
                {entry({ task: task.id }, words.name(task), !task.active)}
                <TaskMenu task={task} actions={actions} />
              </li>
            ))}
          </ul>
        </>
      ) : null}
    </nav>
  );
}

/** The side list on a narrow screen. */
function GroupSelect({ tasks, shown, onShow }: { tasks: readonly CompanyTask[]; shown: Shown; onShow: (shown: Shown) => void }) {
  const words = useCompanyTasksWords();
  const { t } = words;
  const custom = tasks.filter((task) => !task.ready_made);
  const entries: { shown: Shown; label: string; custom: boolean }[] = [
    ...groupsOf(tasks).map(({ module }) => ({ shown: { module }, label: words.module(module), custom: false })),
    ...custom.map((task) => ({ shown: { task: task.id }, label: words.name(task), custom: true })),
  ];
  const options = (wanted: boolean) =>
    entries
      .filter((entry) => entry.custom === wanted)
      .map((entry) => (
        <option key={shownKey(entry.shown)} value={shownKey(entry.shown)}>
          {entry.label}
        </option>
      ));
  return (
    <Field label={t('list')} className="min-w-0 grow">
      {(control) => (
        <Select
          {...control}
          name="group"
          value={shownKey(shown)}
          onChange={(event) => {
            const entry = entries.find((one) => shownKey(one.shown) === event.target.value);
            if (entry) onShow(entry.shown);
          }}
        >
          {options(false)}
          {custom.length > 0 ? <optgroup label={t('custom')}>{options(true)}</optgroup> : null}
        </Select>
      )}
    </Field>
  );
}

function TaskMenu({ task, actions }: { task: CompanyTask; actions: Actions }) {
  const { t, name } = useCompanyTasksWords();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="ghost" size="icon" aria-label={t('menu_named', { name: name(task) })} disabled={actions.busy === task.id}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onSelect={() => actions.onEdit(task)}>{t('edit')}</DropdownMenuItem>
        <DropdownMenuItem onSelect={() => actions.onToggle(task)}>{t(task.active ? 'turn_off' : 'turn_on')}</DropdownMenuItem>
        <DropdownMenuItem className="text-danger-fg" onSelect={() => actions.onDelete(task)}>
          {t('delete')}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function TaskRows({
  tasks,
  wide,
  actions,
  onDoerSaved,
  onReload,
}: {
  tasks: readonly CompanyTask[];
  wide: boolean;
  actions: Actions;
  onDoerSaved: (task: CompanyTask, who: string) => void;
  onReload: () => void;
}) {
  const words = useCompanyTasksWords();
  const { t } = words;
  const [assigning, setAssigning] = useState<string | null>(null);

  const nameOf = (task: CompanyTask) => (
    <span className="flex flex-col items-start gap-1">
      <span className="wrap-anywhere">{words.name(task)}</span>
      {task.active ? null : (
        <span className="flex flex-wrap items-center gap-1.5">
          <Badge tone="muted" icon={CircleMinusIcon}>
            {t('off')}
          </Badge>
          <span className="text-xs font-normal text-muted-foreground">{t('off_note')}</span>
        </span>
      )}
      {task.ready_made ? <span className="text-xs font-normal text-muted-foreground">{t('example')}</span> : null}
    </span>
  );
  const doerOf = (task: CompanyTask) =>
    assigning === task.id ? (
      <RowDoer
        task={task}
        onClose={() => setAssigning(null)}
        onReload={() => {
          setAssigning(null);
          onReload();
        }}
        onSaved={(saved) => {
          setAssigning(null);
          onDoerSaved(saved, words.doer(saved.assignee));
        }}
      />
    ) : (
      <span className="flex flex-col items-start gap-1">
        <button
          type="button"
          aria-label={t('assign_named', { name: words.name(task), who: words.doer(task.assignee) })}
          onClick={() => setAssigning(task.id)}
          className={cn('group inline-flex cursor-pointer items-center gap-1.5 rounded-input text-start hover:text-primary max-md:min-h-11', focusRingClasses)}
        >
          {isUnassigned(task.assignee) ? (
            <>
              <PlusIcon className="size-3.5 shrink-0" aria-hidden="true" />
              {t('assign_first')}
            </>
          ) : (
            <>
              <span className="wrap-anywhere">{words.doer(task.assignee)}</span>
              <PencilIcon className="size-3.5 shrink-0 text-muted-foreground group-hover:text-primary" aria-hidden="true" />
            </>
          )}
        </button>
        <Missing task={task} />
      </span>
    );

  if (!wide) {
    return (
      <ul className="divide-y divide-border">
        {tasks.map((task) => (
          <li key={task.id} className="flex flex-col gap-3 p-4">
            <div className="flex items-start justify-between gap-2 font-medium">
              {nameOf(task)}
              <TaskMenu task={task} actions={actions} />
            </div>
            {task.details ? <p className="text-sm whitespace-pre-line text-muted-foreground wrap-anywhere">{task.details}</p> : null}
            <dl className="flex flex-col gap-3 text-sm">
              {(
                [
                  ['assignee', doerOf(task)],
                  ['due', words.due(task.due_days)],
                  ['used', <UsedIn key="used" uses={task.used_by} />],
                ] as const
              ).map(([label, value]) => (
                <div key={label}>
                  <dt className="text-xs text-muted-foreground">{t(`col.${label}`)}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
          </li>
        ))}
      </ul>
    );
  }
  return (
    <TableRegion label={t('list')} className="rounded-none border-0">
      <table className="w-full text-sm">
        <thead className="text-muted-foreground">
          <tr>
            {(['name', 'details', 'assignee', 'due', 'used'] as const).map((column) => (
              <th key={column} scope="col" className={cn(thClasses, 'text-xs')}>
                {t(`col.${column}`)}
              </th>
            ))}
            <th scope="col" className={thClasses}>
              <span className="sr-only">{t('col.actions')}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {tasks.map((task) => (
            <tr key={task.id} className="border-t border-border">
              <th scope="row" className={cn(thClasses, 'min-w-40 align-top')}>
                {nameOf(task)}
              </th>
              <td className={cn(tdClasses, 'max-w-60 min-w-32')}>
                {task.details ? <span className="line-clamp-3 whitespace-pre-line text-muted-foreground wrap-anywhere">{task.details}</span> : <span className="text-muted-foreground">-</span>}
              </td>
              <td className={cn(tdClasses, 'min-w-48')}>{doerOf(task)}</td>
              <td className={cn(tdClasses, 'whitespace-nowrap')}>{words.due(task.due_days)}</td>
              <td className={cn(tdClasses, 'min-w-40')}>
                <UsedIn uses={task.used_by} />
              </td>
              <td className={cn(tdClasses, 'py-1.5 text-end')}>
                <TaskMenu task={task} actions={actions} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** Nobody does it today: why, and who gets it until somebody is chosen. */
function Missing({ task }: { task: CompanyTask }) {
  const { missing } = useCompanyTasksWords();
  const text = missing(task.assignee);
  if (!text) return null;
  return (
    <span className="flex items-start gap-1.5 text-xs text-warning-fg">
      <TriangleAlertIcon className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      {text}
    </span>
  );
}
