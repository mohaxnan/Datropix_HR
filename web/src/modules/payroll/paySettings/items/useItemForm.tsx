import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { type BasisValues, MAX_BASIS_NOTE } from '../../NameBasis';
import { MAX_ENTRY_NAME, nameProblem, takenAlready, takenLine } from '../../entryName';
import type { PayItem, PayItemInput, PayItemKind } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { type ItemOutcome, type ReadItems, addItem, changeItem, cleanName } from './itemChanges';
import { useItemAbout, useItemName } from './itemName';
import { useTrouble } from './itemTrouble';
import { type ItemValue, isHousing } from './itemValue';

// What the form of a pay item holds, checks and saves (T-0280 S2, S3). Each has a page for it (`ItemFormPage`).

/** Contract `PayItemInput`: the longest name of an allowance, and the longest description. */
const MAX_ALLOWANCE_NAME = 100;
export const MAX_DESCRIPTION = 500;

/** What the server refuses for the item as a whole, each in its own words. */
export const REFUSED: Record<string, string> = {
  IN_OPEN_RUN: 'paySettings.items.refused.inOpenRun',
  IN_OPEN_TRIPS: 'paySettings.items.refused.inOpenTrips',
  IN_OPEN_TICKETS: 'paySettings.items.refused.inOpenTickets',
  ITEM_USED: 'paySettings.items.refused.used',
  READY_ITEM: 'paySettings.items.refused.ready',
  CONTRACT_ITEM: 'paySettings.items.refused.contract',
  STALE_VERSION: 'paySettings.items.refused.stale',
  SWITCH_LOCKED: 'paySettings.items.refused.locked',
  IN_CONTRACTS: 'paySettings.items.refused.inContracts',
};

export interface DialogProps {
  item: PayItem;
  read: ReadItems;
  onClose: () => void;
  onSaved: (item: PayItem) => void;
  /** The item is not there any more, or joined into another one. */
  onGone: (joined: boolean) => void;
  /** The items on the screen, to name those a refusal is about. */
  items: readonly PayItem[];
}

type Values = { name_ar: string; name_en: string; description: string } & BasisValues;
const valuesOf = (item: PayItem | null): Values => ({
  name_ar: item?.name_ar ?? '',
  name_en: item?.name_en ?? '',
  description: item?.description ?? '',
  basis: item?.legal_basis ?? '',
  note: item?.legal_basis_note ?? '',
});
type Errors = Partial<Record<keyof Values, string>>;

export interface HalfSaved {
  /** What was calculated before is not right any more, or may not be. */
  recalculate: boolean;
  /** `added`: it is new, with the fixed value every item starts with. `part`: some of the change. `none`: nothing for certain. */
  saved: 'added' | 'part' | 'none';
  /** No answer came for the way of working out: it may be saved or not. */
  unknown: boolean;
}

export interface FormProps extends Omit<DialogProps, 'item' | 'onSaved'> {
  kind: PayItemKind;
  item: PayItem | null;
  /** Another item of the company with this name. */
  sameNamed: (typed: string) => PayItem | undefined;
  /** Leads to joining this item into the other one; absent when they cannot be joined. */
  onJoin?: (item: PayItem, into: string) => void;
  /** Puts a ready item back whose name was typed. */
  onRestore?: (code: string) => void;
  /** The form is left after only a part was saved, or without knowing what was. */
  onHalf?: (item: PayItem, how: HalfSaved) => void;
  /** `recalculate`: what was calculated before is not right any more. */
  onSaved: (item: PayItem, recalculate: boolean) => void;
}

