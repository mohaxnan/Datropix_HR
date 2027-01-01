import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { BasisFields, type BasisValues, MAX_BASIS_NOTE } from '../../NameBasis';
import { isolated } from '../../formula/formulaModel';
import { MAX_ENTRY_NAME, nameProblem } from '../../entryName';
import { PAYROLL_PATHS } from '../../paths';
import type { PayItem, PayItemInput, PayItemKind } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { ItemValueFields, useSettableGroups } from './ItemValueFields';
import { type ItemOutcome, type ReadItems, addItem, changeItem, cleanName, removeItem } from './itemChanges';
import { useItemName } from './itemName';
import { type ItemValue, useItemValue } from './itemValue';

// The questions and forms of a pay item (T-0280 S2): add, edit, on / off, delete.

/** Contract `PayItemInput`: the longest name of an allowance, and the longest description. */
const MAX_ALLOWANCE_NAME = 100;
const MAX_DESCRIPTION = 500;

/** What the server refuses for the item as a whole, each in its own words. */
const REFUSED: Record<string, string> = {
  IN_OPEN_RUN: 'paySettings.items.refused.inOpenRun',
  ITEM_USED: 'paySettings.items.refused.used',
  READY_ITEM: 'paySettings.items.refused.ready',
  CONTRACT_ITEM: 'paySettings.items.refused.contract',
  STALE_VERSION: 'paySettings.items.refused.stale',
};
/** The items whose formula names this one, by the refusal IN_FORMULA. */
const inFormulaOf = (failure: ApiFailure | null) =>
  failure?.details.some(({ code }) => code === 'IN_FORMULA') ? [...new Set(failure.details.flatMap(({ field }) => (field.startsWith('formula_of:') ? [field.slice('formula_of:'.length)] : [])))] : null;
const refusedKey = (failure: ApiFailure | null) => failure?.details.map(({ code }) => REFUSED[code]).find(Boolean) ?? null;

interface DialogProps {
  item: PayItem;
  read: ReadItems;
  onClose: () => void;
  onSaved: (item: PayItem) => void;
  /** The item is not there any more, or joined into another one. */
  onGone: (joined: boolean) => void;
  /** The items on the screen, to name those a refusal is about. */
  items: readonly PayItem[];
}

function Alert({ children, tone = 'warning' }: { children: ReactNode; tone?: 'warning' | 'danger' }) {
  return (
    <InlineMessage tone={tone} role="alert">
      {children}
    </InlineMessage>
  );
}

