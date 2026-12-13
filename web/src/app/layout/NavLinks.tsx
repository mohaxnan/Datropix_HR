import { cva } from 'class-variance-authority';
import {
  BriefcaseIcon,
  CalendarCheckIcon,
  ChartColumnIcon,
  ClipboardListIcon,
  ClockIcon,
  FingerprintIcon,
  TimerIcon,
  Building2Icon,
  CalendarClockIcon,
  CalendarCogIcon,
  CalendarDaysIcon,
  FileTextIcon,
  HomeIcon,
  InboxIcon,
  ListChecksIcon,
  type LucideIcon,
  NetworkIcon,
  TreePalmIcon,
  ScrollTextIcon,
  SettingsIcon,
  UsersIcon,
  WalletCardsIcon,
  BanknoteIcon,
  CalculatorIcon,
  HandCoinsIcon,
  WalletIcon,
  PackageIcon,
  PackageCheckIcon,
  GavelIcon,
  ScaleIcon,
  FileBadgeIcon,
  FileCogIcon,
  FilesIcon,
  BellRingIcon,
  ReceiptTextIcon,
  ShieldCheckIcon,
  KeyRoundIcon,
  UserRoundIcon,
  CalendarRangeIcon,
  UserCogIcon,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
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
/** `requires`: permission codes the page needs; the item is hidden when one is KNOWN to be missing. */
type NavItem = { href: string; labelKey: string; icon: LucideIcon; exact?: boolean; requires?: readonly string[] };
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
  ],
};

/**
 * The menu of a user whose roles all are self-service (`employee`): his home at `/` and his own
 * screens only — no company lists or admin pages he could only open to a "denied" state.
 */
const SELF_SERVICE_NAV: NavGroup[] = [
  { items: [{ href: '/', labelKey: 'nav.me.home', icon: HomeIcon }] },
  {
    labelKey: 'nav.me.group',
    items: [
      { href: '/me/payslips', labelKey: 'nav.me.payslips', icon: ReceiptTextIcon },
      { href: '/leave/mine', labelKey: 'nav.leave.mine', icon: TreePalmIcon },
      { href: '/me/schedule', labelKey: 'nav.me.schedule', icon: CalendarClockIcon },
      { href: '/time/attendance', labelKey: 'nav.time.mine', icon: CalendarCheckIcon },
      { href: '/requests', labelKey: 'nav.approvals.mine', icon: FileTextIcon },
      { href: '/letters/mine', labelKey: 'nav.approvals.letters', icon: FileBadgeIcon },
      { href: '/custody/mine', labelKey: 'nav.approvals.custody', icon: PackageCheckIcon },
      { href: '/loans/mine', labelKey: 'nav.approvals.loans', icon: WalletIcon },
      { href: '/me/violations', labelKey: 'nav.me.violations', icon: GavelIcon },
      { href: '/me/access', labelKey: 'nav.me.access', icon: KeyRoundIcon },
    ],
  },
];

/**
 * Navigation entries, in groups. Modules add theirs here as screens arrive (one list for side nav +
 * mobile drawer). Items the user may not open will be hidden once permissions are known (T-0096
 * part B); hiding is convenience only — a deep link shows the denied state (ux/README §2).
 */
const NAV_GROUPS: NavGroup[] = [
  { items: [{ href: '/', labelKey: 'nav.home', icon: HomeIcon }] },
  SELF_SERVICE_GROUP,
  {
    labelKey: 'nav.people.group',
    items: [
      { href: '/people/employees', labelKey: 'nav.people.employees', icon: UsersIcon },
      { href: '/people/org', labelKey: 'nav.people.org', icon: NetworkIcon },
      { href: '/people/positions', labelKey: 'nav.people.positions', icon: BriefcaseIcon },
      { href: '/people/expiring-documents', labelKey: 'nav.people.expiring', icon: CalendarClockIcon },
      { href: '/custody/assets', labelKey: 'nav.people.custody', icon: PackageIcon },
      { href: '/discipline/violations', labelKey: 'nav.people.discipline', icon: GavelIcon },
      { href: '/letters/manage', labelKey: 'nav.people.letters', icon: FilesIcon },
    ],
  },
  {
    labelKey: 'nav.approvals.group',
    items: [
      { href: '/requests', labelKey: 'nav.approvals.mine', icon: FileTextIcon },
      { href: '/approvals', labelKey: 'nav.approvals.inbox', icon: InboxIcon },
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
      { href: '/time/board', labelKey: 'nav.time.board', icon: ClockIcon },
      { href: '/time/roster', labelKey: 'nav.time.roster', icon: CalendarRangeIcon },
      { href: '/time/punches', labelKey: 'nav.time.punches', icon: FingerprintIcon },
      { href: '/time/summary', labelKey: 'nav.time.summary', icon: ClipboardListIcon },
    ],
  },
  {
    labelKey: 'nav.payroll.group',
    items: [
      { href: '/payroll/runs', labelKey: 'nav.payroll.runs', icon: BanknoteIcon },
      { href: '/loans/manage', labelKey: 'nav.payroll.loans', icon: HandCoinsIcon },
      { href: '/eos/settlements', labelKey: 'nav.payroll.eos', icon: CalculatorIcon },
    ],
  },
  { items: [{ href: '/reports', labelKey: 'nav.reports', icon: ChartColumnIcon }] },
  {
    labelKey: 'nav.admin.group',
    items: [
      { href: '/admin/company', labelKey: 'nav.admin.company', icon: Building2Icon, requires: [PERMISSION.companyRead] },
      { href: '/admin/settings', labelKey: 'nav.admin.settings', icon: SettingsIcon, requires: [PERMISSION.settingsRead] },
      { href: '/admin/roles', labelKey: 'nav.admin.roles', icon: ShieldCheckIcon, requires: [PERMISSION.roleRead] },
      { href: '/admin/request-types', labelKey: 'nav.approvals.types', icon: ListChecksIcon },
      { href: '/admin/leave', labelKey: 'nav.leave.admin', icon: CalendarCogIcon },
      { href: '/admin/time', labelKey: 'nav.time.shifts', icon: TimerIcon },
      { href: '/admin/time/special-cases', labelKey: 'nav.time.special', icon: UserCogIcon },
      { href: '/discipline/table', labelKey: 'nav.admin.violations', icon: ScaleIcon },
      { href: '/admin/letter-templates', labelKey: 'nav.admin.letterTemplates', icon: FileCogIcon },
      { href: '/admin/alerts', labelKey: 'nav.admin.alerts', icon: BellRingIcon },
      { href: '/admin/audit', labelKey: 'nav.admin.audit', icon: ScrollTextIcon, requires: [PERMISSION.auditRead] },
    ],
  },
];

type NavLinksProps = {
  /** Path of the page being shown; marks the current item. */
  currentPath: string;
  /** Called after an item is chosen (the mobile drawer closes itself with it). */
  onNavigate?: () => void;
};

export function NavLinks({ currentPath, onNavigate }: NavLinksProps) {
  const { t } = useTranslation();
  const permissions = usePermissions();
  const allowed = (item: NavItem) => (item.requires ?? []).every((code) => permissions.can(code));
  const groups = (useSelfServiceOnly() ? SELF_SERVICE_NAV : NAV_GROUPS)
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
              {group.items.map(({ href, labelKey, icon: Icon, exact }) => {
                const current = exact ? currentPath.replace(/\/+$/, '') === href : isCurrentPath(href, currentPath);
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
