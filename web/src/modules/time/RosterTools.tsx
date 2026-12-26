import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { jobApi } from '@/modules/people/job/jobApi';
import { DAY_COUNT_KEYS, type RosterSection } from './rosterToolsModel';
import type { RosterGroupBy } from './scheduleApi';
import type { SavedRosterFilters } from './scheduleModel';
import type { RosterDayCount } from './scheduleTypes';
import { useScheduleTranslation } from './useScheduleTranslation';

/**
 * The roster tools around the grid (T-0262 S1): the work-location and grouping fields, the group names, and the
 * counters of each day. The page keeps the state; these only show it.
 */

export interface NamedOption {
  id: string;
  name: string;
}

/** The company's work locations (archived ones marked); none when the reader may not list them. */
export function useWorkLocations(): NamedOption[] {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const { state } = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  if (state.status !== 'ready') return [];
  return state.data.items.map((place) => {
    const name = pick(place.name_ar, place.name_en);
    return { id: place.id, name: place.status === 'ACTIVE' ? name : t('roster.filter.closedPlace', { name }) };
  });
}

/** The name of a group header: the unit or location, «بلا وحدة» / «بلا موقع عمل» for null. */
export function useGroupName(groupBy: RosterGroupBy | '', units: readonly NamedOption[], locations: readonly NamedOption[]) {
  const { t } = useScheduleTranslation();
  return (id: string | null) => {
    if (groupBy === 'ORG_UNIT') return id ? (units.find((unit) => unit.id === id)?.name ?? t('roster.group.unknown')) : t('roster.group.noOrgUnit');
    if (groupBy === 'WORK_LOCATION') return id ? (locations.find((place) => place.id === id)?.name ?? t('roster.group.unknown')) : t('roster.group.noWorkLocation');
    return '';
  };
}

/** «مركز الرياض، 12 موظفاً» — the size is the group's count over every page. */
export function useGroupHeader(groupName: (id: string | null) => string) {
  const { t } = useScheduleTranslation();
  return (section: RosterSection) => t('roster.group.header', { name: groupName(section.id), employees: t('common.employees', { count: section.employees }) });
}

/** The work-location filter (hidden when the company has no locations, unless one is still chosen) and the grouping. */
export function RosterViewFields({
  filters,
  locations,
  onChange,
}: {
  filters: SavedRosterFilters;
  locations: readonly NamedOption[];
  onChange: (patch: Partial<SavedRosterFilters>) => void;
}) {
  const { t } = useScheduleTranslation();
  return (
    <>
      {locations.length > 0 || filters.work_location_id ? (
        <Field label={t('roster.filter.location')}>
          {(control) => (
            <Select {...control} name="work_location_id" value={filters.work_location_id} onChange={(event) => onChange({ work_location_id: event.target.value })}>
              <option value="">{t('roster.filter.all')}</option>
              {filters.work_location_id && !locations.some((place) => place.id === filters.work_location_id) ? (
                <option value={filters.work_location_id}>{t('roster.group.unknown')}</option>
              ) : null}
              {locations.map((place) => (
                <option key={place.id} value={place.id}>
                  {place.name}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      <Field label={t('roster.filter.group')}>
        {(control) => (
          <Select {...control} name="group_by" value={filters.group_by} onChange={(event) => onChange({ group_by: event.target.value as SavedRosterFilters['group_by'] })}>
            <option value="">{t('roster.filter.groupNone')}</option>
            <option value="ORG_UNIT">{t('roster.filter.groupOrgUnit')}</option>
            <option value="WORK_LOCATION">{t('roster.filter.groupWorkLocation')}</option>
          </Select>
        )}
      </Field>
    </>
  );
}

/** The four counters of one day, one per line; «بلا دوام» stands out when someone has no schedule. */
export function DayCounts({ count, label, className }: { count: RosterDayCount | undefined; label?: string; className?: string }) {
  const { t } = useScheduleTranslation();
  if (!count) return null;
  return (
    <ul aria-label={label} className={cn('flex flex-col gap-0.5 text-xs font-normal', className)}>
      {DAY_COUNT_KEYS.map((key) => (
        <li key={key} className={cn('tabular-nums', key === 'unassigned' && count.unassigned > 0 ? 'font-medium text-warning-fg' : 'text-muted-foreground')}>
          {t(`roster.counts.${key}`, { n: count[key] })}
        </li>
      ))}
    </ul>
  );
}
