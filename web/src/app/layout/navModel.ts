import {
  BanknoteIcon,
  CalendarDaysIcon,
  ChartColumnIcon,
  GavelIcon,
  HomeIcon,
  InboxIcon,
  ListTodoIcon,
  type LucideIcon,
  ReceiptTextIcon,
  SettingsIcon,
  UserRoundCheckIcon,
  UsersIcon,
} from 'lucide-react';

/** A live count beside the name (the tasks badge, T-0148). */
type NavBadge = 'tasks';

/** A page listed under an entry. */
export type NavPage = { href: string; labelKey: string; badge?: NavBadge };

/** An entry of the menu: a page, a list of pages, or a page with a list of others under it. */
export type NavEntry = {
  labelKey: string;
  icon: LucideIcon;
  /** Its own page. Without one the entry leads to the first page of its list. */
  href?: string;
  pages?: readonly NavPage[];
  /** Addresses without a link of their own that belong here (a parent path covers what is under it). */
  also?: readonly string[];
  /** Its list does not fold. */
  alwaysOpen?: boolean;
  /** Outlined, not filled, while its own page is shown: a page with tabs in it. */
  outlined?: boolean;
  badge?: NavBadge;
};

/** The entries, and the foot that stays in sight below them. */
export type NavMenu = { entries: readonly NavEntry[]; foot: readonly NavEntry[] };

/** Address -> name, in the order of the list. */
const pagesAt = (names: Readonly<Record<string, string>>): NavPage[] =>
  Object.entries(names).map(([href, labelKey]) => ({ href, labelKey }));

/**
 * The company menu in the approved order (T-0281). A section that has no page yet is not listed; its place is in the
 * card. An entry is listed only when the reader holds what one of its pages needs (`routePermissions.ts`, T-0141).
 * Hiding is convenience only: a deep link shows the denied state (ux/README §2).
 */
