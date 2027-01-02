import { ChevronDownIcon, SearchIcon } from 'lucide-react';
import { type KeyboardEvent, Suspense, lazy, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { cn } from '@/lib/utils';
import { SetupChecklist } from './SetupChecklist';
import { type Visible, useSettingKeys, useSettingsIndex, useVisibleSections } from './settingsIndex';
import { type SearchEntry, search } from './settingsSearch';
import {
  CLUSTER_ORDER,
  type Cluster,
  RECENT_PAGES,
  isKeySection,
  isRecentPage,
  popularSections,
  readRecent,
  rememberRecent,
} from './settingsSections';
import { ForwardChevron, useChangerName } from './settingsUi';

// With the texts of the leave module: read only here, and shown only to a company that has not answered yet (T-0229).
const SickPaperQuestion = lazy(() => import('@/modules/leave/SickPaperQuestion').then((m) => ({ default: m.SickPaperQuestionLoader })));

/** True when the key press happened in a text field (the «/» shortcut must not steal typing). */
function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName);
}

/**
 * `/admin/settings` — the settings hub (spec 08 §1): search with synonyms over every section, link and
 * key the caller may open; recently opened; the setup bar; the section cards per cluster. Cards the
 * caller may not read are not shown and not counted (D1) — the server decides (`GET /v1/settings/hub`).
 */
export function SettingsHubPage() {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const hub = useApiLoad(() => client.GET('/v1/settings/hub'), [client]);
  // Both optional: a failure only hides the setup bar / the key results of the search.
  const setup = useApiLoad(() => client.GET('/v1/settings/setup'), [client]);
  const settingKeys = useSettingKeys(client);
  const [setupOpen, setSetupOpen] = useState(false);
  const [setupHidden, setSetupHidden] = useState(false);

  const visible = useVisibleSections(hub.state);

  if (hub.state.status === 'loading') {
    return (
      <>
        <PageHeader title={t('hub.title')} subtitle={t('hub.subtitle')} />
        <LoadingState lines={8} />
      </>
    );
  }
  if (hub.state.status === 'failed') {
    return (
      <>
        <PageHeader title={t('hub.title')} />
        <ApiFailureState failure={hub.state.failure} onRetry={hub.reload} />
      </>
    );
  }

  const steps = setup.state.status === 'ready' && Array.isArray(setup.state.data.steps) ? setup.state.data.steps : [];
  const done = steps.filter((step) => step.done).length;
  const showSetupBar =
    setup.state.status === 'ready' && !setup.state.data.hidden && !setupHidden && steps.length > 0 && done < steps.length;

  return (
    <>
      <PageHeader title={t('hub.title')} subtitle={t('hub.subtitle')} />
      {can(PERMISSION.leaveManage) ? (
        <Suspense fallback={null}>
          <SickPaperQuestion />
        </Suspense>
      ) : null}
      <SettingsSearch visible={visible} settingKeys={settingKeys} />
      <RecentSections visible={visible} />
      {showSetupBar ? (
        <div className="mb-6 flex flex-wrap items-center gap-3 rounded-card border border-info-border bg-info-bg px-4 py-3 text-info-fg">
          <ProgressRing done={done} total={steps.length} />
          <p className="min-w-0 flex-1 text-sm font-medium">{t('hub.setup.bar', { done, total: steps.length })}</p>
          <Button type="button" size="sm" onClick={() => setSetupOpen(true)}>
            {t('hub.setup.continue')}
          </Button>
        </div>
      ) : null}
      {setupHidden ? (
        <InlineMessage role="status" className="mb-6">
          {t('hub.setup.hidden')}
        </InlineMessage>
      ) : null}
      <div className="flex flex-col gap-6">
        {CLUSTER_ORDER.map((cluster, index) => {
          const items = visible.filter(({ def }) => def.cluster === cluster);
          return items.length > 0 ? (
            <ClusterBlock key={cluster} cluster={cluster} items={items} initiallyOpen={index === 0} />
          ) : null;
        })}
      </div>
      <SetupChecklist
        steps={steps}
        open={setupOpen}
        onOpenChange={setSetupOpen}
        onHidden={() => {
          setSetupOpen(false);
          setSetupHidden(true);
        }}
      />
    </>
  );
}

/** A small progress ring for the setup bar (decorative: the text next to it says the same). */
function ProgressRing({ done, total }: { done: number; total: number }) {
  const circumference = 2 * Math.PI * 9;
  const filled = total > 0 ? (done / total) * circumference : 0;
  return (
    <svg viewBox="0 0 24 24" className="size-7 shrink-0 -rotate-90" aria-hidden="true">
      <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" strokeOpacity="0.25" strokeWidth="3" />
      <circle
        cx="12"
        cy="12"
        r="9"
        fill="none"
        stroke="currentColor"
        strokeWidth="3"
        strokeDasharray={`${filled} ${circumference}`}
        strokeLinecap="round"
      />
    </svg>
  );
}

