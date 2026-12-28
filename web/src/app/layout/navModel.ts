import {
  BanknoteIcon,
  CalendarCheckIcon,
  CalendarClockIcon,
  CalendarDaysIcon,
  ChartColumnIcon,
  FileBadgeIcon,
  FileTextIcon,
  GavelIcon,
  HomeIcon,
  InboxIcon,
  KeyRoundIcon,
  ListTodoIcon,
  type LucideIcon,
  MailIcon,
  PackageCheckIcon,
  ReceiptTextIcon,
  SettingsIcon,
  TimerIcon,
  TimerOffIcon,
  TreePalmIcon,
  UserRoundIcon,
  UsersIcon,
  WalletIcon,
} from 'lucide-react';

/** One page of a section: a tab above the page (`SectionTabs`). */
export type NavPage = { href: string; labelKey: string };

/** A place in the navigation: the pages it opens, and the other addresses that belong to it. */
type NavPlace = {
  labelKey: string;
  /** The entry opens the first of these that the reader may list. */
  pages: readonly NavPage[];
  /** Addresses without a tab of their own that still mark this place (a parent path covers what is under it). */
  also?: readonly string[];
};

export type NavEntry = NavPlace & {
  icon: LucideIcon;
  /** How the current entry looks: `leaf` = filled, `section` = outlined (a section with pages of its own). */
  look: 'leaf' | 'section';
  /** Always shown under the entry while the navigation is open. */
  sub?: readonly NavPlace[];
  /** A live count after the label (the tasks badge, T-0148). */
  badge?: 'tasks';
};

export type NavGroup = { labelKey?: string; entries: readonly NavEntry[] };

const single = (href: string, labelKey: string, icon: LucideIcon): NavEntry => ({
  labelKey,
  icon,
  look: 'leaf',
  pages: [{ href, labelKey }],
});

/** «المهام» (T-0148 W1): everyone has tasks (assigned to him or given by him); badge = overdue + due today. */
const TASKS: NavEntry = { ...single('/tasks', 'nav.tasks', ListTodoIcon), badge: 'tasks' };

/**
 * The company menu (T-0278 S1), in the approved order. A section we have no page for is not listed at all; when its
 * first page arrives it goes back to its approved place: government relations after the employees; accounting and
 * workflow automation after payroll; apps after the analytics; then the groups «المواهب» and «السفر والمزايا»
 * (`labelKey` of a group). An entry is listed only when the reader holds what one of its pages needs
 * (`routePermissions.ts`, T-0141). Hiding is convenience only: a deep link shows the denied state (ux/README §2).
 */
export const COMPANY_NAV: readonly NavGroup[] = [
  {
    entries: [
      single('/', 'nav.home', HomeIcon),
      {
        labelKey: 'nav.approvals.group',
        icon: InboxIcon,
        look: 'leaf',
        pages: [
          { href: '/requests', labelKey: 'nav.approvals.mine' },
          { href: '/approvals', labelKey: 'nav.approvals.inbox' },
          { href: '/all-requests', labelKey: 'nav.approvals.all' },
        ],
      },
      {
        labelKey: 'nav.people.group',
        icon: UsersIcon,
        look: 'section',
        pages: [
          { href: '/people/employees', labelKey: 'nav.people.list' },
          { href: '/people/org', labelKey: 'nav.people.org' },
          { href: '/people/structure', labelKey: 'nav.people.structure' },
          { href: '/people/chart', labelKey: 'nav.people.chart' },
          { href: '/people/positions', labelKey: 'nav.people.positions' },
          { href: '/people/job-changes', labelKey: 'nav.people.jobChanges' },
          { href: '/people/expiring-documents', labelKey: 'nav.people.expiring' },
          { href: '/people/contract-reviews', labelKey: 'nav.people.contractReviews' },
          { href: '/loans/manage', labelKey: 'nav.people.loans' },
          { href: '/custody/assets', labelKey: 'nav.people.custody' },
          { href: '/custody/requests', labelKey: 'nav.people.custodyRequests' },
          { href: '/discipline/violations', labelKey: 'nav.people.discipline' },
          { href: '/letters/manage', labelKey: 'nav.people.letters' },
        ],
        also: ['/people', '/loans', '/custody', '/discipline', '/letters'],
      },
      {
        labelKey: 'nav.time.group',
        icon: CalendarDaysIcon,
        look: 'section',
        pages: [
          { href: '/time/board', labelKey: 'nav.time.board' },
          { href: '/time/issues', labelKey: 'nav.time.issues' },
          { href: '/time/sheet', labelKey: 'nav.time.sheet' },
          { href: '/time/roster', labelKey: 'nav.time.roster' },
          { href: '/time/punches', labelKey: 'nav.time.punches' },
          { href: '/leave/calendar', labelKey: 'nav.leave.calendar' },
          { href: '/leave/balances', labelKey: 'nav.leave.balances' },
        ],
      },
      {
        labelKey: 'nav.payroll.group',
        icon: BanknoteIcon,
        look: 'section',
        pages: [],
        sub: [
          {
            labelKey: 'nav.payroll.group',
            pages: [
              { href: '/payroll/runs', labelKey: 'nav.payroll.runs' },
              { href: '/payroll/month', labelKey: 'nav.payroll.month' },
              { href: '/payroll/corrections', labelKey: 'nav.payroll.corrections' },
              { href: '/payroll/names', labelKey: 'nav.payroll.names' },
            ],
            also: ['/payroll'],
          },
          { labelKey: 'nav.payroll.eos', pages: [{ href: '/eos/settlements', labelKey: 'nav.payroll.eos' }], also: ['/eos'] },
        ],
      },
      { ...single('/reports', 'nav.reports', ChartColumnIcon), look: 'section' },
    ],
  },
];

