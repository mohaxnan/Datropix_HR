import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { ArrowRightIcon, LayoutGridIcon, MenuIcon, SearchIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link, useLocationSearch } from '@/app/router';
import { lastPlace } from '@/app/layout/cameFrom';
import { Button } from '@/components/ui/button';
import { Input, focusRingClasses } from '@/components/ui/field';
import { Sheet, SheetContent, SheetTitle, SheetTrigger } from '@/components/ui/sheet';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { isPaySettingsPath } from '@/lib/themeScope';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { cn } from '@/lib/utils';
import { useSettingKeys, useSettingsIndex, useVisibleSections } from '@/modules/settings/settingsIndex';
import { search } from '@/modules/settings/settingsSearch';
import { useGroupRights } from '../groupRights';
import { PAYROLL_PATHS } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type MenuEntry, type MenuItem, matches, openPage, otherItems, partOf, payItems } from './menuModel';
import '@/modules/payroll/words/settings';

const HUB = '/admin/settings';
const isHub = (path: string) => path.replace(/\/$/, '') === HUB;
/** The most results beside the entries of the menu. */
const MOST_RESULTS = 12;

/** From `md` up, in the place of the side nav on every page of the settings (T-0280). */
export function SettingsMenu({ currentPath }: { currentPath: string }) {
  const { t } = useTranslation();
  return (
    <aside data-testid="pay-settings-menu" className="hidden w-68 shrink-0 border-e border-sidebar-border bg-sidebar md:block">
      <div className="sticky top-0 flex max-h-dvh flex-col">
        <div className="flex h-(--topbar-height) shrink-0 items-center border-b border-sidebar-border px-4 text-base font-semibold text-primary">{t('app.productName')}</div>
        <div data-theme-scope="payroll" className="min-h-0 overflow-y-auto px-3 pt-4.5 pb-8 text-foreground">
          <Back currentPath={currentPath} className="mb-4" />
          <Entries currentPath={currentPath} heading={(text) => <p className="mb-2 text-base font-semibold">{text}</p>} />
        </div>
      </div>
    </aside>
  );
}

/** Below `md`, above the page: the way back, and the same menu in a drawer. */
export function SettingsMenuBar({ currentPath }: { currentPath: string }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  return (
    <div className="mb-4 flex items-center justify-between gap-2 md:hidden">
      <Back currentPath={currentPath} className="h-11" />
      <Sheet open={open} onOpenChange={setOpen}>
        <SheetTrigger asChild>
          <Button variant="outline" className="h-11">
            <MenuIcon aria-hidden="true" />
            {t('paySettings.menu.open')}
          </Button>
        </SheetTrigger>
        <SheetContent closeLabel={t('common.close')} aria-describedby={undefined} data-theme-scope="payroll" className="bg-card text-foreground">
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 pt-4 pb-8">
            <Entries currentPath={currentPath} heading={(text) => <SheetTitle className="mb-4 px-3 text-base font-semibold">{text}</SheetTitle>} onNavigate={() => setOpen(false)} />
          </div>
        </SheetContent>
      </Sheet>
    </div>
  );
}

/** To the page the reader came from; after a reload that is not known: from the home to the first page, from the payroll settings to the runs, else to the home. */
function Back({ currentPath, className }: { currentPath: string; className?: string }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const fallback = isHub(currentPath) ? '/' : isPaySettingsPath(currentPath) && can(PERMISSION.payrollRunRead) ? PAYROLL_PATHS.runs : HUB;
  return (
    <Button asChild variant="outline" className={className}>
      <Link href={lastPlace() ?? fallback}>
        <ArrowRightIcon className="ltr:rotate-180" aria-hidden="true" />
        {t('paySettings.menu.back')}
      </Link>
    </Button>
  );
}

const subsClasses = 'ms-5 mt-1 flex flex-col border-s border-border ps-3';
const itemClasses = 'flex min-h-9 items-center gap-2.5 rounded-input px-3 py-1.5 text-sm max-md:min-h-11';

