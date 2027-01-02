import { HistoryIcon, UsersIcon, CalendarOffIcon, CalendarRangeIcon, CheckIcon, ChevronLeftIcon, ClipboardListIcon, DownloadIcon, EllipsisVerticalIcon, FileSpreadsheetIcon, FlaskConicalIcon, ListChecksIcon, SendIcon, SettingsIcon, Undo2Icon, UserPlusIcon, XIcon } from 'lucide-react';
import { DropdownMenu as Menu } from 'radix-ui';
import { Fragment, type ReactNode, type RefObject, useRef } from 'react';
import { navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger, menuItemClasses } from '@/components/ui/dropdown-menu';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { REPORT_PATHS } from '@/modules/reports/paths';
import { filtersQuery } from '@/modules/reports/reportsModel';
import type { PayGroup } from '../payGroups/payGroupsModel';
import { PAYROLL_PATHS } from '../paths';
import { mustRecalculate } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';
import { useRunFiles } from '../run/runFiles';
import { maySkip } from '../skip/skipModel';
import { isTrial } from '../trial/trialModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { GroupTasks } from './useGroupTasks';

interface Item {
  key: string;
  icon: ReactNode;
  label: string;
  onSelect: () => void;
}
const itemClasses = 'min-h-9 max-md:min-h-11';

/** What can be done with the run of the row, for whom it works: the questions are asked on its own page, where its figures are. */
function useRunItems(run: PayrollRun, { group, later, decides, tasks, ask }: { group: PayGroup; later: boolean; decides: boolean; tasks: GroupTasks; ask: (open: () => void) => void }): Item[][] {
  const { t } = usePayrollTranslation();
  const files = useRunFiles(run);
  const go = (href: string) => () => navigate(href);
  const trial = isTrial(run);
  const maySend = run.status === 'CALCULATED' && !mustRecalculate(run) && !trial && tasks.mayRun(group);
  return [
    [
      ...(maySend ? [{ key: 'send', icon: <SendIcon className="rtl:-scale-x-100" aria-hidden="true" />, label: t('landing.menu.send'), onSelect: go(PAYROLL_PATHS.runAsk(run.id, 'send')) }] : []),
      ...(decides && run.status === 'REVIEWED'
        ? [
            { key: 'approve', icon: <CheckIcon aria-hidden="true" />, label: t('landing.menu.approve'), onSelect: go(PAYROLL_PATHS.runAsk(run.id, 'approve')) },
            { key: 'reject', icon: <XIcon aria-hidden="true" />, label: t('landing.menu.reject'), onSelect: go(PAYROLL_PATHS.runAsk(run.id, 'reject')) },
          ]
        : []),
    ],
    [
      ...(tasks.mayManage(group) && maySkip(run) && !trial ? [{ key: 'skip', icon: <CalendarOffIcon aria-hidden="true" />, label: t('skip.button'), onSelect: () => ask(() => tasks.open({ what: 'skip', run })) }] : []),
      ...(mayUnskip(run, later, group, tasks) ? [{ key: 'unskip', icon: <Undo2Icon aria-hidden="true" />, label: t('skip.undo.button'), onSelect: () => ask(() => tasks.open({ what: 'unskip', run })) }] : []),
    ],
    [
      // Once it is locked or skipped nobody comes to it any more.
      ...(run.status === 'LOCKED' || run.status === 'SKIPPED' ? [] : [{ key: 'added', icon: <UsersIcon aria-hidden="true" />, label: t('addedPeople.open'), onSelect: () => ask(() => tasks.open({ what: 'added', run })) }]),
      { key: 'activity', icon: <HistoryIcon aria-hidden="true" />, label: t('runLog.title'), onSelect: () => ask(() => tasks.open({ what: 'activity', run })) },
    ],
    [
      ...(files.handover ? [{ key: 'handover', icon: <ClipboardListIcon aria-hidden="true" />, label: t('hs.title'), onSelect: go(PAYROLL_PATHS.handover(run.id)) }] : []),
      ...(files.bankFile ? [{ key: 'bank', icon: <DownloadIcon aria-hidden="true" />, label: t('run.wps'), onSelect: () => ask(() => tasks.open({ what: 'bankFile', run })) }] : []),
      ...(files.report ? [{ key: 'report', icon: <FileSpreadsheetIcon aria-hidden="true" />, label: t('run.report'), onSelect: go(`${REPORT_PATHS.report('PAYROLL')}${filtersQuery({ legal_entity_id: run.legal_entity_id, run_id: run.id })}`) }] : []),
    ],
  ];
}

/** A skipped month is taken back while no later month has a run: the server refuses it after that. */
export const mayUnskip = (run: PayrollRun, later: boolean, group: PayGroup, tasks: GroupTasks): boolean => run.status === 'SKIPPED' && !later && tasks.mayManage(group);

interface MenuProps {
  group: PayGroup;
  name: string;
  month: string;
  tasks: GroupTasks;
  /** The month has no run yet, so a trial run could take it. */
  trial: boolean;
  /** On the page of the group itself. */
  ownPage?: boolean;
  className?: string;
}

/** The ⋮ of a group: what can be done with its run, all its runs, its people, a trial run while one may be made, its settings; each only for whom it works. */
export function GroupMenu({ run, later, decides = false, ...props }: MenuProps & { run: PayrollRun | null; /** A later month has its run. */ later: boolean; /** The run waits for this reader. */ decides?: boolean }) {
  return run ? <RunGroupMenu run={run} later={later} decides={decides} {...props} /> : <MenuOf items={[]} {...props} />;
}

