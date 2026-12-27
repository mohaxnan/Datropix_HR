import { useId } from 'react';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { cataloguesApi } from '@/modules/people/catalogues/cataloguesApi';
import { jobApi } from '@/modules/people/job/jobApi';
import { peopleApi } from '@/modules/people/peopleApi';
import type { Errors } from './leaveModel';
import { type HolidayField, type HolidayValues, MAX_HOLIDAY_PLACES, PLACE_LISTS, type PlaceList, holidayScope } from './holidaysModel';
import type { Holiday } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

/**
 * The places a holiday may be limited to (T-0254 S4): work locations, areas, departments (with their sub-units). A list
 * the reader may not read only loses its names: the holiday still shows how many places it names.
 */

export interface PlaceOption {
  id: string;
  name: string;
}

interface PlaceKind {
  status: 'loading' | 'failed' | 'ready';
  options: PlaceOption[];
}

export type HolidayPlaces = Record<PlaceList, PlaceKind>;

function kindOf<T extends { id: string; name_ar: string; name_en: string }>(
  state: LoadState<{ items: T[] }>,
  pick: (ar: string, en: string) => string,
  closed: (item: T) => boolean,
  closedName: (name: string) => string,
): PlaceKind {
  if (state.status !== 'ready') return { status: state.status, options: [] };
  return {
    status: 'ready',
    options: state.data.items.map((item) => {
      const name = pick(item.name_ar, item.name_en);
      return { id: item.id, name: closed(item) ? closedName(name) : name };
    }),
  };
}

/** The three lists, read once for the holidays tab (the table names the places, the form chooses them). */
export function useHolidayPlaces(): HolidayPlaces {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const locations = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const areas = useApiLoad(() => cataloguesApi.listAreas(client), [client]);
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const closedName = (name: string) => t('holidays.scope.closed', { name });
  return {
    work_location_ids: kindOf(locations.state, pick, (place) => place.status !== 'ACTIVE', closedName),
    area_ids: kindOf(areas.state, pick, (area) => !area.active, closedName),
    org_unit_ids: kindOf(units.state, pick, () => false, closedName),
  };
}

/** «الشركة كلها» or the chosen places by name («موقع الرياض، المنطقة الغربية»); an unknown one reads «مكان محذوف». */
export function useScopeText(places: HolidayPlaces) {
  const { t } = useLeaveTranslation();
  return (holiday: Holiday): string => {
    if (holidayScope(holiday) === 'COMPANY') return t('holidays.scope.company');
    const names: string[] = [];
    for (const list of PLACE_LISTS) {
      const ids = holiday[list] ?? [];
      const kind = places[list];
      if (ids.length === 0) continue;
      if (kind.status !== 'ready') {
        names.push(t(`holidays.scope.count.${list}`, { count: ids.length }));
        continue;
      }
      for (const id of ids) names.push(kind.options.find((option) => option.id === id)?.name ?? t('holidays.scope.gone'));
    }
    return names.join(t('holidays.scope.separator'));
  };
}

/** Whole company, or chosen places (a list of checkboxes per kind). */
export function HolidayScopeFields({
  values,
  errors,
  places,
  onChange,
}: {
  values: HolidayValues;
  errors: Errors<HolidayField>;
  places: HolidayPlaces;
  onChange: (patch: Partial<HolidayValues>) => void;
}) {
  const { t } = useLeaveTranslation();
  const scopeError = errors.applies_to ? t(errors.applies_to) : undefined;
  const errorId = `${useId()}-scope-error`;
  return (
    <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4" aria-describedby={scopeError ? errorId : undefined}>
      <legend className="px-1 text-sm font-semibold">{t('holidays.scope.label')}</legend>
      <div className="flex flex-col gap-1">
        {(['COMPANY', 'CHOSEN'] as const).map((scope) => (
          <label key={scope} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input
              type="radio"
              name="holiday_applies_to"
              className="size-4 accent-primary"
              checked={values.applies_to === scope}
              // u764-5: the refusal belongs to the choice, so each radio carries it.
              aria-invalid={scopeError ? true : undefined}
              aria-describedby={scopeError ? errorId : undefined}
              onChange={() => onChange({ applies_to: scope })}
            />
            {t(`holidays.scope.${scope}`)}
          </label>
        ))}
      </div>
      {values.applies_to === 'CHOSEN' ? (
        <>
          <p className="text-sm text-muted-foreground">{t('holidays.scope.orNote')}</p>
          {PLACE_LISTS.map((list) => (
            <PlaceChecks key={list} list={list} values={values} kind={places[list]} error={errors[list] ? t(errors[list]!) : undefined} onChange={onChange} />
          ))}
        </>
      ) : null}
      {scopeError ? (
        <p id={errorId} role="alert" className="text-xs font-medium text-danger-fg">
          {scopeError}
        </p>
      ) : null}
    </fieldset>
  );
}

function PlaceChecks({
  list,
  values,
  kind,
  error,
  onChange,
}: {
  list: PlaceList;
  values: HolidayValues;
  kind: PlaceKind;
  error?: string;
  onChange: (patch: Partial<HolidayValues>) => void;
}) {
  const { t } = useLeaveTranslation();
  const chosen = values[list];
  const full = chosen.length >= MAX_HOLIDAY_PLACES;
  const toggle = (id: string, on: boolean) => onChange({ [list]: on ? [...chosen, id] : chosen.filter((item) => item !== id) } as Partial<HolidayValues>);
  // A place chosen before and gone since (or not readable now) stays named, so it can be taken off.
  const unknown = kind.status === 'ready' ? chosen.filter((id) => !kind.options.some((option) => option.id === id)) : [];
  const errorId = `${useId()}-error`;
  return (
    <fieldset className="flex flex-col gap-1" aria-describedby={error ? errorId : undefined}>
      <legend className="text-sm font-medium">{t(`holidays.scope.kind.${list}`)}</legend>
      {list === 'org_unit_ids' ? <p className="text-xs text-muted-foreground">{t('holidays.scope.subUnits')}</p> : null}
      {kind.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('holidays.scope.loading')}</p> : null}
      {kind.status === 'failed' ? (
        <p className="text-sm text-muted-foreground">
          {t('holidays.scope.failed')}
          {/* u764-7: the names cannot be shown, but what was chosen is still sent with the holiday. */}
          {chosen.length > 0 ? ` ${t('holidays.scope.failedKept')}` : ''}
        </p>
      ) : null}
      {kind.status === 'ready' && kind.options.length === 0 ? <p className="text-sm text-muted-foreground">{t('holidays.scope.none')}</p> : null}
      {kind.options.map((option) => (
        <label key={option.id} className="flex min-h-(--control-height) items-center gap-2 text-sm">
          <input
            type="checkbox"
            className="size-4 accent-primary"
            checked={chosen.includes(option.id)}
            disabled={full && !chosen.includes(option.id)}
            onChange={(event) => toggle(option.id, event.target.checked)}
          />
          {option.name}
        </label>
      ))}
      {unknown.map((id, index) => (
        <label key={id} className="flex min-h-(--control-height) items-center gap-2 text-sm">
          <input type="checkbox" className="size-4 accent-primary" checked onChange={() => toggle(id, false)} />
          {/* u764-6: several gone places are numbered, so each box has its own name. */}
          {unknown.length > 1 ? t('holidays.scope.goneN', { n: index + 1 }) : t('holidays.scope.gone')}
        </label>
      ))}
      {error ? (
        <p id={errorId} role="alert" className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </fieldset>
  );
}