function Entries({ currentPath, heading, onNavigate }: { currentPath: string; heading: (text: string) => ReactNode; onNavigate?: () => void }) {
  const { t, i18n } = usePayrollTranslation();
  const { t: ta } = useAdminTranslation();
  const address = useLocationSearch();
  const client = useApiClient();
  const { can } = usePermissions();
  const [query, setQuery] = useState('');
  // Until it is read, or when it cannot be, the menu has the payroll entries and the way to all settings.
  const { state } = useApiLoad(() => client.GET('/v1/settings/hub'), [client]);
  const visible = useVisibleSections(state);
  const others = otherItems(new Set(visible.map(({ def }) => def.section)), can);

  const label = (key: string) => t(`paySettings.menu.${key}`);
  const searching = query.trim() !== '';
  // Every list and single setting too, by the words of the settings home; read when somebody searches.
  const [asked, setAsked] = useState(false);
  const index = useSettingsIndex(visible, useSettingKeys(client, asked));
  // The words of both languages, whichever the screen is in: many write "overtime" in an Arabic screen.
  const inBoth = SUPPORTED_LOCALES.map((locale) => i18n.getFixedT(locale, 'payroll'));
  const found = (item: MenuItem) => !searching || matches(query, ...inBoth.flatMap((tt) => [tt(`paySettings.menu.${item.key}`), tt(`paySettings.menu.words.${item.key}`)]));
  const current = partOf(currentPath);
  const page = current ? null : openPage([...others.basics, ...others.hr], currentPath, address);
  // One entry is open at a time; on the home and in a search it is payroll.
  const payOpen = searching || page === null;
  const quick = found({ key: 'quick', href: HUB });
  const basics = others.basics.filter(found);
  const hr = others.hr.filter(found);
  const allPay = payItems(can, useGroupRights().byRole);
  const pay = allPay.filter(found);
  // The name of the section alone is searched for: all of it.
  const subs = pay.length === 0 && found({ key: 'payroll', href: '' }) ? allPay : pay;

  const listed = new Set([...(quick ? [HUB] : []), ...[...basics, ...hr, ...subs].map(({ href }) => href)]);
  const results = searching ? search(index, query).filter(({ href }) => !listed.has(href)).slice(0, MOST_RESULTS) : [];

  // «/» goes to the search from anywhere on the page, but never steals typing.
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      const typing = event.target instanceof HTMLElement && (event.target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(event.target.tagName));
      if (event.key !== '/' || event.ctrlKey || event.metaKey || event.altKey || typing) return;
      event.preventDefault();
      box.current?.focus();
    }
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, []);

  /** A page under the entry that is open. */
  const sub = (key: string, name: string, href: string, shown: boolean) => (
    <li key={key}>
      <Link
        href={href}
        onClick={onNavigate}
        aria-current={shown ? 'page' : undefined}
        className={cn(
          'flex min-h-8.5 items-center rounded-input px-2 py-1 text-control max-md:min-h-11',
          shown ? 'bg-primary font-medium text-primary-foreground' : 'hover:bg-accent',
          focusRingClasses,
        )}
      >
        {name}
      </Link>
    </li>
  );
  const link = ({ key, href, pages }: MenuEntry) => {
    const open = !searching && pages.some((one) => one.href === page);
    return (
      <li key={key}>
        <Link href={href} onClick={onNavigate} className={cn(itemClasses, open ? 'border border-foreground' : 'hover:bg-accent', focusRingClasses)}>
          {label(key)}
        </Link>
        {open ? <ul className={subsClasses}>{pages.map((one) => sub(one.href, ta(one.label), one.href, one.href === page))}</ul> : null}
      </li>
    );
  };

  return (
    <nav aria-label={t('paySettings.menu.title')}>
      {heading(t('paySettings.menu.title'))}
      <div className="relative mb-3">
        <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4.5" aria-hidden="true" />
        <Input
          ref={box}
          type="search"
          className="ps-10 max-md:h-11"
          aria-label={t('paySettings.menu.search')}
          placeholder={t('paySettings.menu.search')}
          value={query}
          onFocus={() => setAsked(true)}
          onChange={(event) => {
            setAsked(true);
            setQuery(event.target.value);
          }}
        />
      </div>
      {quick ? (
        <Link
          href={HUB}
          onClick={onNavigate}
          aria-current={isHub(currentPath) ? 'page' : undefined}
          className={cn(itemClasses, isHub(currentPath) ? 'bg-primary font-medium text-primary-foreground' : 'hover:bg-accent', focusRingClasses)}
        >
          <LayoutGridIcon className="size-4.5" aria-hidden="true" />
          {label('quick')}
        </Link>
      ) : null}
      {basics.length > 0 ? (
        <Group title={label('basics')}>{basics.map(link)}</Group>
      ) : null}
      {hr.length > 0 || subs.length > 0 ? (
        <Group title={label('hr')}>
          {hr.map(link)}
          {subs.length > 0 ? (
            <li>
              <Link href={allPay[0]!.href} onClick={onNavigate} className={cn(itemClasses, payOpen ? 'border border-foreground' : 'hover:bg-accent', focusRingClasses)}>
                {label('payroll')}
              </Link>
              {payOpen ? <ul className={subsClasses}>{subs.map((item) => sub(item.key, label(item.key), item.href, item.part === current))}</ul> : null}
            </li>
          ) : null}
        </Group>
      ) : null}
      {results.length > 0 ? (
        <Group title={t('paySettings.menu.more')}>
          {results.map(({ id, href, label: name, breadcrumb }) => (
            <li key={id}>
              <Link href={href} onClick={onNavigate} className={cn('flex flex-col rounded-input px-3 py-1.5 hover:bg-accent max-md:min-h-11 max-md:justify-center', focusRingClasses)}>
                <span className="text-sm">{name}</span> <span className="text-xs text-muted-foreground">{breadcrumb}</span>
              </Link>
            </li>
          ))}
        </Group>
      ) : null}
      <p role="status" className="px-3 text-sm text-muted-foreground">
        {searching && !quick && basics.length + hr.length + subs.length + results.length === 0 ? t('paySettings.menu.none') : null}
      </p>
    </nav>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-4">
      <h2 className="mb-1 px-3 text-control font-medium text-muted-foreground">{title}</h2>
      <ul>{children}</ul>
    </section>
  );
}