/** What is not one of the two good ends of a change: said in the open dialog. */
function useTrouble(items: readonly PayItem[]) {
  const { t } = usePayrollTranslation();
  const nameOf = useItemName();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const users = inFormulaOf(failure);
  const named = items.filter(({ code }) => users?.includes(code)).map((item) => `«${isolated(nameOf(item))}»`);
  const refusal = refusedKey(failure);
  const own = users
    ? named.length > 0
      ? t('paySettings.items.refused.inFormula', { names: named.join(t('paySettings.items.form.and')) })
      : t('paySettings.items.refused.inSomeFormula')
    : refusal
      ? t(refusal)
      : null;
  return {
    /** For the dialog: a refusal that has no sentence of its own here. */
    failure: own ? null : failure,
    message: (
      <>
        {notice ? <Alert>{notice}</Alert> : null}
        {own ? <Alert tone="danger">{own}</Alert> : null}
      </>
    ),
    clear() {
      setFailure(null);
      setNotice(null);
    },
    setFailure,
    setNotice,
    /** No answer came. `twice`: trying again is safe, the server knows the item. */
    lost: (outcome: 'notSaved' | 'unknown') => setNotice(t(`paySettings.items.lost.${outcome}`)),
  };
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

interface FormProps extends Omit<DialogProps, 'item' | 'onSaved'> {
  kind: PayItemKind;
  item: PayItem | null;
  /** Another item of the company with this name. */
  sameNamed: (typed: string) => PayItem | undefined;
  /** Leads to joining this item into the other one; absent when they cannot be joined. */
  onJoin?: (item: PayItem, into: string) => void;
  /** `recalculate`: what was calculated before is not right any more. */
  onSaved: (item: PayItem, recalculate: boolean) => void;
}

/** The form of a new item (`item` = null) and of one that is there. It asks for what the server keeps, and nothing else. */
export function ItemFormDialog({ item: opened, ...props }: FormProps) {
  /** The state the change starts from: read again when somebody else was faster. */
  const [item, setItem] = useState(opened);
  return props.kind === 'ALLOWANCE' ? <AllowanceForm {...props} item={item} setItem={setItem} /> : <ItemForm {...props} item={item} setItem={setItem} />;
}

type OpenForm = FormProps & { setItem: (item: PayItem) => void };

/** Of an allowance it is also said how it is worked out (T-0280 S3). */
function AllowanceForm(props: OpenForm) {
  const value = useItemValue(props.item, props.items);
  const groups = useSettableGroups();
  return <ItemForm {...props} value={value} fields={(saving) => <ItemValueFields item={props.item} value={value} groups={groups} disabled={saving} />} groupName={groups.nameOf} />;
}

function ItemForm({
  kind,
  item,
  setItem,
  items,
  value,
  fields,
  groupName,
  read,
  sameNamed,
  onJoin,
  onClose,
  onSaved,
  onGone,
}: OpenForm & {
  value?: ItemValue;
  fields?: (saving: boolean) => ReactNode;
  groupName?: (id: string) => string | undefined;
}) {

  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [known] = useState(() => new Set(items.map(({ code }) => code)));
  const [values, setValues] = useState(() => valuesOf(item));
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const [doubt, setDoubt] = useState(false);
  const [taken, setTaken] = useState(false);
  /** An earlier try of this form saved a part: whether a run has to be calculated again for it. */
  const [before, setBefore] = useState<{ recalculate: boolean } | null>(null);
  const trouble = useTrouble(items);

  const most = kind === 'ALLOWANCE' ? MAX_ALLOWANCE_NAME : MAX_ENTRY_NAME;
  // A ready item keeps its name, also one the company changed before that was so.
  const named = !item || item.source === 'COMPANY';
  const withBasis = kind === 'DEDUCTION' && named;
  /** A new allowance is named in both languages, and one that has both keeps both. */
  const englishNeeded = named && kind === 'ALLOWANCE' && (!item || item.name_en !== null);
  /** A new deduction needs a basis, and one that has a basis keeps one. */
  const basisNeeded = withBasis && (!item || item.legal_basis !== null);

  function change(next: Partial<Values>) {
    setValues((before) => ({ ...before, ...next }));
    setErrors((before) => Object.fromEntries(Object.entries(before).filter(([field]) => !(field in next))));
    if ('name_ar' in next) setTaken(false);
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
      } else if (field === 'name_ar' && code === 'LISTED_NAME') found.name_ar = 'names.listedName';
      else if (field === 'name_ar' || field === 'name_en') {
        const key = { REQUIRED: 'form.required', TOO_LONG: most === MAX_ENTRY_NAME ? 'entries.error.nameLong' : 'form.tooLong', INVALID_VALUE: 'entries.error.nameSymbols', RESERVED_NAME: 'entries.error.nameReserved' }[code];
        if (key) found[field] = key;
      } else if (field === 'description' && code === 'TOO_LONG') found.description = 'paySettings.items.form.descriptionLong';
      else if (field === 'legal_basis' && code === 'REQUIRED') found.basis = 'paySettings.items.form.basisMissing';
      else if (field === 'legal_basis_note' && code === 'TOO_LONG') found.note = 'basis.noteLong';
    }
    if (Object.keys(found).length === 0) return false;
    setErrors(found);
    setTaken(nameTaken);
    return true;
  }

  /** Somebody else was faster: his values are shown, and what was typed in the others stays. */
  function rebase(now: PayItem) {
    const [before, after] = [valuesOf(item), valuesOf(now)];
    const changed = (Object.keys(after) as Array<keyof Values>).filter((field) => after[field] !== before[field]);
    setValues((typed) => ({ ...typed, ...Object.fromEntries(changed.map((field) => [field, after[field]])) }));
    setItem(now);
    const names = [...changed.map((field) => t(`paySettings.items.form.field.${field}`)), ...((now.stopped_at === null) !== (item?.stopped_at === null) ? [t('paySettings.items.col.state')] : [])];
    trouble.setNotice(names.length > 0 ? t('paySettings.items.save.stale', { names: names.join(t('paySettings.items.form.and')) }) : t('paySettings.items.refused.stale'));
  }

  /** A try without an answer did add it: from here on the form changes that item, and what is typed stays. */
  function goOnWith(added: PayItem) {
    const now = valuesOf(added);
    const other = (Object.keys(now) as Array<keyof Values>).filter((field) => now[field] !== (field === 'name_ar' || field === 'name_en' ? cleanName(values[field]) : values[field].trim()));
    setItem(added);
    trouble.setNotice(t('paySettings.items.form.differs', { name: nameOf(added), fields: other.map((field) => t(`paySettings.items.form.field.${field}`)).join(t('paySettings.items.form.and')) }));
  }

  async function submit() {
    const found = check();
    setErrors(found);
    setTaken(false);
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
    if (outcome.kind === 'gone') onGone(outcome.joined);
    else if (outcome.kind === 'stale') rebase(outcome.item);
    else if (outcome.kind === 'differs') goOnWith(outcome.item);
    else if (outcome.kind !== 'refused') trouble.lost(outcome.kind);
    else if (atFields(outcome.failure)) return true;
    else trouble.setFailure(outcome.failure);
    return false;
  }

  /** The second step, for an item that is saved. What of the two was saved is said, and the form goes on from there. */
  async function saveValue(now: PayItem, first: boolean, renamed: boolean): Promise<boolean> {
    const outcome = value ? await value.save(now, (id) => groupName?.(id)) : null;
    setSaving(false);
    const recalculate = renamed || before?.recalculate === true;
    if (!outcome || outcome.kind === 'saved') {
      const changed = outcome?.changed === true;
      if (first || changed || before) onSaved(outcome?.item ?? now, recalculate || changed);
      else onClose();
      return false;
    }
    if (first) {
      setItem(now);
      setBefore({ recalculate });
      void read();
    }
    const part = first ? `${t(item ? 'paySettings.items.value.namesSaved' : 'paySettings.items.value.itemAdded', { name: nameOf(now) })} ` : '';
    if (outcome.kind === 'refused') {
      trouble.setFailure(outcome.failure);
      if (part) trouble.setNotice(part.trim());
    } else if (outcome.kind !== 'atField') trouble.setNotice(`${part}${t(`paySettings.items.value.${outcome.kind}`)}`);
    else if (part) trouble.setNotice(`${part}${t('paySettings.items.value.formulaRefused')}`);
    return outcome.kind === 'atField';
  }

  const twin = taken ? sameNamed(values.name_ar) : undefined;
  const joinTo = twin && !twin.stopped_at && item?.source === 'COMPANY' && kind !== 'ALLOWANCE' && onJoin ? twin : undefined;
  const error = (field: keyof Values) => (errors[field] ? t(errors[field]) : undefined);

  const arabicName = (
    <Field label={t('paySettings.items.form.field.name_ar')} required={named} hint={named && kind === 'ALLOWANCE' ? t('paySettings.items.form.exampleAr') : undefined} error={error('name_ar')}>
      {(control) => <Input {...control} lang="ar" dir="rtl" disabled={!named} value={values.name_ar} onChange={({ target }) => change({ name_ar: target.value })} />}
    </Field>
  );
  const englishName = (
    <Field label={t(kind === 'ALLOWANCE' ? 'paySettings.items.form.field.name_en' : 'names.nameEnLabel')} required={englishNeeded} hint={named ? t(kind === 'ALLOWANCE' ? 'paySettings.items.form.exampleEn' : 'entries.nameEnHint') : undefined} error={error('name_en')}>
      {(control) => <Input {...control} lang="en" dir="ltr" disabled={!named} value={values.name_en} onChange={({ target }) => change({ name_en: target.value })} />}
    </Field>
  );

  return (
    <FormDialog
      title={item ? t('paySettings.items.form.edit', { name: nameOf(item) }) : t(`paySettings.items.form.add.${kind}`)}
      saving={saving}
      failure={trouble.failure}
      hasErrors={Object.keys(errors).length > 0 || value?.isBad === true}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`paySettings.items.form.${kind === 'ALLOWANCE' ? (item ? 'saveAllowance' : 'sendAllowance') : item ? 'save' : 'addAction'}`)}
      stickyActions
      wide={kind === 'ALLOWANCE'}
    >
      {trouble.message}
      {kind === 'ALLOWANCE' ? <h3 className="text-base font-semibold">{t('paySettings.items.form.details')}</h3> : null}
      {named || kind === 'ALLOWANCE' ? (
        <>
          {kind === 'ALLOWANCE' ? (
            <div className="grid items-start gap-4 sm:grid-cols-2">
              {englishName}
              {arabicName}
            </div>
          ) : (
            arabicName
          )}
          {joinTo && item ? (
            <InlineMessage role="status">
              <p>{t('names.takenHelp')}</p>
              <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={() => onJoin?.(item, joinTo.code)}>
                {t('names.takenJoin', { name: nameOf(joinTo) })}
              </Button>
            </InlineMessage>
          ) : twin?.stopped_at ? (
            <InlineMessage role="status">{t(twin.joined_into ? 'paySettings.items.form.takenJoined' : 'paySettings.items.form.takenOff')}</InlineMessage>
          ) : null}
          {kind === 'ALLOWANCE' ? null : englishName}
        </>
      ) : (
        <p className="text-sm text-muted-foreground">{t('paySettings.items.form.readyName')}</p>
      )}
      {!named && kind === 'ALLOWANCE' ? <p className="-mt-2 text-sm text-muted-foreground">{t('paySettings.items.form.readyName')}</p> : null}
      <Field label={t('paySettings.items.form.description')} error={error('description')}>
        {(control) => <textarea {...control} rows={3} dir="auto" className={cn(controlClasses, 'h-auto py-2')} value={values.description} onChange={({ target }) => change({ description: target.value })} />}
      </Field>
      {withBasis ? <BasisFields required={basisNeeded} values={values} basisError={error('basis')} error={error('note')} onChange={({ basis, note }) => change({ basis, note })} /> : null}
      {item && named ? <p className="text-sm text-muted-foreground">{t('paySettings.items.form.renameEffect')}</p> : null}
      {fields?.(saving)}
      {!item ? <p className="text-sm text-muted-foreground">{t(`paySettings.items.form.next.${kind}`)}</p> : null}
    </FormDialog>
  );
}

