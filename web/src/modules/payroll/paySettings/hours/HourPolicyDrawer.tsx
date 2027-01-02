import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import type { HourPolicy, HourPolicySaved } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { LeaveDrawer } from '../expenses/TripPolicyDrawer';
import { HourEmployees } from './HourEmployees';
import { HOURS, type HourDraft, type HourErrors, type HourPerson, MAX_HOUR_NAME, type ReadHours, addPolicy, checkDraft, draftOf, isChanged, rebased, replacePolicy } from './hourPolicy';

interface Props {
  /** null = a new policy. */
  policy: HourPolicy | null;
  policies: readonly HourPolicy[];
  read: ReadHours;
  guard: ReturnType<typeof useLeaveGuard>;
  /** Something is typed that is not saved, or it is being saved. */
  onTyped: (typed: boolean) => void;
  onClose: () => void;
  onSaved: (policy: HourPolicy, moved: HourPolicySaved['moved'] | null) => void;
}

/** The form of an hour rate policy, at the side of the page. What is typed stays whatever the server answers. */
export function HourPolicyDrawer({ policy, policies, read, guard, onTyped, onClose, onSaved }: Props) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const ids = useId();
  const [opener] = useState(() => document.activeElement);
  const form = useRef<HTMLFormElement>(null);
  const top = useRef<HTMLDivElement>(null);
  const [known] = useState(() => new Set(policies.map(({ id }) => id)));
  /** The policy the form is typed over. */
  const [from, setFrom] = useState(policy);
  const [draft, setDraft] = useState<HourDraft>(() => draftOf(policy));
  const [errors, setErrors] = useState<HourErrors>({});
  const [saving, setSaving] = useState(false);
  const [doubt, setDoubt] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [departed, setDeparted] = useState<readonly HourPerson[]>([]);
  const [closing, setClosing] = useState(false);
  const [choosing, setChoosing] = useState(false);

  const dirty = isChanged(draft, from);
  const held = dirty || saving;
  useEffect(() => {
    onTyped(held);
    return () => onTyped(false);
  }, [held, onTyped]);

  const nameOf = ({ name_ar: ar, name_en: en }: { name_ar: string; name_en: string | null }) => pick(ar, en ?? '') || ar;
  const others = policies.filter(({ id }) => id !== from?.id);
  const otherDefault = others.find(({ is_default: isDefault }) => isDefault);
  const placed = (from?.member_count ?? 0) + draft.added.size - draft.removed.size;
  const leaving = [...draft.added.values()].filter(({ from: other }) => other !== null).length;

  function change(next: Partial<HourDraft>, field?: keyof HourErrors) {
    setDraft((before) => ({ ...before, ...next }));
    setFailure(null);
    if (field) setErrors((before) => ({ ...before, [field]: undefined }));
  }
  function wrong(found: HourErrors) {
    setErrors(found);
    requestAnimationFrame(() => form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving || !dirty) return;
    setNotice(null);
    setFailure(null);
    setDeparted([]);
    const found = checkDraft(draft);
    if (Object.keys(found).length > 0) return wrong(found);
    setErrors({});
    setSaving(true);
    const outcome = from ? await replacePolicy(client, from, draft, read) : await addPolicy(client, draft, known, doubt, read);
    setSaving(false);
    switch (outcome.kind) {
      case 'saved':
        return onSaved(outcome.policy, outcome.moved);
      case 'fields':
        return wrong(outcome.errors);
      case 'stale': {
        const { draft: next, taken } = rebased(draft, from!, outcome.policy);
        const left = { ...next, ...outcome.people };
        setDraft(left);
        setFrom(outcome.policy);
        const names = taken.map((field) => t(`paySettings.hours.${field}`)).join(t('paySettings.people.separator'));
        // Compared as typed: `left` has the values of the other person in it already.
        if (!isChanged({ ...draft, ...outcome.people }, outcome.policy)) setNotice(t('paySettings.hours.nothingLeft'));
        else if (taken.length === 0) setNotice(t('paySettings.hours.stalePeople'));
        else setNotice(t(isChanged(left, outcome.policy) ? 'paySettings.hours.stale' : 'paySettings.hours.staleTaken', { names }));
        break;
      }
      case 'again':
        setFrom(outcome.policy);
        setDraft((before) => ({ ...before, ...outcome.people }));
        setNotice(t('paySettings.hours.again'));
        break;
      case 'gone':
        // The next save adds it anew. Who was to be taken out of it is in it no more.
        setFrom(null);
        setDraft((before) => ({ ...before, removed: new Map() }));
        setNotice(t('paySettings.hours.gone'));
        break;
      case 'departed':
        setDeparted(outcome.people);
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
  const word = (key: string | undefined) => (key ? t(key, { max: MAX_HOUR_NAME }) : undefined);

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
            <DialogTitle className="text-xl">{t(from ? 'paySettings.hours.editTitle' : 'paySettings.hours.addTitle')}</DialogTitle>
            <div ref={top} tabIndex={-1} className="flex flex-col gap-3 outline-none empty:hidden">
              {notice ? (
                <InlineMessage tone="warning" role="alert">
                  {notice}
                </InlineMessage>
              ) : null}
              {failure ? <SaveFailureMessage failure={failure} /> : null}
              {departed.length > 0 ? (
                <InlineMessage tone="warning" role="alert">
                  <p>{t('paySettings.expenses.trip.refused.gone')}</p>
                  <ul className="mt-1 list-disc ps-5">
                    {departed.map((person) => (
                      <li key={person.id}>{pick(person.name_ar, person.name_en)}</li>
                    ))}
                  </ul>
                  <Button
                    type="button"
                    variant="outline"
                    className="mt-2 max-md:h-11"
                    onClick={() => {
                      const out = new Set(departed.map(({ id }) => id));
                      change({ added: new Map([...draft.added].filter(([id]) => !out.has(id))) });
                      setDeparted([]);
                      top.current?.focus();
                    }}
                  >
                    {t('paySettings.expenses.trip.refused.takeOut')}
                  </Button>
                </InlineMessage>
              ) : null}
            </div>
            {(['nameAr', 'nameEn'] as const).map((field) => (
              <Field key={field} label={t(`paySettings.hours.${field}`)} required={field === 'nameAr'} error={word(errors[field])}>
                {(control) => <Input {...control} name={field} dir="auto" autoComplete="off" value={draft[field]} disabled={saving} onChange={({ target }) => change({ [field]: target.value }, field)} />}
              </Field>
            ))}
            <Field label={t('paySettings.hours.hoursADay')} hint={t('paySettings.hours.hoursHint')} required error={word(errors.hours)}>
              {(control) => (
                <Select {...control} name="hours" value={draft.hours ?? ''} disabled={saving} onChange={({ target }) => change({ hours: target.value ? Number(target.value) : null }, 'hours')}>
                  <option value="">{t('paySettings.hours.choose')}</option>
                  {HOURS.map((hours) => {
                    const other = others.find((one) => one.hours === hours);
                    return (
                      <option key={hours} value={hours} disabled={other !== undefined}>
                        {other ? t('paySettings.hours.usedBy', { n: hours, policy: nameOf(other) }) : hours}
                      </option>
                    );
                  })}
                </Select>
              )}
            </Field>
            <label className="flex items-start gap-2.5 text-sm max-md:min-h-11">
              <input
                type="checkbox"
                name="isDefault"
                className="mt-0.5 size-4 shrink-0 accent-primary"
                aria-labelledby={`${ids}-default`}
                aria-describedby={`${ids}-default-about`}
                checked={draft.isDefault}
                disabled={saving}
                onChange={({ target }) => change({ isDefault: target.checked })}
              />
              <span>
                <span id={`${ids}-default`} className="block font-medium">
                  {t('paySettings.hours.isDefault')}
                </span>
                <span id={`${ids}-default-about`} className="block text-xs text-muted-foreground">
                  {draft.isDefault && otherDefault
                    ? t('paySettings.hours.defaultTaken', { policy: nameOf(otherDefault) })
                    : t(from?.is_default && !draft.isDefault ? 'paySettings.hours.defaultOff' : 'paySettings.hours.defaultAbout')}
                </span>
              </span>
            </label>
            <fieldset className="flex flex-col gap-2" disabled={saving}>
              <legend className="mb-2 text-sm font-medium">{t('paySettings.hours.people')}</legend>
              {([false, true] as const).map((all) => (
                <label key={String(all)} className="flex items-start gap-2.5 text-sm max-md:min-h-11">
                  <input type="radio" name="all" className="mt-0.5 size-4 shrink-0 accent-primary" checked={draft.all === all} onChange={() => change({ all })} />
                  <span>{t(all ? 'paySettings.hours.allPeople' : 'paySettings.hours.chosenPeople')}</span>
                </label>
              ))}
              {draft.all ? (
                <p className="text-xs text-muted-foreground">{t('paySettings.hours.allAbout')}</p>
              ) : (
                <div className="flex flex-wrap items-center justify-between gap-3 rounded-input bg-muted px-3.5 py-2">
                  <p role="status" className="text-sm">
                    {placed > 0 ? t('paySettings.hours.count', { n: placed }) : t('paySettings.hours.nobody')}
                  </p>
                  <Button type="button" variant="outline" className="max-md:h-11" onClick={() => setChoosing(true)}>
                    {t('paySettings.hours.choosePeople')}
                  </Button>
                </div>
              )}
              {!draft.all && leaving > 0 ? <p className="text-xs text-muted-foreground">{t('paySettings.hours.leaving', { n: leaving })}</p> : null}
            </fieldset>
            <InlineMessage>
              <ul className="flex list-disc flex-col gap-1 ps-4">
                <li>{t('paySettings.hours.effect.formulas')}</li>
                <li>{t('paySettings.hours.effect.wholeMonth')}</li>
                <li>{t('paySettings.hours.runs')}</li>
              </ul>
            </InlineMessage>
          </div>
          <div className="flex flex-wrap items-center gap-2 border-t border-border px-5.5 py-4.5">
            <Button type="submit" className="max-md:h-11" disabled={!dirty || saving}>
              {saving ? t('paySettings.expenses.saving') : t(from ? 'paySettings.hours.update' : 'paySettings.hours.save')}
            </Button>
            <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={onClose}>
              {t('paySettings.cancel')}
            </Button>
          </div>
        </form>
        {/* Outside of the form: an event of theirs would reach it. */}
        {choosing ? (
          <HourEmployees
            policyId={from?.id ?? null}
            count={from?.member_count ?? 0}
            added={draft.added}
            removed={draft.removed}
            onClose={() => setChoosing(false)}
            onChosen={(people) => {
              change(people);
              setDeparted([]);
              setChoosing(false);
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
