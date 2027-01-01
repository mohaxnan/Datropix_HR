import { PlusIcon } from 'lucide-react';
import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { payrollApi } from '../../payrollApi';
import type { TripPolicy, TripPolicySummary } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { TripCityDialog } from './TripCityDialog';
import { TripEmployees } from './TripEmployees';
import { TripPlace } from './TripPlace';
import {
  NO_ERRORS,
  type PlaceDraft,
  type ReadPolicies,
  type Refused,
  STAY,
  type Taken,
  type TripDraft,
  type TripErrors,
  addPolicy,
  checkDraft,
  draftOf,
  hasErrors,
  mayAddPlace,
  newPlace,
  rebased,
  replacePolicy,
  sameDraft,
} from './tripPolicy';

interface Props {
  /** null = a new policy. */
  policy: TripPolicy | null;
  policies: readonly TripPolicySummary[];
  read: ReadPolicies;
  guard: ReturnType<typeof useLeaveGuard>;
  /** Something is typed that is not saved, or it is being saved. */
  onTyped: (typed: boolean) => void;
  onClose: () => void;
  onSaved: (policy: TripPolicy) => void;
}

/** The form of a trip policy, at the side of the page. What is typed stays whatever the server answers. */
export function TripPolicyDrawer({ policy, policies, read, guard, onTyped, onClose, onSaved }: Props) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const ids = useId();
  const [opener] = useState(() => document.activeElement);
  const form = useRef<HTMLFormElement>(null);
  const top = useRef<HTMLDivElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const [known] = useState(() => new Set(policies.map(({ id }) => id)));
  const cities = useApiLoad(() => payrollApi.tripCities(client), [client]);

  /** The policy the form is typed over. */
  const [from, setFrom] = useState(policy);
  const [draft, setDraft] = useState<TripDraft>(() => draftOf(policy));
  const [errors, setErrors] = useState<TripErrors>(NO_ERRORS);
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(new Set());
  const [saving, setSaving] = useState(false);
  const [doubt, setDoubt] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refused, setRefused] = useState<Refused | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  /** A policy that has the name of this new one since the last try. */
  const [there, setThere] = useState<TripPolicy | null>(null);
  const [closing, setClosing] = useState(false);
  const [choosing, setChoosing] = useState(false);
  /** The destination a new city is added for. */
  const [cityFor, setCityFor] = useState<string | null>(null);

  const dirty = !sameDraft(draft, draftOf(from));
  const held = dirty || saving;
  useEffect(() => {
    onTyped(held);
    return () => onTyped(false);
  }, [held, onTyped]);

  const saved = new Map(from?.destinations.map((place) => [place.city_id, place.city_name]));
  const cityList = cities.state.status === 'ready' ? cities.state.data.items : [];
  const cityName = (id: string) => cityList.find((city) => city.id === id)?.name ?? saved.get(id) ?? '';
  const personName = (person: { name_ar: string; name_en: string }) => pick(person.name_ar, person.name_en);
  const list = (names: readonly string[]) => names.join(t('paySettings.people.separator'));

  function change(next: Partial<TripDraft>) {
    setDraft((before) => ({ ...before, ...next }));
    setFailure(null);
  }
  function changePlace(key: string, next: Partial<PlaceDraft>) {
    change({ places: draft.places.map((place) => (place.key === key ? { ...place, ...next } : place)) });
    setErrors(({ name, places }) => {
      const wrong = Object.fromEntries(Object.entries(places.get(key) ?? {}).filter(([field]) => !(field in next)));
      const others = [...places].filter(([other]) => other !== key);
      return { name, places: new Map(Object.keys(wrong).length > 0 ? [...others, [key, wrong]] : others) };
    });
  }
  function fold(key: string, open: boolean) {
    setUnfolded((before) => new Set(open ? [...before, key] : [...before].filter((one) => one !== key)));
  }
  function addPlace() {
    const place = newPlace();
    change({ places: [...draft.places, place] });
    fold(place.key, true);
    requestAnimationFrame(() => document.getElementById(`${ids}-${place.key}`)?.querySelector('select')?.focus());
  }
  function removePlace(key: string) {
    change({ places: draft.places.filter((place) => place.key !== key) });
    setErrors(({ name, places }) => ({ name, places: new Map([...places].filter(([other]) => other !== key)) }));
    requestAnimationFrame(() => addButton.current?.focus());
  }

  const takenNames = ({ name, basis, people, cities: changed }: Taken, now: TripPolicy) => {
    const city = (id: string) => cityName(id) || (now.destinations.find((place) => place.city_id === id)?.city_name ?? '');
    return list([
      ...(name ? [t('paySettings.expenses.trip.name')] : []),
      ...(basis ? [t('paySettings.expenses.trip.basis')] : []),
      ...(people ? [t('paySettings.expenses.trip.people')] : []),
      ...changed.map((id) => t('paySettings.expenses.trip.placeNamed', { city: city(id) })),
    ]);
  };

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving || !dirty) return;
    setNotice(null);
    setFailure(null);
    setRefused(null);
    setThere(null);
    const found = checkDraft(draft);
    setErrors(found);
    if (hasErrors(found)) {
      setUnfolded((before) => new Set([...before, ...found.places.keys()]));
      requestAnimationFrame(() => form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    setSaving(true);
    const outcome = from ? await replacePolicy(client, from, draft, read) : await addPolicy(client, draft, known, doubt, read);
    setSaving(false);
    switch (outcome.kind) {
      case 'saved':
        return onSaved(outcome.item);
      case 'nameTaken':
        setErrors({ name: 'paySettings.expenses.trip.nameTaken', places: new Map() });
        requestAnimationFrame(() => form.current?.querySelector<HTMLElement>('[name="name"]')?.focus());
        return;
      case 'stale': {
        const { draft: next, taken } = rebased(draft, draftOf(from), draftOf(outcome.item));
        setDraft(next);
        setNotice(t('paySettings.expenses.trip.stale', { names: takenNames(taken, outcome.item) }));
        setFrom(outcome.item);
        break;
      }
      case 'exists':
        setDoubt(true);
        setThere(outcome.item);
        break;
      case 'gone':
        // The next save adds it anew, with everything that is typed.
        setFrom(null);
        setNotice(t('paySettings.expenses.trip.gone'));
        break;
      case 'people':
        setRefused(outcome.refused);
        break;
      case 'refused':
        setFailure(outcome.failure);
        break;
      default:
        setDoubt(true);
        setNotice(t(`paySettings.items.lost.${outcome.kind}`));
    }
    requestAnimationFrame(() => top.current?.focus());
  }

  /** Escape, the cross and a click beside the drawer: something typed is not lost without a question. */
  const close = () => {
    if (held) setClosing(true);
    else onClose();
  };
  const word = (key: string | undefined) => (key ? t(key, { max: 365 }) : undefined);

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : close())}>
      <DrawerContent
        closeLabel={t('common.close')}
        aria-describedby={undefined}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          const moved = document.activeElement !== null && document.activeElement !== document.body;
          if (!moved && opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <form ref={form} noValidate onSubmit={(event) => void submit(event)} className="flex min-h-0 grow flex-col">
          <div className="flex min-h-0 grow flex-col gap-5 overflow-y-auto px-5.5 py-4.5 *:shrink-0">
            <DialogTitle className="text-xl">{t(from ? 'paySettings.expenses.trip.editTitle' : 'paySettings.expenses.trip.addTitle')}</DialogTitle>
            <div ref={top} tabIndex={-1} className="flex flex-col gap-3 outline-none empty:hidden">
              {notice ? (
                <InlineMessage tone="warning" role="alert">
                  {notice}
                </InlineMessage>
              ) : null}
              {there ? (
                <InlineMessage tone="warning" role="alert">
                  <p>{t('paySettings.expenses.trip.exists', { name: there.name })}</p>
                  <Button
                    type="button"
                    variant="outline"
                    className="mt-2 max-md:h-11"
                    onClick={() => {
                      setFrom(there);
                      setDraft(draftOf(there));
                      setErrors(NO_ERRORS);
                      setUnfolded(new Set());
                      setDoubt(false);
                      setThere(null);
                      top.current?.focus();
                    }}
                  >
                    {t('paySettings.expenses.trip.openThere')}
                  </Button>
                </InlineMessage>
              ) : null}
              {failure ? <SaveFailureMessage failure={failure} /> : null}
              {refused ? (
                <InlineMessage tone="warning" role="alert">
                  <p>{t(`paySettings.expenses.trip.refused.${refused.why}`)}</p>
                  <ul className="mt-1 list-disc ps-5">
                    {refused.people.map(({ person, where }) => (
                      <li key={person.id}>{where === null ? personName(person) : t('paySettings.expenses.trip.refused.where', { name: personName(person), policy: where })}</li>
                    ))}
                  </ul>
                  <Button
                    type="button"
                    variant="outline"
                    className="mt-2 max-md:h-11"
                    onClick={() => {
                      const out = new Set(refused.people.map(({ person }) => person.id));
                      change({ people: draft.people.filter(({ id }) => !out.has(id)) });
                      setRefused(null);
                      top.current?.focus();
                    }}
                  >
                    {t('paySettings.expenses.trip.refused.takeOut')}
                  </Button>
                </InlineMessage>
              ) : null}
            </div>
            <Field label={t('paySettings.expenses.trip.name')} hint={t('paySettings.expenses.trip.nameHint')} required error={word(errors.name)}>
              {(control) => (
                <Input
                  {...control}
                  name="name"
                  autoComplete="off"
                  value={draft.name}
                  disabled={saving}
                  onChange={({ target }) => {
                    change({ name: target.value });
                    setErrors(({ places }) => ({ places }));
                  }}
                />
              )}
            </Field>
            <fieldset className="flex flex-col gap-2" disabled={saving}>
              <legend className="mb-2 text-sm font-medium">{t('paySettings.expenses.trip.basis')}</legend>
              {STAY.map((basis) => (
                <label key={basis} className="flex items-start gap-2.5 text-sm max-md:min-h-11">
                  <input
                    type="radio"
                    name="basis"
                    className="mt-0.5 size-4 shrink-0 accent-primary"
                    aria-describedby={`${ids}-${basis}`}
                    aria-labelledby={`${ids}-${basis}-label`}
                    checked={draft.basis === basis}
                    onChange={() => change({ basis })}
                  />
                  <span>
                    <span id={`${ids}-${basis}-label`} className="block font-medium">
                      {t(`paySettings.expenses.trip.basisOf.${basis}`)}
                    </span>
                    <span id={`${ids}-${basis}`} className="block text-xs text-muted-foreground">
                      {t(`paySettings.expenses.trip.basisAbout.${basis}`)}
                    </span>
                  </span>
                </label>
              ))}
            </fieldset>
            <section aria-labelledby={`${ids}-people`} className="flex flex-col gap-2">
              <h3 id={`${ids}-people`} className="text-sm font-medium">
                {t('paySettings.expenses.trip.people')}
              </h3>
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-input bg-muted px-3.5 py-2">
                <p role="status" className="text-sm">
                  {draft.people.length > 0 ? t('paySettings.expenses.trip.peopleCount', { n: draft.people.length }) : t('paySettings.expenses.trip.nobody')}
                </p>
                <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={() => setChoosing(true)}>
                  {t('paySettings.expenses.trip.choosePeople')}
                </Button>
              </div>
            </section>
            <section aria-labelledby={`${ids}-places`} className="flex flex-col gap-3">
              <h3 id={`${ids}-places`} className="text-sm font-medium">
                {t('paySettings.expenses.trip.places')}
              </h3>
              {cities.state.status === 'failed' ? (
                <InlineMessage tone="danger" role="alert">
                  <p>{t('paySettings.expenses.trip.city.failed')}</p>
                  <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={cities.reload}>
                    {t('landing.retry')}
                  </Button>
                </InlineMessage>
              ) : null}
              {draft.places.map((place) => (
                <TripPlace
                  key={place.key}
                  id={`${ids}-${place.key}`}
                  place={place}
                  name={cityName(place.city)}
                  fixed={saved.has(place.city)}
                  cities={cityList.filter(({ id }) => id === place.city || !draft.places.some(({ city }) => city === id))}
                  loading={cities.state.status === 'loading'}
                  errors={errors.places.get(place.key) ?? {}}
                  open={unfolded.has(place.key)}
                  disabled={saving}
                  onOpen={(open) => fold(place.key, open)}
                  onChange={(next) => changePlace(place.key, next)}
                  onRemove={() => removePlace(place.key)}
                  onNewCity={() => setCityFor(place.key)}
                />
              ))}
              <Button ref={addButton} type="button" variant="outline" className="self-start max-md:h-11" disabled={saving || !mayAddPlace(draft)} onClick={addPlace}>
                <PlusIcon aria-hidden="true" />
                {t('paySettings.expenses.trip.addPlace')}
              </Button>
            </section>
          </div>
          <div className="flex flex-wrap items-center gap-2 border-t border-border px-5.5 py-4.5">
            <Button type="submit" className="max-md:h-11" disabled={!dirty || saving}>
              {saving ? t('paySettings.expenses.saving') : t('paySettings.expenses.trip.send')}
            </Button>
            <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={onClose}>
              {t('paySettings.cancel')}
            </Button>
          </div>
        </form>
        {/* Outside of the form: an event of theirs would reach it. */}
        {choosing ? (
          <TripEmployees
            policyId={from?.id ?? null}
            chosen={draft.people}
            onClose={() => setChoosing(false)}
            onChosen={(people) => {
              change({ people });
              setRefused(null);
              setChoosing(false);
            }}
          />
        ) : null}
        {cityFor ? (
          <TripCityDialog
            used={new Set(draft.places.map(({ city }) => city))}
            onClose={() => setCityFor(null)}
            onCities={(items) => cities.setData({ items: [...items] })}
            cities={cityList}
            onAdded={(city) => {
              changePlace(cityFor, { city: city.id });
              setCityFor(null);
            }}
          />
        ) : null}
        {closing || guard.asking ? (
          <LeaveDrawer
            saving={saving}
            onStay={() => {
              setClosing(false);
              guard.stay();
            }}
            onLeave={() => {
              // "Leave" may end on the same page again, so the drawer closes in any case.
              if (guard.asking) guard.leave();
              onClose();
            }}
          />
        ) : null}
      </DrawerContent>
    </Dialog>
  );
}

/** Asked before something typed is lost. While it is being saved, leaving is not offered: the change may be stored all the same. */
function LeaveDrawer({ saving, onStay, onLeave }: { saving: boolean; onStay: () => void; onLeave: () => void }) {
  const { t } = usePayrollTranslation();
  const stay = useRef<HTMLButtonElement>(null);
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onStay())}>
      <DialogContent
        closeLabel={t('drawer.leave.stay')}
        onOpenAutoFocus={(event) => {
          // Enter pressed at once loses nothing.
          event.preventDefault();
          stay.current?.focus();
        }}
      >
        <DialogTitle>{t(saving ? 'paySettings.expenses.saving' : 'drawer.leave.title')}</DialogTitle>
        <DialogDescription>{t(saving ? 'paySettings.expenses.trip.wait' : 'drawer.leave.text')}</DialogDescription>
        <DialogFooter>
          {saving ? null : (
            <Button type="button" variant="outline" onClick={onLeave}>
              {t('drawer.leave.go')}
            </Button>
          )}
          <Button ref={stay} type="button" onClick={onStay}>
            {t(saving ? 'common.close' : 'drawer.leave.stay')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