/** Off or on, asked first: what the server does then, or which runs stand in the way. */
export function ItemSwitchDialog({ item: opened, items, stop, read, onClose, onSaved, onGone }: DialogProps & { stop: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const nameOf = useItemName();
  const [item, setItem] = useState(opened);
  const [saving, setSaving] = useState(false);
  /** The months a refusal named, when the list could not be read after it. */
  const [months, setMonths] = useState<readonly string[]>([]);
  const trouble = useTrouble(items);
  const allowance = item.kind === 'ALLOWANCE';
  const blocked = stop && (item.open_runs.length > 0 || months.length > 0);
  const name = nameOf(item);

  async function look() {
    const now = await read();
    const found = now?.find(({ code }) => code === item.code);
    if (now && (!found || found.joined_into)) onGone(Boolean(found));
    else if (found) {
      setMonths([]);
      setItem(found);
      if (found.open_runs.length === 0) trouble.setNotice(t('paySettings.items.switch.free'));
    }
    return now !== null;
  }

  async function submit() {
    trouble.clear();
    setSaving(true);
    if (blocked) {
      if (!(await look())) trouble.setNotice(t('paySettings.items.lost.noList'));
      setSaving(false);
      return false;
    }
    const outcome = await changeItem(client, item, { stopped: stop }, read);
    if (outcome.kind === 'refused' && outcome.failure.details.some(({ code }) => code === 'IN_OPEN_RUN')) {
      const named = [...new Set(outcome.failure.details.filter(({ field }) => field.startsWith('open_run:')).map(({ code }) => code))];
      setMonths(named);
      const seen = await look();
      setSaving(false);
      if (!seen && named.length === 0) trouble.setFailure(outcome.failure);
      return false;
    }
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(outcome.item);
    else if (outcome.kind === 'gone') onGone(outcome.joined);
    else if (outcome.kind === 'stale') {
      setItem(outcome.item);
      trouble.setNotice(t('paySettings.items.refused.stale'));
    } else if (outcome.kind === 'refused') trouble.setFailure(outcome.failure);
    else if (outcome.kind !== 'differs') trouble.lost(outcome.kind);
    return false;
  }

  const effects = !stop
    ? [t(allowance ? 'paySettings.items.switch.onAllowance' : 'paySettings.items.switch.onName'), t('paySettings.items.switch.onKeeps')]
    : allowance
      ? [
          t('paySettings.items.switch.offAllowance'),
          item.employee_count ? t('paySettings.items.switch.keepsAllowance', { n: item.employee_count }) : t('paySettings.items.switch.nobody'),
          t('paySettings.items.switch.again'),
        ]
      : [t('paySettings.items.switch.offName'), ...(item.use_count > 0 ? [t('paySettings.items.switch.keepsName', { n: item.use_count })] : []), t('paySettings.items.switch.again')];

  return (
    <FormDialog
      title={t(stop ? 'paySettings.items.turn.off' : 'paySettings.items.turn.on', { name })}
      saving={saving}
      savingLabel={blocked ? t('paySettings.items.switch.checking') : undefined}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(blocked ? 'paySettings.items.switch.checkAgain' : stop ? 'paySettings.items.turn.offAction' : 'paySettings.items.turn.onAction')}
    >
      {blocked ? (
        <Alert>
          <p>{t('paySettings.items.refused.inOpenRun')}</p>
          <ul className="my-1.5 flex list-disc flex-col gap-1 ps-5">
            {item.open_runs.length > 0
              ? item.open_runs.map((run) => (
                  <li key={run.run_id}>
                    <Link href={PAYROLL_PATHS.run(run.run_id)} className="underline underline-offset-4 hover:no-underline">
                      {monthLabel(run.month)}
                    </Link>{' '}
                    {t('paySettings.items.switch.people', { n: run.employee_count })}
                  </li>
                ))
              : months.map((month) => <li key={month}>{monthLabel(month)}</li>)}
          </ul>
          <p>{t(allowance ? 'paySettings.items.switch.freeAllowance' : 'paySettings.items.switch.freeName')}</p>
        </Alert>
      ) : null}
      <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
        {effects.map((effect) => (
          <li key={effect}>{effect}</li>
        ))}
      </ul>
      {trouble.message}
    </FormDialog>
  );
}

