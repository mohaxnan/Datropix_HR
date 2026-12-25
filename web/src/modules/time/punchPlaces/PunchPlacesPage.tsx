import { type KeyboardEvent, useRef } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { TIME_PATHS } from '../paths';
import { PolicyList } from '../policies/PoliciesPage';
import { useTimeTranslation } from '../useTimeTranslation';
import { DeviceBindingTab } from './DeviceBindingTab';
import { GroupsTab } from './GroupsTab';
import { LocationsTab } from './LocationsTab';

export const PUNCH_PLACES_TABS = ['locations', 'policies', 'groups', 'devices'] as const;
export type PunchPlacesTab = (typeof PUNCH_PLACES_TABS)[number];

/** `?tab=` of the page (anything else is the locations tab). */
export function readPunchPlacesTab(search: string): PunchPlacesTab {
  const tab = new URLSearchParams(search).get('tab');
  return PUNCH_PLACES_TABS.find((candidate) => candidate === tab) ?? 'locations';
}

/**
 * `/admin/time/punch-places` — where employees may check in and out themselves (T-0242 W1): the fence of each work
 * location, the ordered location policies, and the location groups those policies may name. Reading needs a
 * company-wide `time.attendance.read` (and `people.employee.read` for the locations); fences need
 * `people.employee.write`; policies and groups need `time.shift.manage`; the phone binding mode needs
 * `time.device.manage` (W3). The server decides every call again.
 * No map (Owner O1): coordinates are typed or read from this browser on request.
 */
export function PunchPlacesPage() {
  const { t } = useTimeTranslation();
  const tab = readPunchPlacesTab(useLocationSearch());
  const tabs = useRef<Array<HTMLButtonElement | null>>([]);

  function onTabKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const step = { ArrowLeft: 1, ArrowRight: -1, Home: -index, End: PUNCH_PLACES_TABS.length - 1 - index }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    // Right-to-left first: the next tab is on the left in Arabic.
    const rtl = document.documentElement.dir === 'rtl';
    const move = event.key === 'ArrowLeft' || event.key === 'ArrowRight' ? (rtl ? step : -step) : step;
    const next = (index + move + PUNCH_PLACES_TABS.length) % PUNCH_PLACES_TABS.length;
    navigate(TIME_PATHS.punchPlaces(PUNCH_PLACES_TABS[next]!));
    tabs.current[next]?.focus();
  }

  return (
    <>
      <PageHeader title={t('punchPlaces.title')} subtitle={t('punchPlaces.subtitle')} />
      <div role="tablist" aria-label={t('punchPlaces.tabs')} className="mb-4 flex flex-wrap gap-2 border-b border-border">
        {PUNCH_PLACES_TABS.map((key, index) => (
          <button
            key={key}
            ref={(element) => {
              tabs.current[index] = element;
            }}
            type="button"
            role="tab"
            id={`punch-places-tab-${key}`}
            aria-selected={key === tab}
            aria-controls="punch-places-panel"
            tabIndex={key === tab ? 0 : -1}
            onKeyDown={(event) => onTabKey(event, index)}
            onClick={() => navigate(TIME_PATHS.punchPlaces(key))}
            className="-mb-px min-h-(--control-height) border-b-2 border-transparent px-3 text-sm font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring aria-selected:border-primary aria-selected:text-foreground"
          >
            {t(`punchPlaces.tab.${key}`)}
          </button>
        ))}
      </div>
      <div role="tabpanel" id="punch-places-panel" aria-labelledby={`punch-places-tab-${tab}`}>
        {tab === 'locations' ? <LocationsTab /> : null}
        {tab === 'policies' ? <PolicyList kind="PUNCH_LOCATION" /> : null}
        {tab === 'groups' ? <GroupsTab /> : null}
        {tab === 'devices' ? <DeviceBindingTab /> : null}
      </div>
    </>
  );
}