function RunGroupMenu({ run, later, decides, ...props }: MenuProps & { run: PayrollRun; later: boolean; decides: boolean }) {
  // A dialog opens once the menu has given the focus back to its button: that is where the focus returns to later.
  const next = useRef<(() => void) | null>(null);
  const items = useRunItems(run, { group: props.group, later, decides, tasks: props.tasks, ask: (open) => void (next.current = open) });
  return <MenuOf items={items} next={next} run={run} {...props} />;
}

function MenuOf({ items, next: given, run = null, group, name, month, tasks, trial, ownPage = false, className }: MenuProps & { items: Item[][]; run?: PayrollRun | null; next?: RefObject<(() => void) | null> }) {
  const { t } = usePayrollTranslation();
  // A dialog opens once the menu has given the focus back to its button: that is where the focus returns to later.
  const own = useRef<(() => void) | null>(null);
  const next = given ?? own;
  // On its own page the people are in the menu of the head.
  const mayPlace = !ownPage && tasks.mayManage(group) && group.active;
  const mayTry = trial && tasks.mayTry(group);
  const mayWindow = (run !== null || trial) && tasks.mayWindow(group, run);
  const groups = items.filter((part) => part.length > 0);
  if (ownPage && groups.length === 0 && !mayTry && !mayWindow && !tasks.maySettings) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="ghost" size="icon" className={cn('size-8 shrink-0 max-md:size-11', className)} aria-label={t('landing.menu.label', { group: name })}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="min-w-52 overflow-visible p-1.5"
        onCloseAutoFocus={() => {
          next.current?.();
          next.current = null;
        }}
      >
        {groups.map((part, index) => (
          <Fragment key={part[0]!.key}>
            {index > 0 ? <DropdownMenuSeparator /> : null}
            {part.map(({ key, icon, label, onSelect }) => (
              <DropdownMenuItem key={key} className={itemClasses} onSelect={onSelect}>
                {icon}
                {label}
              </DropdownMenuItem>
            ))}
          </Fragment>
        ))}
        {groups.length > 0 && (!ownPage || mayTry || mayWindow || tasks.maySettings) ? <DropdownMenuSeparator /> : null}
        {ownPage ? null : (
          <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => navigate(PAYROLL_PATHS.groupRuns(group.id))}>
            {t('landing.menu.all')}
          </DropdownMenuItem>
        )}
        {mayPlace ? (
          <Menu.Sub>
            <Menu.SubTrigger className={cn(menuItemClasses, 'flex min-h-9 cursor-default items-center justify-between gap-2 rounded-input px-2 py-1.5 text-sm select-none max-md:min-h-11')}>
              {t('landing.menu.people')}
              <ChevronLeftIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
            </Menu.SubTrigger>
            <Menu.SubContent sideOffset={6} className="z-50 min-w-40 rounded-card border border-border bg-popover p-1.5 text-popover-foreground shadow-md">
              <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => { next.current = () => tasks.open({ what: 'place', group }); }}>
                <UserPlusIcon aria-hidden="true" />
                {t('landing.menu.place')}
              </DropdownMenuItem>
            </Menu.SubContent>
          </Menu.Sub>
        ) : null}
        {mayWindow ? (
          <DropdownMenuItem className={itemClasses} onSelect={() => { next.current = () => tasks.open({ what: 'window', group, month }); }}>
            <CalendarRangeIcon aria-hidden="true" />
            {t('landing.menu.window')}
          </DropdownMenuItem>
        ) : null}
        {mayTry ? (
          <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => { next.current = () => tasks.open({ what: 'trial', group, month }); }}>
            <FlaskConicalIcon aria-hidden="true" />
            {t('trial.new')}
          </DropdownMenuItem>
        ) : null}
        {tasks.maySettings ? (
          <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => navigate(PAYROLL_PATHS.payGroup(group.id))}>
            <SettingsIcon aria-hidden="true" />
            {t('landing.menu.settings')}
          </DropdownMenuItem>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** The ⋮ in the head of the page of a group: its people, and the check of the month of its legal entity. */
export function GroupHeadMenu({ group, month, tasks }: { group: PayGroup; month: string; tasks: GroupTasks }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const next = useRef<(() => void) | null>(null);
  const mayPlace = tasks.mayManage(group) && group.active;
  // The check calculates the default group of a legal entity; of another one it would say nothing.
  const mayCheck = group.is_default && can(PERMISSION.payrollRunRead);
  if (!mayPlace && !mayCheck) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="outline" className="w-(--button-height) px-0 max-md:size-11" aria-label={t('landing.menu.head')} title={t('landing.menu.head')}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="p-1.5"
        onCloseAutoFocus={() => {
          next.current?.();
          next.current = null;
        }}
      >
        {mayCheck ? (
          <DropdownMenuItem className={itemClasses} onSelect={() => navigate(PAYROLL_PATHS.month(group.legal_entity_id, month))}>
            <ListChecksIcon aria-hidden="true" />
            {t('landing.menu.check')}
          </DropdownMenuItem>
        ) : null}
        {mayPlace ? (
          <DropdownMenuItem className={itemClasses} onSelect={() => { next.current = () => tasks.open({ what: 'place', group }); }}>
            <UserPlusIcon aria-hidden="true" />
            {t('landing.menu.place')}
          </DropdownMenuItem>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