export const COMPANY_NAV: NavMenu = {
  entries: [
    {
      labelKey: 'nav.home',
      icon: HomeIcon,
      href: '/',
      pages: [
        { href: '/tasks', labelKey: 'nav.tasks', badge: 'tasks' },
        ...pagesAt({
          '/me': 'nav.me.home',
          '/me/payslips': 'nav.me.payslips',
          '/me/violations': 'nav.me.violations',
          '/me/access': 'nav.me.access',
          '/me/email': 'nav.me.email',
        }),
      ],
    },
    {
      labelKey: 'nav.approvals.group',
      icon: InboxIcon,
      pages: pagesAt({
        '/requests': 'nav.approvals.mine',
        '/approvals': 'nav.approvals.inbox',
        '/all-requests': 'nav.approvals.all',
        '/letters/mine': 'nav.approvals.letters',
        '/custody/mine': 'nav.approvals.custody',
        '/loans/mine': 'nav.approvals.loans',
      }),
      also: ['/letters'],
    },
    {
      labelKey: 'nav.people.group',
      icon: UsersIcon,
      pages: pagesAt({
        '/people/employees': 'nav.people.employees',
        '/people/org': 'nav.people.org',
        '/people/structure': 'nav.people.structure',
        '/people/chart': 'nav.people.chart',
        '/people/positions': 'nav.people.positions',
        '/people/job-changes': 'nav.people.jobChanges',
        '/people/expiring-documents': 'nav.people.expiring',
        '/people/contract-reviews': 'nav.people.contractReviews',
        '/letters/manage': 'nav.people.letters',
        '/discipline/violations': 'nav.people.discipline',
        '/custody/assets': 'nav.people.custody',
        '/custody/requests': 'nav.people.custodyRequests',
      }),
      also: ['/people', '/custody', '/discipline'],
    },
    {
      labelKey: 'nav.time.group',
      icon: CalendarDaysIcon,
      pages: pagesAt({
        '/time/board': 'nav.time.board',
        '/time/issues': 'nav.time.issues',
        '/time/sheet': 'nav.time.sheet',
        '/time/roster': 'nav.time.roster',
        '/time/punches': 'nav.time.punches',
        '/leave/calendar': 'nav.leave.calendar',
        '/leave/balances': 'nav.leave.balances',
        '/leave/mine': 'nav.leave.mine',
        '/time/attendance': 'nav.time.mine',
        '/me/schedule': 'nav.me.schedule',
        '/time/short-absences': 'nav.time.short',
        '/time/overtime-requests': 'nav.time.overtime',
      }),
      also: ['/time', '/leave'],
    },
    {
      labelKey: 'nav.payroll.section',
      icon: BanknoteIcon,
      alwaysOpen: true,
      pages: pagesAt({
        '/payroll/runs': 'nav.payroll.run',
        '/eos/settlements': 'nav.payroll.eos',
        '/payroll/month': 'nav.payroll.month',
        '/payroll/corrections': 'nav.payroll.corrections',
        '/payroll/names': 'nav.payroll.names',
        '/loans/manage': 'nav.payroll.loans',
      }),
      also: ['/payroll', '/eos', '/loans'],
    },
    { labelKey: 'nav.reports', icon: ChartColumnIcon, href: '/reports', outlined: true },
  ],
  foot: [
    {
      // One entry for every company setting (T-0146, spec 08 §4 D3): the settings pages are reached from the hub
      // and keep their own addresses.
      labelKey: 'nav.admin.settings',
      icon: SettingsIcon,
      href: '/admin/settings',
      also: [
        '/admin',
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
 * The menu of a user whose roles all are self-service (`employee`): his home at `/` and his own screens only,
 * no company lists or admin pages he could only open to a "denied" state.
 */
const selfServiceNav = (approves: boolean): NavMenu => ({
  entries: [
    {
      labelKey: 'nav.me.home',
      icon: HomeIcon,
      href: '/',
      pages: pagesAt({ '/me/access': 'nav.me.access', '/me/email': 'nav.me.email' }),
    },
    {
      labelKey: 'nav.approvals.group',
      icon: InboxIcon,
      pages: pagesAt({
        '/requests': 'nav.approvals.mine',
        '/letters/mine': 'nav.approvals.letters',
        '/custody/mine': 'nav.approvals.custody',
        '/loans/mine': 'nav.approvals.loans',
      }),
      also: ['/letters', '/custody', '/loans'],
    },
    ...(approves ? [{ labelKey: 'nav.approvals.inbox', icon: UserRoundCheckIcon, href: '/approvals' }] : []),
    {
      labelKey: 'nav.time.group',
      icon: CalendarDaysIcon,
      pages: pagesAt({
        '/leave/mine': 'nav.leave.mine',
        '/time/attendance': 'nav.time.mine',
        '/me/schedule': 'nav.me.schedule',
        '/time/short-absences': 'nav.time.short',
        '/time/overtime-requests': 'nav.time.overtime',
      }),
      also: ['/time', '/leave'],
    },
    { labelKey: 'nav.me.payslips', icon: ReceiptTextIcon, href: '/me/payslips' },
    { labelKey: 'nav.me.violations', icon: GavelIcon, href: '/me/violations' },
    { labelKey: 'nav.tasks', icon: ListTodoIcon, href: '/tasks', badge: 'tasks' },
  ],
  foot: [],
});

/** What the reader sees. `approves`: a self-service user has a request to decide (T-0184). */
export function menuFor(who: { selfService: boolean; approves: boolean; may: (href: string) => boolean }): NavMenu {
  const { entries, foot } = who.selfService ? selfServiceNav(who.approves) : COMPANY_NAV;
  const visible = (list: readonly NavEntry[]) =>
    list
      .map((entry) => ({ ...entry, pages: entry.pages?.filter(({ href }) => who.may(href)) }))
      .filter(({ href, pages }) => (href ? who.may(href) : pages && pages.length > 0));
  return { entries: visible(entries), foot: visible(foot) };
}

/** Where an entry leads. */
export const hrefOf = ({ href, pages }: NavEntry): string => href ?? pages?.[0]?.href ?? '/';

/** `href`: the link that covers the shown page; none for a page that only belongs to the entry (`also`). */
export type NavPosition = { entry: NavEntry; href?: string };

/** The place of a page: the longest address that covers it wins (`/people/grades` is a setting, not a list). */
export function positionOf({ entries, foot }: NavMenu, path: string): NavPosition | null {
  const at = path.replace(/\/+$/, '') || '/';
  let best: NavPosition | null = null;
  let length = 0;
  for (const entry of [...entries, ...foot]) {
    const links = [...(entry.href ? [entry.href] : []), ...(entry.pages ?? []).map(({ href }) => href)];
    for (const href of [...links, ...(entry.also ?? [])]) {
      // `/me` is a page, not the parent of the other pages of the reader.
      const covers = at === href || (href !== '/' && href !== '/me' && at.startsWith(`${href}/`));
      if (covers && href.length > length) {
        best = { entry, href: links.includes(href) ? href : undefined };
        length = href.length;
      }
    }
  }
  return best;
}
