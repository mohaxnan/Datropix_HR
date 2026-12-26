import { Link } from '@/app/router';
import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { timeZoneKey } from '@/modules/settings/settingsModel';
import type { RecordForm } from '../file/useRecordForm';
import type { WorkLocation } from '../job/jobApi';
import type { WorkLocationValues } from '../job/jobForm';
import { PEOPLE_PATHS } from '../paths';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { locationTimeZones } from './areasModel';
import { cataloguesApi } from './cataloguesApi';
import { offeredValues } from './cataloguesModel';

/** A zone by its city where the screen knows one («دبي (Asia/Dubai)»), else by its IANA id. */
export function useZoneLabel() {
  const { t, i18n } = usePeopleTranslation();
  return (zone: string): { label: string; named: boolean } => {
    const key = `area.tz.${timeZoneKey(zone)}`;
    return i18n.exists(key, { ns: 'people' }) ? { label: `${t(key as never)} (${zone})`, named: true } : { label: zone, named: false };
  };
}

/**
 * The area and the time zone of a work location (T-0249 S2). Only switched-on areas are offered; the
 * place's own area stays in the list, marked, when it was switched off since. No zone = the company's time.
 */
export function LocationAreaFields({ record, location }: { record: RecordForm<WorkLocationValues>; location: WorkLocation | null }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const zoneLabel = useZoneLabel();
  const { state } = useApiLoad(() => cataloguesApi.listAreas(client), [client]);
  const current = location?.area ?? null;
  const areas = state.status === 'ready' ? offeredValues(state.data.items, current?.id) : [];
  // Not read (yet, or refused): the place's own area by itself, so that saving keeps it.
  const choices: ReadonlyArray<{ id: string; name_ar: string; name_en: string; active: boolean }> =
    state.status === 'ready' ? areas : current ? [current] : [];
  const offLabel = (name: string, active: boolean) => (active ? name : t('catalogue.offOption', { name }));
  const none = state.status === 'ready' && state.data.items.length === 0;
  const areaHint =
    state.status === 'failed' ? (
      t('area.field.unreadable')
    ) : none ? (
      <>
        {t('area.field.none')}{' '}
        <Link href={PEOPLE_PATHS.areas} className="rounded-input font-medium underline underline-offset-2 outline-none focus-visible:ring-2 focus-visible:ring-ring">
          {t('area.field.addLink')}
        </Link>
      </>
    ) : (
      t('area.field.hint')
    );
  return (
    <>
      <Field label={t('area.field.label')} hint={areaHint} error={record.error('area_id')}>
        {(control) => (
          <Select {...control} name="area_id" value={record.values.area_id} onChange={({ target }) => record.set('area_id', target.value)}>
            <option value="">{t('area.field.empty')}</option>
            {choices.map((area) => (
              <option key={area.id} value={area.id}>
                {offLabel(pick(area.name_ar, area.name_en), area.active)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t('area.zone.label')} hint={t('area.zone.hint')} error={record.error('time_zone')}>
        {(control) => (
          <Select {...control} name="time_zone" value={record.values.time_zone} onChange={({ target }) => record.set('time_zone', target.value)}>
            <option value="">{t('area.zone.company')}</option>
            {locationTimeZones(record.values.time_zone).map((zone) => {
              const { label, named } = zoneLabel(zone);
              return (
                <option key={zone} value={zone} dir={named ? undefined : 'ltr'}>
                  {label}
                </option>
              );
            })}
          </Select>
        )}
      </Field>
    </>
  );
}