/** The foot of the company menu: what is about the reader himself, then the settings. */
export const COMPANY_NAV_FOOT: NavGroup = {
  entries: [
    TASKS,
    {
      labelKey: 'nav.me.group',
      icon: UserRoundIcon,
      look: 'section',
      pages: [
        { href: '/me', labelKey: 'nav.me.home' },
        { href: '/me/payslips', labelKey: 'nav.me.payslips' },
        { href: '/leave/mine', labelKey: 'nav.leave.mine' },
        { href: '/me/schedule', labelKey: 'nav.me.schedule' },
        { href: '/time/attendance', labelKey: 'nav.time.mine' },
        { href: '/time/short-absences', labelKey: 'nav.time.short' },
        { href: '/time/overtime-requests', labelKey: 'nav.time.overtime' },
        { href: '/letters/mine', labelKey: 'nav.approvals.letters' },
        { href: '/custody/mine', labelKey: 'nav.approvals.custody' },
        { href: '/loans/mine', labelKey: 'nav.approvals.loans' },
        { href: '/me/violations', labelKey: 'nav.me.violations' },
        { href: '/me/access', labelKey: 'nav.me.access' },
        { href: '/me/email', labelKey: 'nav.me.email' },
      ],
      // The short addresses of his own pages.
      also: ['/leave', '/time'],
    },
    {
      // One entry for every company setting (T-0146, spec 08 §4 D3): the settings pages are reached from the hub
      // and keep their own addresses.
      ...single('/admin/settings', 'nav.admin.settings', SettingsIcon),
      also: [
        '/admin',
        '/settings',
        '/people/work-locations',
        '/people/business-units',
        '/people/grades',
        '/people/areas',
        '/people/fields',
        '/people/prehire-form',
        '/people/groups',
        '/discipline/table',
      ],
    },
  ],
};

/**
 * The menu of a user whose roles all are self-service (`employee`): his home at `/` and his own
 * screens only, one entry each — no company lists or admin pages he could only open to a "denied" state.
 */
export const SELF_SERVICE_NAV: readonly NavGroup[] = [
  { entries: [single('/', 'nav.me.home', HomeIcon), TASKS] },
  {
    labelKey: 'nav.me.group',
    entries: [
      single('/me/payslips', 'nav.me.payslips', ReceiptTextIcon),
      single('/leave/mine', 'nav.leave.mine', TreePalmIcon),
      single('/me/schedule', 'nav.me.schedule', CalendarClockIcon),
      single('/time/attendance', 'nav.time.mine', CalendarCheckIcon),
      single('/time/short-absences', 'nav.time.short', TimerOffIcon),
      single('/time/overtime-requests', 'nav.time.overtime', TimerIcon),
      single('/requests', 'nav.approvals.mine', FileTextIcon),
      single('/letters/mine', 'nav.approvals.letters', FileBadgeIcon),
      single('/custody/mine', 'nav.approvals.custody', PackageCheckIcon),
      single('/loans/mine', 'nav.approvals.loans', WalletIcon),
      single('/me/violations', 'nav.me.violations', GavelIcon),
      single('/me/access', 'nav.me.access', KeyRoundIcon),
      single('/me/email', 'nav.me.email', MailIcon),
    ],
  },
];

const INBOX = single('/approvals', 'nav.approvals.inbox', InboxIcon);

/** The employee's menu with «الموافقات» after «طلباتي». */
export const withInbox = (groups: readonly NavGroup[]): NavGroup[] =>
  groups.map((group) => ({
    ...group,
    entries: group.entries.flatMap((entry) => (entry.pages[0]?.href === '/requests' ? [entry, INBOX] : [entry])),
  }));

type May = (href: string) => boolean;

/** The groups with only the pages the reader may list; an entry or a group left empty disappears. */
export function visibleGroups(groups: readonly NavGroup[], may: May): NavGroup[] {
  const pagesOf = <T extends NavPlace>(place: T): T => ({ ...place, pages: place.pages.filter((page) => may(page.href)) });
  return groups
    .map((group) => ({
      ...group,
      entries: group.entries
        .map((entry) => ({ ...pagesOf(entry), ...(entry.sub ? { sub: entry.sub.map(pagesOf).filter((sub) => sub.pages.length > 0) } : {}) }))
        .filter((entry) => entry.pages.length > 0 || (entry.sub?.length ?? 0) > 0),
    }))
    .filter((group) => group.entries.length > 0);
}

/** Where an entry leads: its first page, or the first page of its first sub-entry. */
export const hrefOf = (entry: NavEntry): string => entry.pages[0]?.href ?? entry.sub?.[0]?.pages[0]?.href ?? '/';

export const trimPath = (path: string): string => path.replace(/\/+$/, '') || '/';

export type NavPosition = { entry: NavEntry; sub?: NavPlace };

/** The place a page belongs to: the longest address that covers it wins (`/people/grades` is a setting, not a list). */
export function positionOf(groups: readonly NavGroup[], path: string): NavPosition | null {
  const at = trimPath(path);
  let best: NavPosition | null = null;
  let length = 0;
  const look = (place: NavPlace, position: NavPosition) => {
    for (const href of [...place.pages.map((page) => page.href), ...(place.also ?? [])]) {
      if ((at === href || (href !== '/' && at.startsWith(`${href}/`))) && href.length > length) {
        best = position;
        length = href.length;
      }
    }
  };
  for (const { entries } of groups) {
    for (const entry of entries) {
      look(entry, { entry });
      for (const sub of entry.sub ?? []) look(sub, { entry, sub });
    }
  }
  return best;
}