function RecentSections({ visible }: { visible: readonly Visible[] }) {
  const { t } = useAdminTranslation();
  const recent = readRecent().flatMap((key) => {
    const page = isRecentPage(key) ? RECENT_PAGES[key] : null;
    const def = visible.find((one) => one.def.section === (page?.of ?? key))?.def;
    return def ? [{ key, href: page?.href ?? def.href, name: isRecentPage(key) ? t(`hub.page.${key}`) : t(`hub.section.${key}`) }] : [];
  });
  if (recent.length === 0) return null;
  return (
    <nav aria-labelledby="hub-recent" className="mb-6 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
      <h2 id="hub-recent" className="font-medium text-muted-foreground">
        {t('hub.recent')}:
      </h2>
      <ul className="flex flex-wrap gap-x-3 gap-y-1">
        {recent.map(({ key, href, name }) => (
          <li key={key}>
            <Link href={href} className="text-primary underline-offset-4 hover:underline">
              {name}
            </Link>
          </li>
        ))}
      </ul>
    </nav>
  );
}

/** Cluster heading + cards. Below `md` the heading is an accordion button (spec 08 §1 mobile). */
function ClusterBlock({ cluster, items, initiallyOpen }: { cluster: Cluster; items: Visible[]; initiallyOpen: boolean }) {
  const { t } = useAdminTranslation();
  const [open, setOpen] = useState(initiallyOpen);
  const panelId = useId();
  const title = t(`hub.cluster.${cluster}`);
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <h2 className="hidden text-lg font-semibold md:block">{title}</h2>
      <h2 className="md:hidden">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={panelId}
          onClick={() => setOpen((value) => !value)}
          className="flex min-h-11 w-full items-center justify-between gap-2 rounded-input px-1 text-start text-lg font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {title}
          <ChevronDownIcon className={cn('size-5 shrink-0 transition-transform', open && 'rotate-180')} aria-hidden="true" />
        </button>
      </h2>
      <ul id={panelId} className={cn('grid grid-cols-1 gap-2 md:grid md:grid-cols-2 md:gap-3 xl:grid-cols-3', !open && 'hidden')}>
        {items.map((item) => (
          <li key={item.def.section} className="min-w-0">
            <SectionCard {...item} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function SectionCard({ def, hub }: Visible) {
  const { t } = useAdminTranslation();
  const dates = useDateFormatters();
  const changerName = useChangerName();
  const title = t(`hub.section.${def.section}`);
  let status: string | null = null;
  if (hub.list_count !== null && def.section === 'ORG') status = t('hub.card.units', { count: hub.list_count });
  else if (hub.list_count !== null && def.section === 'POSITIONS') status = t('hub.card.positions', { count: hub.list_count });
  else if (hub.changed_count !== null && isKeySection(def)) {
    status = hub.changed_count === 0 ? t('hub.card.defaults') : t('hub.card.changed', { count: hub.changed_count });
  }
  return (
    <Link
      href={def.href}
      onClick={() => rememberRecent(def.section)}
      className="flex h-full min-h-11 items-center gap-3 rounded-card border border-border bg-card px-4 py-3 outline-none transition-colors hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background md:items-start"
    >
      <span className="flex min-w-0 flex-1 flex-col gap-1">
        <span className="font-semibold break-words">{title}</span>
        <span className="hidden text-sm text-muted-foreground md:block">{t(`hub.desc.${def.section}`)}</span>
        {status ? <span className="text-xs text-muted-foreground">{status}</span> : null}
        {hub.last_changed_at ? (
          <span className="hidden text-xs text-muted-foreground md:block">
            {t('hub.card.last_change', { date: dates.instant(hub.last_changed_at), name: changerName(hub.last_changed_by) })}
          </span>
        ) : null}
        {!hub.can_change && def.changeCode ? (
          <span className="text-xs text-muted-foreground">{t('hub.card.view_only')}</span>
        ) : null}
      </span>
      <ForwardChevron className="size-4 md:hidden" />
    </Link>
  );
}

/**
 * The search box (spec 08 §1, §6.2, §7) of a phone; from `md` up the menu beside the page searches the same things
 * (T-0280 S2). A WAI-ARIA combobox over sections, their lists and their keys, grouped «أقسام» / «إعدادات»; ↑↓ move, Enter opens, Escape clears; «/» focuses it from anywhere.
 */
function SettingsSearch({
  visible,
  settingKeys,
}: {
  visible: readonly Visible[];
  settingKeys: ReturnType<typeof useSettingKeys>;
}) {
  const { t } = useAdminTranslation();
  const inputRef = useRef<HTMLInputElement>(null);
  const baseId = useId();
  const listId = `${baseId}-list`;
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);

  const index = useSettingsIndex(visible, settingKeys);
  const results = useMemo(() => search(index, query), [index, query]);
  const sections = results.filter((r) => r.kind === 'section');
  const keys = results.filter((r) => r.kind === 'setting');
  const ordered = [...sections, ...keys];
  const optionId = (i: number) => `${baseId}-opt-${i}`;
  const open = query.trim().length > 0;

  useEffect(() => {
    function onKey(event: globalThis.KeyboardEvent) {
      if (event.key !== '/' || event.ctrlKey || event.metaKey || event.altKey || isTyping(event.target)) return;
      event.preventDefault();
      inputRef.current?.focus();
    }
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, []);

  function go(entry: SearchEntry) {
    const section = visible.find(({ def }) => entry.href.startsWith(def.href))?.def.section;
    if (section) rememberRecent(section);
    navigate(entry.href);
  }

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'ArrowDown' && ordered.length > 0) {
      event.preventDefault();
      setActive((i) => (i + 1) % ordered.length);
    } else if (event.key === 'ArrowUp' && ordered.length > 0) {
      event.preventDefault();
      setActive((i) => (i - 1 + ordered.length) % ordered.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const entry = ordered[active];
      if (entry) go(entry);
    } else if (event.key === 'Escape') {
      setQuery('');
    }
  }

  const suggestions = popularSections(visible.map(({ def }) => def), 3);

  function renderGroup(kind: 'sections' | 'settings', items: SearchEntry[], offset: number) {
    if (items.length === 0) return null;
    const headingId = `${baseId}-${kind}`;
    return (
      <li role="presentation">
        <p id={headingId} className="px-3 pt-2 pb-1 text-xs font-semibold text-muted-foreground">
          {t(`hub.search.group.${kind}`)}
        </p>
        <ul role="group" aria-labelledby={headingId}>
          {items.map((entry, i) => {
            const position = offset + i;
            return (
              <li
                key={entry.id}
                id={optionId(position)}
                role="option"
                aria-selected={position === active}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => go(entry)}
                onMouseMove={() => setActive(position)}
                className={cn(
                  'flex min-h-11 cursor-pointer flex-col justify-center px-3 py-1.5',
                  position === active && 'bg-accent text-accent-foreground',
                )}
              >
                <span className="text-sm font-medium">{entry.label}</span>
                <span className="text-xs text-muted-foreground">{entry.breadcrumb}</span>
              </li>
            );
          })}
        </ul>
      </li>
    );
  }

  return (
    <div className="sticky top-0 z-10 -mx-1 mb-4 bg-background px-1 pt-1 pb-2 md:hidden">
      <label htmlFor={`${baseId}-input`} className="sr-only">
        {t('hub.search.label')}
      </label>
      <div className="relative">
        <SearchIcon
          className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
          aria-hidden="true"
        />
        <Input
          ref={inputRef}
          id={`${baseId}-input`}
          type="search"
          role="combobox"
          autoComplete="off"
          aria-autocomplete="list"
          aria-expanded={open && ordered.length > 0}
          aria-controls={listId}
          aria-activedescendant={open && ordered[active] ? optionId(active) : undefined}
          aria-describedby={`${baseId}-hint`}
          placeholder={t('hub.search.placeholder')}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setActive(0);
          }}
          onKeyDown={onKeyDown}
          className="w-full ps-9"
        />
        <span id={`${baseId}-hint`} className="sr-only">
          {t('hub.search.shortcut')}
        </span>
      </div>
      <div role="status" aria-live="polite" className="sr-only">
        {open ? t('hub.search.count', { count: ordered.length }) : ''}
      </div>
      {open ? (
        <div className="mt-2 rounded-card border border-border bg-card shadow-md">
          <ul id={listId} role="listbox" aria-label={t('hub.search.label')} className="max-h-96 overflow-y-auto py-1">
            {renderGroup('sections', sections, 0)}
            {renderGroup('settings', keys, sections.length)}
          </ul>
          {ordered.length === 0 ? (
            <div className="flex flex-col gap-2 px-3 py-3 text-sm">
              <p>{t('hub.search.none', { q: query.trim() })}</p>
              {suggestions.length > 0 ? (
                <p className="flex flex-wrap gap-x-3 gap-y-1">
                  <span className="text-muted-foreground">{t('hub.search.suggest')}</span>
                  {suggestions.map((def) => (
                    <Link key={def.section} href={def.href} className="text-primary underline-offset-4 hover:underline">
                      {t(`hub.section.${def.section}`)}
                    </Link>
                  ))}
                </p>
              ) : null}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
