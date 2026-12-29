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

/** One page of a section: a link under it in the menu and a tab above the page (`SectionTabs`). */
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
  /** The current entry is outlined, not filled: a section with pages of its own. */
  section?: boolean;
  /** Places of their own inside the section: they lead its list, their other pages follow. */
  sub?: readonly NavPlace[];
  /** Pages of another section that people also look for here: links at the end of the list, nothing else. */
  shortcuts?: readonly NavPage[];
  /** A live count after the label (the tasks badge, T-0148). */
  badge?: 'tasks';
};

export type NavGroup = { labelKey?: string; entries: readonly NavEntry[] };

/** Address -> name, in the order of the list. */
const pagesAt = (names: Readonly<Record<string, string>>): NavPage[] =>
  Object.entries(names).map(([href, labelKey]) => ({ href, labelKey }));

const single = (href: string, labelKey: string, icon: LucideIcon): NavEntry => ({
  labelKey,
  icon,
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
        pages: pagesAt({
          '/requests': 'nav.approvals.mine',
          '/approvals': 'nav.approvals.inbox',
          '/all-requests': 'nav.approvals.all',
        }),
      },
      {
        labelKey: 'nav.people.group',
        icon: UsersIcon,
        section: true,
        pages: pagesAt({
          '/people/employees': 'nav.people.list',
          '/people/org': 'nav.people.org',
          '/people/structure': 'nav.people.structure',
          '/people/chart': 'nav.people.chart',
          '/people/positions': 'nav.people.positions',
          '/people/job-changes': 'nav.people.jobChanges',
          '/people/expiring-documents': 'nav.people.expiring',
          '/people/contract-reviews': 'nav.people.contractReviews',
          '/loans/manage': 'nav.people.loans',
          '/custody/assets': 'nav.people.custody',
          '/custody/requests': 'nav.people.custodyRequests',
          '/discipline/violations': 'nav.people.discipline',
          '/letters/manage': 'nav.people.letters',
        }),
        also: ['/people', '/loans', '/custody', '/discipline', '/letters'],
      },
      {
        labelKey: 'nav.time.group',
        icon: CalendarDaysIcon,
        section: true,
        pages: pagesAt({
          '/time/board': 'nav.time.board',
          '/time/issues': 'nav.time.issues',
          '/time/sheet': 'nav.time.sheet',
          '/time/roster': 'nav.time.roster',
          '/time/punches': 'nav.time.punches',
          '/leave/calendar': 'nav.leave.calendar',
          '/leave/balances': 'nav.leave.balances',
        }),
      },
      {
        labelKey: 'nav.payroll.group',
        icon: BanknoteIcon,
        section: true,
        pages: [],
        sub: [
          {
            labelKey: 'nav.payroll.group',
            pages: pagesAt({
              '/payroll/runs': 'nav.payroll.runs',
              '/payroll/month': 'nav.payroll.month',
              '/payroll/corrections': 'nav.payroll.corrections',
              '/payroll/names': 'nav.payroll.names',
            }),
            also: ['/payroll'],
          },
          { labelKey: 'nav.payroll.eos', pages: pagesAt({ '/eos/settlements': 'nav.payroll.eos' }), also: ['/eos'] },
        ],
        // A loan belongs to the employee's file; the old menu had it here.
        shortcuts: pagesAt({ '/loans/manage': 'nav.people.loans' }),
      },
      { ...single('/reports', 'nav.reports', ChartColumnIcon), section: true },
    ],
  },
  // What is about the reader himself: too long a list for the foot.
  {
    entries: [
      {
        labelKey: 'nav.me.group',
        icon: UserRoundIcon,
        section: true,
        pages: pagesAt({
          '/me': 'nav.me.home',
          '/me/payslips': 'nav.me.payslips',
          '/leave/mine': 'nav.leave.mine',
          '/me/schedule': 'nav.me.schedule',
          '/time/attendance': 'nav.time.mine',
          '/time/short-absences': 'nav.time.short',
          '/time/overtime-requests': 'nav.time.overtime',
          '/letters/mine': 'nav.approvals.letters',
          '/custody/mine': 'nav.approvals.custody',
          '/loans/mine': 'nav.approvals.loans',
          '/me/violations': 'nav.me.violations',
          '/me/access': 'nav.me.access',
          '/me/email': 'nav.me.email',
        }),
        // The short addresses of his own pages.
        also: ['/leave', '/time'],
      },
    ],
  },
];

/** The foot of the company menu, always in sight. */
export const COMPANY_NAV_FOOT: NavGroup = {
  entries: [
    TASKS,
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
        .map((entry) => ({
          ...pagesOf(entry),
          ...(entry.sub ? { sub: entry.sub.map(pagesOf).filter((sub) => sub.pages.length > 0) } : {}),
          ...(entry.shortcuts ? { shortcuts: entry.shortcuts.filter((page) => may(page.href)) } : {}),
        }))
        .filter((entry) => entry.pages.length > 0 || (entry.sub?.length ?? 0) > 0),
    }))
    .filter((group) => group.entries.length > 0);
}

/** Where an entry leads: its first page, or the first page of its first sub-entry. */
export const hrefOf = (entry: NavEntry): string => entry.pages[0]?.href ?? entry.sub?.[0]?.pages[0]?.href ?? '/';

/** The links under an entry: its pages, or its sub-entries and then their other pages. None for an entry that is one page. */
export function linksOf({ pages, sub, shortcuts = [] }: NavEntry): NavPage[] {
  if (!sub) return pages.length > 1 ? [...pages] : [];
  const leading = sub.flatMap(({ labelKey, pages: [first] }) => (first ? [{ href: first.href, labelKey }] : []));
  return [...leading, ...sub.flatMap((place) => place.pages.slice(1)), ...shortcuts];
}

export const trimPath = (path: string): string => path.replace(/\/+$/, '') || '/';

/** `page`: the address in the menu that covers the page, when it is one of the place's own pages. */
export type NavPosition = { entry: NavEntry; sub?: NavPlace; page?: string };

/** The place a page belongs to: the longest address that covers it wins (`/people/grades` is a setting, not a list). */
export function positionOf(groups: readonly NavGroup[], path: string): NavPosition | null {
  const at = trimPath(path);
  let best: NavPosition | null = null;
  let length = 0;
  const look = (place: NavPlace, position: NavPosition) => {
    const pages = place.pages.map((page) => page.href);
    for (const href of [...pages, ...(place.also ?? [])]) {
      if ((at === href || (href !== '/' && at.startsWith(`${href}/`))) && href.length > length) {
        best = { ...position, page: pages.includes(href) ? href : undefined };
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
