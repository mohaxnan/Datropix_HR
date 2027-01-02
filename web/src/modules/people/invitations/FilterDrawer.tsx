import { type FormEvent, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogFooter, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { jobApi } from '../job/jobApi';
import { useBilingual } from '../peopleUi';
import { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type InvitationFilters, STATES } from './invitationsModel';

type Panel = Pick<InvitationFilters, 'state' | 'org_unit_id' | 'work_location_id'>;

/** The filters, used together when «apply» is pressed. */
export function FilterDrawer({ filters, onClose, onApply }: { filters: InvitationFilters; onClose: () => void; onApply: (panel: Panel) => void }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const client = useApiClient();
  const { units } = usePeopleLookups();
  const { state: places } = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const [panel, setPanel] = useState<Panel>({ state: filters.state, org_unit_id: filters.org_unit_id, work_location_id: filters.work_location_id });
  const change = (part: Partial<Panel>) => setPanel((now) => ({ ...now, ...part }));

  function submit(event: FormEvent) {
    event.preventDefault();
    onApply(panel);
  }

  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DrawerContent closeLabel={t('common.cancel')} aria-describedby={undefined} className="max-w-md overflow-y-auto p-6">
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogTitle>{t('invitations.filter.title')}</DialogTitle>
          <Field label={t('invitations.col.state')}>
            {(control) => (
              <Select {...control} value={panel.state} onChange={(event) => change({ state: event.target.value as Panel['state'] })}>
                <option value="">{t('list.all')}</option>
                {STATES.map((state) => (
                  <option key={state} value={state}>
                    {t(`invitations.state.${state}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.orgUnit')} hint={t('list.orgUnitHint')}>
            {(control) => (
              <Select {...control} value={panel.org_unit_id} onChange={(event) => change({ org_unit_id: event.target.value })}>
                <option value="">{t('list.all')}</option>
                {units.map((unit) => (
                  <option key={unit.id} value={unit.id}>
                    {pick(unit.name_ar, unit.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.col.WORK_LOCATION')} hint={t('invitations.filter.placeHint')}>
            {(control) => (
              <Select {...control} value={panel.work_location_id} onChange={(event) => change({ work_location_id: event.target.value })}>
                <option value="">{t('list.all')}</option>
                {places.status === 'ready'
                  ? places.data.items.map((place) => (
                      <option key={place.id} value={place.id}>
                        {pick(place.name_ar, place.name_en)}
                      </option>
                    ))
                  : null}
              </Select>
            )}
          </Field>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onApply({ state: '', org_unit_id: '', work_location_id: '' })}>
              {t('list.clear')}
            </Button>
            <Button type="submit">{t('invitations.filter.apply')}</Button>
          </DialogFooter>
        </form>
      </DrawerContent>
    </Dialog>
  );
}
