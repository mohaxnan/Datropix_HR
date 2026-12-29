import { cva } from 'class-variance-authority';
import {
  FilePenLineIcon,
  ArrowLeftRightIcon,
  BriefcaseIcon,
  CalendarCheckIcon,
  ChartColumnIcon,
  ClipboardCheckIcon,
  ClipboardListIcon,
  ClockIcon,
  FingerprintIcon,
  CalendarClockIcon,
  CalendarDaysIcon,
  FileSearchIcon,
  FileTextIcon,
  HomeIcon,
  InboxIcon,
  type LucideIcon,
  NetworkIcon,
  TimerIcon,
  TimerOffIcon,
  TreePalmIcon,
  SettingsIcon,
  UsersIcon,
  UsersRoundIcon,
  WalletCardsIcon,
  BanknoteIcon,
  CalculatorIcon,
  HandCoinsIcon,
  WalletIcon,
  PackageIcon,
  PackageOpenIcon,
  PackageCheckIcon,
  GavelIcon,
  FileBadgeIcon,
  FilesIcon,
  ReceiptTextIcon,
  KeyRoundIcon,
  MailIcon,
  UserRoundIcon,
  CalendarRangeIcon,
  ListChecksIcon,
  ListTodoIcon,
  ListTreeIcon,
  TagsIcon,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
import { TaskNavBadge } from '@/modules/tasks/TaskNavBadge';
import { mayListRoute } from '../routePermissions';
import { Link, isCurrentPath } from '../router';

/** One style for every navigation item: hover, current page and a visible keyboard focus ring. */
export const navItemVariants = cva(
  'flex h-(--control-height) items-center gap-3 rounded-input px-3 text-sm font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-sidebar',
  {
    variants: {
      current: {
        true: 'bg-sidebar-accent text-sidebar-accent-foreground',
        false: 'text-sidebar-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground',
      },
    },
    defaultVariants: { current: false },
  },
);

/** `exact`: current only on that very path (a parent path like `/me` would also match `/me/payslips`). */
type NavItem = {
  href: string;
  labelKey: string;
  icon: LucideIcon;
  exact?: boolean;
  also?: readonly string[];
  /** A live count after the label (the tasks badge, T-0148). */
  badge?: 'tasks';
};

/** «المهام» (T-0148 W1): everyone has tasks (assigned to him or given by him); badge = overdue + due today. */
const TASKS_ITEM: NavItem = { href: '/tasks', labelKey: 'nav.tasks', icon: ListTodoIcon, badge: 'tasks' };

/** Pages opened from the settings hub that live outside `/admin/settings` (the menu marks «الإعدادات»). */
const SETTINGS_AREA = [
  '/admin/company',
  '/people/work-locations',
  '/people/business-units',
  '/people/grades',
  '/people/areas',
  // The new-hire form (T-0264 S1), next to the employee fields in the hub.
  '/people/prehire-form',
  '/people/groups',
  '/admin/roles',
  '/admin/users',
  '/admin/request-types',
  '/admin/leave',
  '/admin/time',
  '/discipline/table',
  '/admin/letter-templates',
  '/admin/alerts',
  '/admin/audit',
] as const;
type NavGroup = { labelKey?: string; items: NavItem[] };

/** The employee's own screens (T-0126): in everyone's menu, and the whole menu of a self-service-only user. */
const SELF_SERVICE_GROUP: NavGroup = {
  labelKey: 'nav.me.group',
  items: [
    { href: '/me', labelKey: 'nav.me.home', icon: UserRoundIcon, exact: true },
    { href: '/me/schedule', labelKey: 'nav.me.schedule', icon: CalendarClockIcon },
    { href: '/me/payslips', labelKey: 'nav.me.payslips', icon: ReceiptTextIcon },
    { href: '/me/violations', labelKey: 'nav.me.violations', icon: GavelIcon },
    { href: '/me/access', labelKey: 'nav.me.access', icon: KeyRoundIcon },
    { href: '/me/email', labelKey: 'nav.me.email', icon: MailIcon },
  ],
};

/**
 * The menu of a user whose roles all are self-service (`employee`): his home at `/` and his own
 * screens only — no company lists or admin pages he could only open to a "denied" state.
 */
const SELF_SERVICE_NAV: NavGroup[] = [
  { items: [{ href: '/', labelKey: 'nav.me.home', icon: HomeIcon }, TASKS_ITEM] },
  {
    labelKey: 'nav.me.group',
    items: [
      { href: '/me/payslips', labelKey: 'nav.me.payslips', icon: ReceiptTextIcon },
      { href: '/leave/mine', labelKey: 'nav.leave.mine', icon: TreePalmIcon },
      { href: '/me/schedule', labelKey: 'nav.me.schedule', icon: CalendarClockIcon },
      { href: '/time/attendance', labelKey: 'nav.time.mine', icon: CalendarCheckIcon },
      { href: '/time/short-absences', labelKey: 'nav.time.short', icon: TimerOffIcon },
      { href: '/time/overtime-requests', labelKey: 'nav.time.overtime', icon: TimerIcon },
      { href: '/requests', labelKey: 'nav.approvals.mine', icon: FileTextIcon },
      { href: '/letters/mine', labelKey: 'nav.approvals.letters', icon: FileBadgeIcon },
      { href: '/custody/mine', labelKey: 'nav.approvals.custody', icon: PackageCheckIcon },
      { href: '/loans/mine', labelKey: 'nav.approvals.loans', icon: WalletIcon },
      { href: '/me/violations', labelKey: 'nav.me.violations', icon: GavelIcon },
      { href: '/me/access', labelKey: 'nav.me.access', icon: KeyRoundIcon },
      { href: '/me/email', labelKey: 'nav.me.email', icon: MailIcon },
    ],
  },
];

/**
 * Navigation entries, in groups. Modules add theirs here as screens arrive (one list for side nav +
 * mobile drawer). An item is listed only when the user holds what its route needs (`routePermissions.ts`,
 * T-0141); a group left empty disappears. Hiding is convenience only — a deep link shows the denied state
 * (ux/README §2).
 */
const NAV_GROUPS: NavGroup[] = [
  { items: [{ href: '/', labelKey: 'nav.home', icon: HomeIcon }, TASKS_ITEM] },
  SELF_SERVICE_GROUP,
  {
    labelKey: 'nav.people.group',
    items: [
      { href: '/people/employees', labelKey: 'nav.people.employees', icon: UsersIcon },
      { href: '/people/org', labelKey: 'nav.people.org', icon: NetworkIcon },
      { href: '/people/structure', labelKey: 'nav.people.structure', icon: ListTreeIcon },
      { href: '/people/chart', labelKey: 'nav.people.chart', icon: UsersRoundIcon },
      { href: '/people/positions', labelKey: 'nav.people.positions', icon: BriefcaseIcon },
      { href: '/people/job-changes', labelKey: 'nav.people.jobChanges', icon: ArrowLeftRightIcon },
      { href: '/people/expiring-documents', labelKey: 'nav.people.expiring', icon: CalendarClockIcon },
      { href: '/people/contract-reviews', labelKey: 'nav.people.contractReviews', icon: CalendarCheckIcon },
      { href: '/custody/assets', labelKey: 'nav.people.custody', icon: PackageIcon },
      { href: '/custody/requests', labelKey: 'nav.people.custodyRequests', icon: PackageOpenIcon },
      { href: '/discipline/violations', labelKey: 'nav.people.discipline', icon: GavelIcon },
      { href: '/letters/manage', labelKey: 'nav.people.letters', icon: FilesIcon },
    ],
  },
  {
    labelKey: 'nav.approvals.group',
    items: [
      { href: '/requests', labelKey: 'nav.approvals.mine', icon: FileTextIcon },
      { href: '/approvals', labelKey: 'nav.approvals.inbox', icon: InboxIcon },
      { href: '/all-requests', labelKey: 'nav.approvals.all', icon: FileSearchIcon },
      { href: '/loans/mine', labelKey: 'nav.approvals.loans', icon: WalletIcon },
      { href: '/custody/mine', labelKey: 'nav.approvals.custody', icon: PackageCheckIcon },
      { href: '/letters/mine', labelKey: 'nav.approvals.letters', icon: FileBadgeIcon },
    ],
  },
  {
    labelKey: 'nav.leave.group',
    items: [
      { href: '/leave/mine', labelKey: 'nav.leave.mine', icon: TreePalmIcon },
      { href: '/leave/calendar', labelKey: 'nav.leave.calendar', icon: CalendarDaysIcon },
      { href: '/leave/balances', labelKey: 'nav.leave.balances', icon: WalletCardsIcon },
    ],
  },
  {
    labelKey: 'nav.time.group',
    items: [
      { href: '/time/attendance', labelKey: 'nav.time.mine', icon: CalendarCheckIcon },
      { href: '/time/short-absences', labelKey: 'nav.time.short', icon: TimerOffIcon },
      { href: '/time/overtime-requests', labelKey: 'nav.time.overtime', icon: TimerIcon },
      { href: '/time/board', labelKey: 'nav.time.board', icon: ClockIcon },
      { href: '/time/roster', labelKey: 'nav.time.roster', icon: CalendarRangeIcon },
      { href: '/time/punches', labelKey: 'nav.time.punches', icon: FingerprintIcon },
      { href: '/time/issues', labelKey: 'nav.time.issues', icon: ClipboardCheckIcon },
      { href: '/time/sheet', labelKey: 'nav.time.sheet', icon: ClipboardListIcon },
    ],
  },
  {
    labelKey: 'nav.payroll.group',
    items: [
      { href: '/payroll/month', labelKey: 'nav.payroll.month', icon: ListChecksIcon },
      { href: '/payroll/runs', labelKey: 'nav.payroll.runs', icon: BanknoteIcon },
      { href: '/payroll/corrections', labelKey: 'nav.payroll.corrections', icon: FilePenLineIcon },
      { href: '/payroll/names', labelKey: 'nav.payroll.names', icon: TagsIcon },
      { href: '/loans/manage', labelKey: 'nav.payroll.loans', icon: HandCoinsIcon },
      { href: '/eos/settlements', labelKey: 'nav.payroll.eos', icon: CalculatorIcon },
    ],
  },
  { items: [{ href: '/reports', labelKey: 'nav.reports', icon: ChartColumnIcon }] },
  {
    labelKey: 'nav.admin.group',
    items: [
      // One entry for every company setting (T-0146, spec 08 §4 D3): the admin pages are reached from the
      // hub; their own addresses stay the same, and the entry is marked current on any of them.
      { href: '/admin/settings', labelKey: 'nav.admin.settings', icon: SettingsIcon, also: SETTINGS_AREA },
    ],
  },
];

const INBOX_ITEM: NavItem = { href: '/approvals', labelKey: 'nav.approvals.inbox', icon: InboxIcon };

/**
 * True when someone with only the employee's own menu has a request to decide: a department head or a
 * direct manager needs no other role for it (T-0184). One row of the inbox answers it; asked again on
 * another page until something is there, then the entry stays for the visit. A failure shows nothing.
 */
function useSomethingToApprove(enabled: boolean, currentPath: string): boolean {
  const client = useApiClient();
  const [found, setFound] = useState(false);
  const ask = enabled && !found;
  useEffect(() => {
    if (!ask) return;
    let active = true;
    void callApi(() => client.GET('/v1/approvals/inbox', { params: { query: { limit: 1 } } })).then((outcome) => {
      if (active && outcome.ok && outcome.data.items.length > 0) setFound(true);
    });
    return () => {
      active = false;
    };
  }, [client, ask, currentPath]);
  return enabled && (found || isCurrentPath(INBOX_ITEM.href, currentPath));
}

/** The employee's menu with «الموافقات» after «طلباتي». */
const withInbox = (groups: NavGroup[]): NavGroup[] =>
  groups.map((group) => ({ ...group, items: group.items.flatMap((item) => (item.href === '/requests' ? [item, INBOX_ITEM] : [item])) }));

type NavLinksProps = {
  /** Path of the page being shown; marks the current item. */
  currentPath: string;
  /** Called after an item is chosen (the mobile drawer closes itself with it). */
  onNavigate?: () => void;
};

export function NavLinks({ currentPath, onNavigate }: NavLinksProps) {
  const { t } = useTranslation();
  const permissions = usePermissions();
  const allowed = (item: NavItem) => mayListRoute(item.href, permissions.can);
  const selfService = useSelfServiceOnly();
  const approves = useSomethingToApprove(selfService, currentPath);
  const groups = (selfService ? (approves ? withInbox(SELF_SERVICE_NAV) : SELF_SERVICE_NAV) : NAV_GROUPS)
    .map((group) => ({ ...group, items: group.items.filter(allowed) }))
    .filter((group) => group.items.length > 0);
  return (
    <nav aria-label={t('nav.label')} className="flex flex-col gap-4 p-2">
      {groups.map((group, index) => {
        const headingId = group.labelKey ? `nav-group-${index}` : undefined;
        return (
          <div key={group.labelKey ?? index} className="flex flex-col gap-1">
            {group.labelKey ? (
              // A label, not a heading: the page's own <h1> stays the first heading users reach.
              <p id={headingId} className="px-3 pt-2 text-xs font-semibold text-muted-foreground">
                {t(group.labelKey)}
              </p>
            ) : null}
            <ul aria-labelledby={headingId} className="flex flex-col gap-1">
              {group.items.map(({ href, labelKey, icon: Icon, exact, also, badge }) => {
                const current = exact
                  ? currentPath.replace(/\/+$/, '') === href
                  : isCurrentPath(href, currentPath) || (also ?? []).some((path) => isCurrentPath(path, currentPath));
                return (
                  <li key={href}>
                    <Link
                      href={href}
                      aria-current={current ? 'page' : undefined}
                      className={navItemVariants({ current })}
                      onClick={onNavigate}
                    >
                      <Icon className="size-4" aria-hidden="true" />
                      {t(labelKey)}
                      {badge === 'tasks' ? (
                        <>
                          {' '}
                          <TaskNavBadge />
                        </>
                      ) : null}
                    </Link>
                  </li>
                );
              })}
            </ul>
          </div>
        );
      })}
    </nav>
  );
}
