import { cva } from 'class-variance-authority';
import { ChevronLeftIcon } from 'lucide-react';
import { useId, useLayoutEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { focusRingClasses } from '@/components/ui/field';
import { useMenuPlace } from '@/lib/menuPlace';
import { cn } from '@/lib/utils';
import { TaskNavBadge } from '@/modules/tasks/TaskNavBadge';
import { Link } from '../router';
import { type NavEntry, type NavPosition, hrefOf, positionOf } from './navModel';
import { useNavMenu } from './useNavMenu';
import { useOpenSections } from './useOpenSections';

/** One style for every link of the menu: hover, a visible keyboard focus ring and the two looks of the current one. */
export const navItemVariants = cva(
  ['flex items-center gap-2.5 rounded-card border py-1 text-sm leading-snug transition-colors pointer-coarse:min-h-11', focusRingClasses],
  {
    variants: {
      look: {
        none: 'border-transparent text-nav-foreground hover:bg-nav-accent',
        filled: 'border-transparent bg-nav-active text-nav-active-foreground',
        outlined: 'border-nav-active text-nav-foreground',
      },
      level: { entry: 'min-h-9 px-2.75', page: 'min-h-8.5 px-2.25' },
    },
    defaultVariants: { look: 'none', level: 'entry' },
  },
);

type NavLinksProps = {
  /** Path of the page being shown; marks the current entry. */
  currentPath: string;
  /** Icons only (the collapsed side menu): the names stay for screen readers and as a tooltip. */
  collapsed?: boolean;
  /** Called after a link is chosen (the mobile drawer closes itself with it). */
  onNavigate?: () => void;
};

type EntryProps = {
  entry: NavEntry;
  position: NavPosition | null;
  collapsed: boolean;
  opened: readonly string[];
  onToggle: (section: string) => void;
  onNavigate?: () => void;
};

function Entry({ entry, position, collapsed, opened, onToggle, onNavigate }: EntryProps) {
  const { t } = useTranslation();
  const listId = useId();
  const { icon: Icon, pages = [], href } = entry;
  const label = t(entry.labelKey);
  const current = position?.entry === entry;
  // On its own page the entry itself is the current link; on every other page of it the list is open.
  const own = current && href !== undefined && position.href === href;
  const mustOpen = entry.alwaysOpen || (current && !own);
  const hasList = !collapsed && pages.length > 0;
  const listShown = hasList && (mustOpen || opened.includes(entry.labelKey));
  const look = !current ? 'none' : collapsed || (own && !entry.outlined) || (!own && !listShown) ? 'filled' : 'outlined';
  // The entry leads to another page than the one shown: with the list in sight, or collapsed on a later page of it.
  const elsewhere = pages.length > 0 && !own && (listShown || position?.href !== hrefOf(entry));
  const badge = entry.badge ?? (listShown ? undefined : pages.find((page) => page.badge)?.badge);
  return (
    <li>
      <div className="relative">
        <Link
          href={hrefOf(entry)}
          aria-current={current ? (elsewhere ? 'true' : 'page') : undefined}
          title={collapsed ? label : undefined}
          className={cn(navItemVariants({ look }), hasList && !mustOpen && 'pe-10')}
          onClick={onNavigate}
        >
          <Icon className="size-4.5 shrink-0" aria-hidden="true" />
          <span className={collapsed ? 'sr-only' : undefined}>{label}</span>
          {badge ? (
            <>
              {' '}
              <TaskNavBadge dot={collapsed} />
            </>
          ) : null}
        </Link>
        {hasList && !mustOpen ? (
          <button
            type="button"
            aria-expanded={listShown}
            aria-controls={listId}
            aria-label={t('nav.sectionPages', { section: label })}
            onClick={() => onToggle(entry.labelKey)}
            className={cn(
              'absolute inset-y-0 end-0 flex w-9 items-center justify-center pointer-coarse:w-11',
              look === 'filled' ? 'text-nav-active-foreground' : 'text-nav-muted-foreground hover:text-nav-foreground',
              focusRingClasses,
            )}
          >
            <ChevronLeftIcon className={cn('size-4', listShown ? '-rotate-90' : 'ltr:rotate-180')} aria-hidden="true" />
          </button>
        ) : null}
      </div>
      {hasList ? (
        <ul id={listId} hidden={!listShown} aria-label={label} className="ms-4.75 my-1 border-s border-nav-line ps-3">
          {pages.map((page) => {
            const here = current && position.href === page.href;
            return (
              <li key={page.href}>
                <Link
                  href={page.href}
                  aria-current={here ? 'page' : undefined}
                  className={navItemVariants({ look: here ? 'filled' : 'none', level: 'page' })}
                  onClick={onNavigate}
                >
                  {t(page.labelKey)}
                  {page.badge && listShown ? (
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
      ) : null}
    </li>
  );
}

/** Moves only the box, never the page (`scrollIntoView` may move both). */
function showInBox(box: HTMLElement, item: Element): void {
  const frame = box.getBoundingClientRect();
  const { top, bottom } = item.getBoundingClientRect();
  if (top < frame.top) box.scrollTop -= frame.top - top;
  else if (bottom > frame.bottom) box.scrollTop += bottom - frame.bottom;
}

/** The menu itself: the side menu and the drawer of a phone show the same one. */
export function NavLinks({ currentPath, collapsed = false, onNavigate }: NavLinksProps) {
  const { t } = useTranslation();
  const menu = useNavMenu(currentPath);
  const position = positionOf(menu, useMenuPlace() ?? currentPath);
  const [opened, onToggle] = useOpenSections();
  const shared = { position, collapsed, opened, onToggle, onNavigate };
  const list = useRef<HTMLUListElement>(null);
  useLayoutEffect(() => {
    // The current page is in sight in a list longer than the window.
    const item = list.current?.querySelector('[aria-current="page"], [data-collapsed] [aria-current]');
    if (list.current && item) showInBox(list.current, item);
  }, [currentPath, collapsed]);
  return (
    // The list scrolls above the foot, which stays in sight. In a very low window (`short`) all of it scrolls.
    <nav aria-label={t('nav.label')} className="flex min-h-0 flex-1 flex-col short:overflow-y-auto">
      <ul ref={list} data-collapsed={collapsed || undefined} className="nav-list min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain px-3 pt-4.5 pb-2 short:flex-none short:overflow-visible">
        {menu.entries.map((entry) => (
          <Entry key={entry.labelKey} entry={entry} {...shared} />
        ))}
      </ul>
      <div className="shrink-0 border-t border-nav-border px-3 py-2">
        {menu.foot.length > 0 ? (
          <ul>
            {menu.foot.map((entry) => (
              <Entry key={entry.labelKey} entry={entry} {...shared} />
            ))}
          </ul>
        ) : null}
        <p className={cn('flex items-center p-2 text-xs text-nav-muted-foreground', collapsed ? '-mx-3 justify-center px-0' : 'justify-between gap-2')}>
          <span className={collapsed ? 'sr-only' : undefined}>{t('nav.poweredBy')}</span>{' '}
          <span className="font-semibold text-primary">{t('nav.maker')}</span>
        </p>
      </div>
    </nav>
  );
}
