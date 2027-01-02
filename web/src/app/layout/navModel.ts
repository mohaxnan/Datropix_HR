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
  ShieldCheckIcon,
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

/** Address -> name (a key under `nav` of the common strings), in the order of the list. */
const pagesAt = (names: Readonly<Record<string, string>>): NavPage[] =>
  Object.entries(names).map(([href, name]) => ({ href, labelKey: `nav.${name}` }));

// The reader's own pages: in the company menu and in that of an employee alike.
const MY_REQUESTS = pagesAt({ '/requests': 'approvals.mine' });
const MY_THINGS = pagesAt({
  '/letters/mine': 'approvals.letters',
  '/custody/mine': 'approvals.custody',
  '/loans/mine': 'approvals.loans',
});
const MY_TIME = pagesAt({
  '/leave/mine': 'leave.mine',
  '/time/attendance': 'time.mine',
  '/me/schedule': 'me.schedule',
  '/time/short-absences': 'time.short',
  '/time/overtime-requests': 'time.overtime',
});
/** What the named attendance reviewer of a pay group works on, without any right of the company (T-0288). */
const REVIEW_TIME = pagesAt({ '/time/issues': 'time.issues', '/time/sheet': 'time.sheet' });
/** A setting that a payroll manager of a pay group may read too, who has no "Settings" to find it in (T-0291): listed for him alone. */
const GROUP_INSURANCE = '/admin/settings/social-insurance';
const MY_ACCOUNT = pagesAt({ '/me/access': 'me.access', '/me/email': 'me.email' });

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
          '/me': 'me.home',
          '/me/payslips': 'me.payslips',
          '/me/violations': 'me.violations',
        }),
        ...MY_ACCOUNT,
      ],
    },
    {
      labelKey: 'nav.approvals.group',
      icon: InboxIcon,
      pages: [
        ...MY_REQUESTS,
        ...pagesAt({ '/approvals': 'approvals.inbox', '/all-requests': 'approvals.all' }),
        ...MY_THINGS,
      ],
      // The business trips and the flight tickets have no link here (T-0270, T-0297): they start as a new request and are found among the requests.
      also: ['/letters', '/trips', '/tickets'],
    },
    {
      labelKey: 'nav.people.group',
      icon: UsersIcon,
      pages: pagesAt({
        '/people/employees': 'people.employees',
        '/people/org': 'people.org',
        '/people/structure': 'people.structure',
        '/people/chart': 'people.chart',
        '/people/positions': 'people.positions',
        '/people/job-changes': 'people.jobChanges',
        '/people/expiring-documents': 'people.expiring',
        '/people/contract-reviews': 'people.contractReviews',
        '/letters/manage': 'people.letters',
        '/discipline/violations': 'people.discipline',
        '/custody/assets': 'people.custody',
        '/custody/requests': 'people.custodyRequests',
      }),
      also: ['/people', '/custody', '/discipline'],
    },
    {
      labelKey: 'nav.time.group',
      icon: CalendarDaysIcon,
      pages: [
        ...pagesAt({
          '/time/board': 'time.board',
          '/time/issues': 'time.issues',
          '/time/sheet': 'time.sheet',
          '/time/roster': 'time.roster',
          '/time/punches': 'time.punches',
          '/leave/calendar': 'leave.calendar',
          '/leave/balances': 'leave.balances',
        }),
        ...MY_TIME,
      ],
      also: ['/time', '/leave'],
    },
    {
      labelKey: 'nav.payroll.section',
      icon: BanknoteIcon,
      alwaysOpen: true,
      pages: pagesAt({
        '/payroll/runs': 'payroll.run',
        '/eos/settlements': 'payroll.eos',
        '/payroll/month': 'payroll.month',
        '/payroll/corrections': 'payroll.corrections',
        '/payroll/names': 'payroll.names',
        '/loans/manage': 'payroll.loans',
        [GROUP_INSURANCE]: 'payroll.insurance',
      }),
      also: ['/payroll', '/eos', '/loans', '/trips/manage', '/tickets/manage'],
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
const selfServiceNav = (approves: boolean, managesGroup: boolean, reviewsSheets: boolean): NavMenu => ({
  entries: [
    { labelKey: 'nav.me.home', icon: HomeIcon, href: '/', pages: MY_ACCOUNT },
    {
      labelKey: 'nav.approvals.group',
      icon: InboxIcon,
      pages: [...MY_REQUESTS, ...MY_THINGS],
      also: ['/letters', '/custody', '/loans', '/trips', '/tickets'],
    },
    ...(approves ? [{ labelKey: 'nav.approvals.inbox', icon: UserRoundCheckIcon, href: '/approvals' }] : []),
    { labelKey: 'nav.time.group', icon: CalendarDaysIcon, pages: reviewsSheets ? [...MY_TIME, ...REVIEW_TIME] : MY_TIME, also: ['/time', '/leave'] },
    ...(managesGroup ? [{ labelKey: 'nav.payroll.run', icon: BanknoteIcon, href: '/payroll/runs', also: ['/payroll'] }, { labelKey: 'nav.payroll.insurance', icon: ShieldCheckIcon, href: GROUP_INSURANCE }] : []),
    { labelKey: 'nav.me.payslips', icon: ReceiptTextIcon, href: '/me/payslips' },
    { labelKey: 'nav.me.violations', icon: GavelIcon, href: '/me/violations' },
    { labelKey: 'nav.tasks', icon: ListTodoIcon, href: '/tasks', badge: 'tasks' },
  ],
  foot: [],
});

/**
 * What the reader sees. `approves`: a self-service user has a request to decide (T-0184). `managesGroup`: he is a payroll
 * manager of a pay group, which opens its runs (T-0280 S1c) and the social insurance of its people (T-0291), and no other page
 * of payroll. `reviewsSheets`: he is the named attendance reviewer of one (T-0288).
 */
export function menuFor(who: { selfService: boolean; approves: boolean; managesGroup?: boolean; reviewsSheets?: boolean; may: (href: string) => boolean }): NavMenu {
  const { entries, foot } = who.selfService ? selfServiceNav(who.approves, !!who.managesGroup, !!who.reviewsSheets) : COMPANY_NAV;
  const may = (href: string) =>
    href === GROUP_INSURANCE
      ? !!who.managesGroup && !who.may('/payroll/runs')
      : who.may(href) || (!!who.managesGroup && href === '/payroll/runs') || (!!who.reviewsSheets && REVIEW_TIME.some((page) => page.href === href));
  const visible = (list: readonly NavEntry[]) =>
    list
      .map((entry) => ({ ...entry, pages: entry.pages?.filter(({ href }) => may(href)) }))
      .filter(({ href, pages }) => (href ? may(href) : pages && pages.length > 0));
  return { entries: visible(entries), foot: visible(foot) };
}

/** Where an entry leads. */
export const hrefOf = ({ href, pages }: NavEntry): string => href ?? pages?.[0]?.href ?? '/';

/** `href`: the link that covers the shown page; none for a page that only belongs to the entry (`also`). */
export type NavPosition = { entry: NavEntry; href?: string };

/** `/loans` and the question to the employee are always about his own loan; so is a loan opened by who manages none. */
const OWN_LOAN = /^\/loans(\/[^/]+\/consent)?$/;
const ONE_LOAN = /^\/loans\/[0-9a-f-]{36}$/i;

/** The place of a page: the longest address that covers it wins (`/people/grades` is a setting, not a list). */
export function positionOf({ entries, foot }: NavMenu, path: string): NavPosition | null {
  const shown = path.replace(/\/+$/, '') || '/';
  const managesLoans = entries.some(({ pages }) => pages?.some(({ href }) => href === '/loans/manage'));
  const at = OWN_LOAN.test(shown) || (ONE_LOAN.test(shown) && !managesLoans) ? '/loans/mine' : shown;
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