/** The question before an item goes for good. */
export function ItemDeleteDialog({ item: opened, items, read, onClose, onSaved, onGone }: DialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [item, setItem] = useState(opened);
  const [saving, setSaving] = useState(false);
  const trouble = useTrouble(items);
  const used = item.use_count > 0;

  async function submit() {
    trouble.clear();
    setSaving(true);
    const outcome = await removeItem(client, item, read);
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(item);
    else if (outcome.kind === 'gone') onGone(outcome.joined);
    else if (outcome.kind === 'stale') {
      setItem(outcome.item);
      if (outcome.item.use_count === 0) trouble.setNotice(t('paySettings.items.refused.stale'));
    } else if (outcome.kind === 'refused') {
      trouble.setFailure(outcome.failure);
      void read();
    } else if (outcome.kind !== 'differs') trouble.lost(outcome.kind);
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.items.delete.title', { name: nameOf(item) })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('paySettings.items.delete.action')}
      submitVariant="destructive"
      hideSubmit={used}
    >
      {used ? <Alert>{t('paySettings.items.refused.used')}</Alert> : <p className="text-sm">{t(item.kind === 'ALLOWANCE' ? 'paySettings.items.delete.aboutAllowance' : 'paySettings.items.delete.aboutName')}</p>}
      {trouble.message}
    </FormDialog>
  );
}
