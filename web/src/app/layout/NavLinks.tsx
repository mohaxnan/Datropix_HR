import { cva } from 'class-variance-authority';
import { ChevronLeftIcon } from 'lucide-react';
import { useEffect, useId, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { TaskNavBadge } from '@/modules/tasks/TaskNavBadge';
import { Link } from '../router';
import { type NavEntry, type NavGroup, type NavPosition, hrefOf, linksOf, positionOf } from './navModel';
import { useFoldedSections } from './useFoldedSections';
import { useNavGroups } from './useNavGroups';

/** One style for every entry: hover, a visible keyboard focus ring and the two looks of the current one. */
export const navItemVariants = cva(
  'relative flex h-(--nav-item-height) items-center gap-2.5 rounded-input border px-2.5 text-sm outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-sidebar',
  {
    variants: {
      look: {
        none: 'border-transparent text-sidebar-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground',
        filled: 'border-primary bg-primary text-primary-foreground',
        outlined: 'border-primary bg-sidebar text-sidebar-foreground',
      },
    },
    defaultVariants: { look: 'none' },
  },
);

type NavLinksProps = {
  /** Path of the page being shown; marks the current entry. */
  currentPath: string;
  /** Icons only (the closed side navigation): names stay for screen readers and as a tooltip. */
  closed?: boolean;
  /** Called after an entry is chosen (the mobile drawer closes itself with it). */
  onNavigate?: () => void;
};

type EntryProps = {
  entry: NavEntry;
  position: NavPosition | null;
  closed: boolean;
  folded: readonly string[];
  onFold: (section: string) => void;
  onNavigate?: () => void;
};

function Entry({ entry, position, closed, folded, onFold, onNavigate }: EntryProps) {
  const { t } = useTranslation();
  const listId = useId();
  const { icon: Icon } = entry;
  const current = position?.entry === entry;
  const label = t(entry.labelKey);
  const links = closed ? [] : linksOf(entry);
  const hasList = links.length > 0;
  // The section of the page being shown stays open, whatever was chosen for it.
  const open = current || !folded.includes(entry.labelKey);
  // A page with no link of its own (`/payroll/pay-groups`) belongs to the sub-entry that covers it.
  const here = current && hasList ? (position.page ?? position.sub?.pages[0]?.href) : undefined;
  return (
    <li>
      <div className="relative">
        <Link
          href={hrefOf(entry)}
          // With its pages in sight the page itself is one of them.
          aria-current={current ? (here ? 'true' : 'page') : undefined}
          title={closed ? label : undefined}
          className={cn(navItemVariants({ look: !current ? 'none' : hasList || (!closed && entry.section) ? 'outlined' : 'filled' }), hasList && 'pe-10')}
          onClick={onNavigate}
        >
          <Icon className="size-4.5 shrink-0" aria-hidden="true" />
          <span className={closed ? 'sr-only' : 'truncate'}>{label}</span>
          {entry.badge === 'tasks' ? (
            <>
              {' '}
              <TaskNavBadge closed={closed} />
            </>
          ) : null}
        </Link>
        {hasList ? (
          <button
            type="button"
            aria-expanded={open}
            aria-controls={listId}
            aria-disabled={current || undefined}
            aria-label={t('nav.sectionPages', { section: label })}
            onClick={current ? undefined : () => onFold(entry.labelKey)}
            className={cn('absolute inset-y-0 end-0 px-2.5 text-muted-foreground aria-disabled:opacity-50', focusRingClasses)}
          >
            <ChevronLeftIcon className={cn('size-4', open ? '-rotate-90' : 'ltr:rotate-180')} aria-hidden="true" />
          </button>
        ) : null}
      </div>
      {hasList ? (
        <ul id={listId} hidden={!open} aria-label={label} className={cn('ms-5 my-1 flex-col border-s border-border ps-3', open && 'flex')}>
          {links.map(({ href, labelKey }) => (
            <li key={href}>
              <Link
                href={href}
                aria-current={href === here ? 'page' : undefined}
                className={navItemVariants({ look: href === here ? 'filled' : 'none' })}
                onClick={onNavigate}
              >
                <span className="truncate">{t(labelKey)}</span>
              </Link>
            </li>
          ))}
        </ul>
      ) : null}
    </li>
  );
}

function Group({ group, first, ...entryProps }: { group: NavGroup; first: boolean } & Omit<EntryProps, 'entry'>) {
  const { t } = useTranslation();
  const headingId = useId();
  const { closed } = entryProps;
  return (
    <div className={cn('flex flex-col', closed && !first && 'border-t border-sidebar-border pt-1.5')}>
      {group.labelKey ? (
        // A label, not a heading: the page's own <h1> stays the first heading users reach.
        <p id={headingId} className={closed ? 'sr-only' : 'px-3 py-2 text-control font-medium text-muted-foreground'}>
          {t(group.labelKey)}
        </p>
      ) : null}
      <ul aria-labelledby={group.labelKey ? headingId : undefined} className="flex flex-col">
        {group.entries.map((entry) => (
          <Entry key={entry.labelKey} entry={entry} {...entryProps} />
        ))}
      </ul>
    </div>
  );
}

/** The navigation itself: the side navigation and the drawer of a phone show the same one. */
export function NavLinks({ currentPath, closed = false, onNavigate }: NavLinksProps) {
  const { t } = useTranslation();
  const { groups, foot } = useNavGroups(currentPath);
  const position = positionOf([...groups, ...foot], currentPath);
  const [folded, onFold] = useFoldedSections();
  const entryProps = { position, closed, folded, onFold, onNavigate };
  const menu = useRef<HTMLElement>(null);
  useEffect(() => {
    // The current page is in sight in a list longer than the window (jsdom has no scrolling).
    menu.current?.querySelector('[aria-current="page"]')?.scrollIntoView?.({ block: 'nearest' });
  }, [currentPath, closed]);
  return (
    // The list scrolls behind the foot, which stays in sight; the scroll padding keeps a focused link clear of it.
    <nav ref={menu} aria-label={t('nav.label')} className="flex min-h-0 flex-1 flex-col overflow-x-hidden overflow-y-auto overscroll-contain scroll-pb-36">
      <div className="flex flex-col gap-1.5 px-3 pt-4.5 pb-2">
        {groups.map((group, index) => (
          <Group key={group.labelKey ?? index} group={group} first={index === 0} {...entryProps} />
        ))}
      </div>
      <div className="sticky bottom-0 z-10 mt-auto border-t border-sidebar-border bg-sidebar px-3 py-2">
        {foot.map((group, index) => (
          <Group key={index} group={group} first {...entryProps} />
        ))}
        <p className={cn('flex items-center justify-between gap-2 p-2 text-control text-muted-foreground', closed && '-mx-3 justify-center px-0')}>
          <span className={closed ? 'sr-only' : undefined}>{t('nav.poweredBy')}</span>{' '}
          <span className={cn('font-semibold text-brand', closed && 'text-xs')}>{t('nav.maker')}</span>
        </p>
      </div>
    </nav>
  );
}