/** `item` = null: a new one. `value`: how it is worked out, saved in a second step. */
export function useItemForm({
  kind,
  item,
  setItem,
  items,
  value,
  groupName,
  read,
  sameNamed,
  onJoin,
  onRestore,
  onClose,
  onSaved,
  onHalf,
  onGone,
}: FormProps & { setItem: (item: PayItem | null) => void; value?: ItemValue; groupName?: (id: string) => string | undefined }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const aboutItem = useItemAbout();
  const [known] = useState(() => new Set(items.map(({ code }) => code)));
  const [values, setValues] = useState(() => valuesOf(item));
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const [doubt, setDoubt] = useState(false);
  const [taken, setTaken] = useState(false);
  /** The name is that of a ready item that was taken off the list: its code. */
  const [removed, setRemoved] = useState<string | null>(null);
  /** An earlier try of this form saved a part: whether a run has to be calculated again for it, and whether the way of working out was saved for one scope. */
  const [before, setBefore] = useState<{ recalculate: boolean; value: boolean } | null>(null);
  /** This form added the item, and is not done with it. */
  const [added, setAdded] = useState(false);
  const trouble = useTrouble(REFUSED, items);

  const most = kind === 'ALLOWANCE' ? MAX_ALLOWANCE_NAME : MAX_ENTRY_NAME;
  // A ready item keeps its name, also one the company changed before that was so.
  const named = !item || item.source === 'COMPANY';
  const withBasis = kind === 'DEDUCTION' && named;
  /** A new item is named in both languages, and one that has both keeps both. */
  const englishNeeded = named && (!item || item.name_en !== null);
  /** A new deduction needs a basis, and one that has a basis keeps one. */
  const basisNeeded = withBasis && (!item || item.legal_basis !== null);

  function change(next: Partial<Values>) {
    setValues((before) => ({ ...before, ...next }));
    setErrors((before) => Object.fromEntries(Object.entries(before).filter(([field]) => !(field in next))));
    if ('name_ar' in next) {
      setTaken(false);
      setRemoved(null);
    }
  }

  function check(): Errors {
    const found: Errors = {};
    const put = (field: keyof Values, problem: string | null | false) => {
      if (problem) found[field] = problem;
    };
    // A name that stays is not checked: a rule may be younger than the name.
    if (named && cleanName(values.name_ar) !== item?.name_ar) put('name_ar', nameProblem(values.name_ar, most));
    if (named && (!item || cleanName(values.name_en) !== (item.name_en ?? ''))) put('name_en', (englishNeeded || values.name_en.trim() !== '') && nameProblem(values.name_en, most));
    put('description', [...values.description.trim()].length > MAX_DESCRIPTION && 'paySettings.items.form.descriptionLong');
    if (withBasis) {
      put('basis', basisNeeded && !values.basis && 'paySettings.items.form.basisMissing');
      put('note', Boolean(values.basis) && [...values.note.trim()].length > MAX_BASIS_NOTE && 'basis.noteLong');
    }
    return found;
  }

  /** The answer of the server at its field; false when it belongs to none. */
  function atFields(failure: ApiFailure): boolean {
    const found: Errors = {};
    let nameTaken = false;
    for (const { field, code } of failure.details) {
      if (field === 'name_ar' && code === 'NAME_TAKEN') {
        nameTaken = true;
        found.name_ar = 'names.taken';
      } else if ((field === 'name_ar' || field === 'name_en') && code === 'NOT_ALLOWED') found[field] = 'paySettings.items.form.readyName';
      else if (field === 'name_ar' && code === 'LISTED_NAME') found.name_ar = 'names.listedName';
      else if (field === 'name_ar' || field === 'name_en') {
        const key = { REQUIRED: 'paySettings.items.required', TOO_LONG: most === MAX_ENTRY_NAME ? 'entries.error.nameLong' : 'form.tooLong', INVALID_VALUE: 'entries.error.nameSymbols', RESERVED_NAME: 'entries.error.nameReserved' }[code];
        if (key) found[field] = key;
      } else if (field === 'description' && code === 'TOO_LONG') found.description = 'paySettings.items.form.descriptionLong';
      else if (field === 'legal_basis' && code === 'REQUIRED') found.basis = 'paySettings.items.form.basisMissing';
      else if (field === 'legal_basis_note' && code === 'TOO_LONG') found.note = 'basis.noteLong';
    }
    if (Object.keys(found).length === 0) return false;
    setErrors(found);
    setTaken(nameTaken);
    setRemoved(failure.details.find(({ field }) => field === 'removed_item')?.code ?? null);
    return true;
  }

  /** The form goes on from `now`: what somebody else changed since `from` is shown, and what was typed in the others stays. */
  function takeOver(from: PayItem | null, now: PayItem) {
    const [before, after] = [valuesOf(from), valuesOf(now)];
    const changed = (Object.keys(after) as Array<keyof Values>).filter((field) => after[field] !== before[field]);
    setValues((typed) => ({ ...typed, ...Object.fromEntries(changed.map((field) => [field, after[field]])) }));
    setItem(now);
    return changed;
  }

  /** Somebody else was faster. */
  function rebase(now: PayItem) {
    const changed = takeOver(item, now);
    // The version of housing also counts how it is worked out.
    value?.refresh();
    const names = [...changed.map((field) => t(`paySettings.items.form.field.${field}`)), ...((now.stopped_at === null) !== (item?.stopped_at === null) ? [t('paySettings.items.col.state')] : [])];
    trouble.setNotice(names.length > 0 ? t('paySettings.items.save.stale', { names: names.join(t('paySettings.items.form.and')) }) : t('paySettings.items.refused.stale'));
  }

  /** A try without an answer did add it: from here on the form changes that item, and what is typed stays. */
  function goOnWith(added: PayItem) {
    const now = valuesOf(added);
    const other = (Object.keys(now) as Array<keyof Values>).filter((field) => now[field] !== (field === 'name_ar' || field === 'name_en' ? cleanName(values[field]) : values[field].trim()));
    setItem(added);
    trouble.setNotice(t('paySettings.items.form.differsForm', { name: nameOf(added), fields: other.map((field) => t(`paySettings.items.form.field.${field}`)).join(t('paySettings.items.form.and')) }));
  }

  async function submit() {
    const found = check();
    setErrors(found);
    setTaken(false);
    setRemoved(null);
    trouble.clear();
    const valueHolds = value?.check() ?? true;
    if (Object.keys(found).length > 0 || !valueHolds) return true;
    const name_ar = cleanName(values.name_ar);
    const name_en = cleanName(values.name_en);
    const description = values.description.trim();
    const note = values.basis ? values.note.trim() : '';
    let outcome: ItemOutcome | null = null;
    let renamed = false;
    if (!item) {
      const input: PayItemInput = {
        kind,
        name_ar,
        ...(name_en ? { name_en } : {}),
        ...(description ? { description } : {}),
        ...(withBasis && values.basis ? { legal_basis: values.basis, ...(note ? { legal_basis_note: note } : {}) } : {}),
      };
      setSaving(true);
      outcome = await addItem(client, input, known, doubt, read);
      setDoubt(doubt || outcome.kind === 'notSaved' || outcome.kind === 'unknown');
    } else {
      // Only what changed is sent.
      const names = named ? { ...(name_ar !== item.name_ar ? { name_ar } : {}), ...(name_en !== (item.name_en ?? '') ? { name_en } : {}) } : {};
      renamed = Object.keys(names).length > 0;
      const body = {
        ...names,
        ...(description !== (item.description ?? '') ? { description } : {}),
        ...(withBasis && values.basis && values.basis !== item.legal_basis ? { legal_basis: values.basis } : {}),
        ...(withBasis && values.basis && note !== (item.legal_basis_note ?? '') ? { legal_basis_note: note } : {}),
      };
      setSaving(true);
      if (Object.keys(body).length > 0) outcome = await changeItem(client, item, body, read);
    }
    const now = outcome === null ? item : outcome.kind === 'saved' ? outcome.item : null;
    if (now) return await saveValue(now, outcome !== null, renamed);
    setSaving(false);
    if (outcome === null || outcome.kind === 'saved') return false;
    if (outcome.kind === 'gone') lost(item, outcome.joined);
    else if (outcome.kind === 'stale') rebase(outcome.item);
    else if (outcome.kind === 'differs') goOnWith(outcome.item);
    else if (outcome.kind !== 'refused') trouble.lost(outcome.kind);
    else if (atFields(outcome.failure)) return true;
    else trouble.setFailure(outcome.failure);
    return false;
  }

  /** Somebody deleted it. One this form added only now is added again with the next save: what is typed stays. */
  function lost(gone: PayItem | null, joined: boolean) {
    if (!before || !added || !gone) return onGone(joined);
    setItem(null);
    setBefore(null);
    setDoubt(false);
    value?.startAnew();
    trouble.setNotice(`${t(joined ? 'paySettings.items.done.joined' : 'paySettings.items.done.gone', { name: nameOf(gone) })} ${t('paySettings.items.form.addAgain')}`);
    void read();
  }

  /** The second step, for an item that is saved. What of the two was saved is said, and the form goes on from there. */
  async function saveValue(now: PayItem, first: boolean, renamed: boolean): Promise<boolean> {
    const outcome = value ? await value.save(now, (id) => groupName?.(id)) : null;
    const fresh = outcome?.reread ? (await read())?.find(({ code }) => code === now.code) : undefined;
    if (outcome?.kind !== 'missing') setSaving(false);
    const recalculate = renamed || before?.recalculate === true;
    // How an addition is paid is for what is entered from now on: no run has to be calculated again for it.
    const counts = kind === 'ALLOWANCE';
    const texts = counts ? 'paySettings.items.value' : 'paySettings.items.pay';
    if (!outcome || outcome.kind === 'saved') {
      const changed = outcome?.changed === true;
      if (first || changed || before) onSaved(fresh ?? outcome?.item ?? now, recalculate || (counts && changed));
      else onClose();
      return false;
    }
    if (outcome.kind === 'missing') {
      const list = await read();
      setSaving(false);
      const found = list?.find(({ code }) => code === now.code);
      if (list && (!found || found.joined_into)) {
        lost(now, Boolean(found));
        return false;
      }
    }
    if (first || outcome.changed) {
      // Housing has one version with its setting, which a part of this may have raised.
      // Without the list nobody knows his description: with the old version a change of it is refused, and then shows it.
      if (fresh) takeOver(now, fresh);
      else setItem(outcome.reread ? { ...outcome.after, version: now.version } : outcome.after);
      setBefore({ recalculate: recalculate || (counts && outcome.changed), value: outcome.changed || before?.value === true });
      if (!item) setAdded(true);
      void read();
    }
    const part = first ? `${t(isHousing(now) ? 'paySettings.items.value.descriptionSaved' : item ? 'paySettings.items.value.namesSaved' : 'paySettings.items.value.itemAdded', { name: nameOf(now) })} ` : '';
    if (outcome.kind === 'refused' || outcome.kind === 'missing') {
      trouble.setFailure(outcome.failure);
      if (part) trouble.setNotice(part.trim());
    } else if (outcome.kind !== 'atField') trouble.setNotice(`${part}${t(`${texts}.${outcome.kind}`)}`);
    else if (part) trouble.setNotice(`${part}${t('paySettings.items.value.formulaRefused')}`);
    return outcome.kind === 'atField';
  }

  const unsaved = (Object.keys(values) as Array<keyof Values>).some((field) => values[field] !== valuesOf(item)[field]) || value?.unsaved === true;
  const twin = taken ? sameNamed(values.name_ar) : undefined;
  const joinTo = twin && !twin.stopped_at && item?.source === 'COMPANY' && kind !== 'ALLOWANCE' && onJoin ? twin : undefined;
  const taking =
    removed && onRestore ? (
      <InlineMessage role="status">
        <p>{t('paySettings.items.removed.taken')}</p>
        <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={() => onRestore(removed)}>
          {t('paySettings.items.removed.restoreNamed', { name: cleanName(values.name_ar) })}
        </Button>
      </InlineMessage>
    ) : joinTo && item ? (
      <InlineMessage role="status">
        <p>{t('names.takenHelp')}</p>
        <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={() => onJoin?.(item, joinTo.code)}>
          {t('names.takenJoin', { name: nameOf(joinTo) })}
        </Button>
      </InlineMessage>
    ) : twin?.stopped_at ? (
      <InlineMessage role="status">{t(twin.joined_into ? 'paySettings.items.form.takenJoined' : 'paySettings.items.form.takenOff')}</InlineMessage>
    ) : null;
  const double = kind !== 'DEDUCTION' ? null : named ? takenAlready(values.name_ar, values.name_en) : takenLine(item.also_taken_by_system);
  const error = (field: keyof Values) => (errors[field] ? t(errors[field]) : undefined);

  const arabicName = (
    <Field label={t('paySettings.items.form.nameAr')} required={named} error={error('name_ar')}>
      {(control) => <Input {...control} lang="ar" dir="rtl" placeholder={named ? t(`paySettings.items.form.exampleAr.${kind}`) : undefined} disabled={!named} value={values.name_ar} onChange={({ target }) => change({ name_ar: target.value })} />}
    </Field>
  );
  const englishName = (
    <Field label={t('paySettings.items.form.nameEn')} required={englishNeeded} error={error('name_en')}>
      {(control) => <Input {...control} lang="en" dir="ltr" placeholder={named ? t(`paySettings.items.form.exampleEn.${kind}`) : undefined} disabled={!named} value={values.name_en} onChange={({ target }) => change({ name_en: target.value })} />}
    </Field>
  );

  const ready = item ? aboutItem.ready(item) : null;
  const description = (
    <Field label={t('paySettings.items.form.field.description')} hint={ready ? t('paySettings.items.form.descriptionReady', { text: ready }) : undefined} error={error('description')}>
      {(control) => <textarea {...control} rows={3} dir="auto" className={cn(controlClasses, 'h-auto py-2')} value={values.description} onChange={({ target }) => change({ description: target.value })} />}
    </Field>
  );

  return {
    values,
    change,
    error,
    saving,
    trouble,
    submit,
    hasErrors: Object.keys(errors).length > 0 || value?.isBad === true,
    /** Something is typed or chosen here that is not saved. */
    unsaved,
    /** Left now, only a part of it is saved, or nobody knows: that is said where the reader goes. */
    sayHalf: () => {
      const unknown = value?.unknown === true;
      if (!item || (!before && !unknown)) return;
      onHalf?.(item, { recalculate: (unknown && kind === 'ALLOWANCE') || before?.recalculate === true, saved: !before ? 'none' : added && !before.value ? 'added' : 'part', unknown });
    },
    /** The company gave the name, and may change it. */
    named,
    withBasis,
    basisNeeded,
    fields: { arabicName, englishName, description, /** The calculation takes this already. */ twice: double ? <InlineMessage tone="warning" role="status">{t(`names.twice.${double}`)}</InlineMessage> : null, /** What can be done about a name that is taken. */ taking },
  };
}
