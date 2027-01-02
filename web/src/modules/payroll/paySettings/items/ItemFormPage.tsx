import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, DeniedState, LoadingSpinner } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { SaveFailureMessage } from '@/components/states/ApiFailureState';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { BasisFields } from '../../NameBasis';
import type { PayItem, PayItemKind } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard, SettingsHead } from '../SettingsHead';
import { useSettingsGroup } from '../settingsGroup';
import { ItemPaymentFields } from './ItemPaymentFields';
import { ItemValueFields, useSettableGroups } from './ItemValueFields';
import type { ItemTasks } from './ItemsCard';
import { LeaveQuestion } from './LeaveQuestion';
import { NEW_ITEM, itemsHref } from './itemPaths';
import { useItemName } from './itemName';
import { type ItemValue, isDescribed, isHousing, useItemValue } from './itemValue';
import { RemovedItems, useRestore } from './RemovedItems';
import { useItemForm } from './useItemForm';

export const FORM_ID = 'pay-item-form';

/** Is the form of an item of this kind still the address? */
export function isFormAddress(kind: PayItemKind) {
  const list = new URL(itemsHref(kind), window.location.origin);
  const now = new URLSearchParams(window.location.search);
  const named = now.get('tab');
  // As the page reads it: an address without a tab opens the allowances.
  const tab = named === 'additions' || named === 'deductions' ? named : 'allowances';
  return window.location.pathname === list.pathname && tab === list.searchParams.get('tab') && now.has('item');
}

interface Props {
  kind: PayItemKind;
  tasks: ItemTasks;
  /** The open form is now that of this item; null: of a new one again. */
  onCode: (code: string | null) => void;
}

/** The page of a new item (`asked` = `new`) and of one that is there, by its code. */
export function ItemFormPage({ asked, ...props }: Props & { asked: string }) {
  const { t } = usePayrollTranslation();
  const { kind, tasks } = props;
  const { state, reload, items, mayChange } = tasks;
  /** Kept from the first answer on: the list is read again while the form is open, and what is typed must not go with it. */
  const [opened, setOpened] = useState<PayItem | null>();
  if (opened === undefined && mayChange) {
    const found = asked === NEW_ITEM ? null : items.find((item) => item.code === asked && !item.joined_into && (item.source !== 'CONTRACT' || isDescribed(item)));
    if (found !== undefined) setOpened(found);
  }
  if (opened !== undefined) return kind === 'ALLOWANCE' && !isOtherOfContract(opened) ? <AllowanceForm opened={opened} {...props} /> : kind === 'ADDITION' ? <AdditionForm opened={opened} {...props} /> : <EnteredForm opened={opened} {...props} />;
  return (
    <>
      <FormHead kind={kind} title={t(asked === NEW_ITEM ? `paySettings.items.form.add.${kind}` : `paySettings.items.form.editOne.${kind}`)} />
      <BackLink kind={kind} />
      {state.status === 'loading' ? (
        <LoadingSpinner />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : mayChange ? (
        <InlineMessage tone="warning">{t(`paySettings.items.form.notHere.${kind}`)}</InlineMessage>
      ) : (
        <DeniedState />
      )}
    </>
  );
}

export function FormHead({ kind, ...props }: { kind: PayItemKind; title: string; actions?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { keep } = useSettingsGroup();
  return <SettingsHead {...props} above={{ title: t('paySettings.menu.components'), href: keep(itemsHref(kind)) }} pinned />;
}

export function BackLink({ kind }: { kind: PayItemKind }) {
  const { t } = usePayrollTranslation();
  const { keep } = useSettingsGroup();
  return (
    <Link href={keep(itemsHref(kind))} className="mb-4 inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
      {t(`paySettings.items.form.back.${kind}`)}
    </Link>
  );
}

/** Of what the contract adds up as "other" only the description is changed here. */
const isOtherOfContract = (item: PayItem | null) => item !== null && isDescribed(item) && !isHousing(item);

type FormOf = Props & { opened: PayItem | null };

/** How an allowance is worked out is chosen with it. */
function AllowanceForm(props: FormOf) {
  const [item, setItem] = useState(props.opened);
  const value = useItemValue(item, props.tasks.items);
  return <ItemForm {...props} item={item} setItem={setItem} value={value} />;
}

/** An addition is an amount written in the run: how it is paid is chosen with it. */
function AdditionForm(props: FormOf) {
  const [item, setItem] = useState(props.opened);
  const value = useItemValue(item, props.tasks.items, 'ADDITION');
  return <ItemForm {...props} item={item} setItem={setItem} value={value} />;
}

/** Of a deduction, an amount written in the run, and of the other allowances of the contract there is nothing else to read. */
function EnteredForm(props: FormOf) {
  const [item, setItem] = useState(props.opened);
  return <ItemForm {...props} item={item} setItem={setItem} />;
}

function ItemForm({ kind, opened, tasks, onCode, item, setItem, value }: FormOf & { /** The state the change starts from: read again when somebody else was faster. */ item: PayItem | null; setItem: (item: PayItem | null) => void; value?: ItemValue }) {
  const { t } = usePayrollTranslation();
  const nameOf = useItemName();
  const groups = useSettableGroups();
  const home = useSettingsGroup().keep(itemsHref(kind));
  const formRef = useRef<HTMLFormElement>(null);
  const { onClose, onSaved, onGone, onJoin, ...props } = tasks.formOf(opened);
  /** The list opens a moment after the end; a second press in between is not another save. */
  const ended = useRef(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  /** What ends the form also opens the list again; the question about unsaved text is not for that. */
  const ending =
    <Args extends unknown[]>(end: (...args: Args) => void) =>
    (...args: Args) => {
      ended.current = true;
      end(...args);
      // He may have got away all the same: then he is not fetched back. A page that is still loading hides this one and keeps it mounted.
      if (mounted.current && isFormAddress(kind)) guard.goTo(home);
    };
  /** Put back from the list of the removed ones while something is typed: the form stays. */
  const [put, setPut] = useState<string | null>(null);
  const back = useRestore(props.read, (restored) => {
    const typed = form.unsaved && form.values.name_ar.trim() !== restored.name_ar;
    if (typed) setPut(nameOf(restored));
    else ending(tasks.onRestored)(restored);
  });
  const removed = opened || item ? [] : tasks.removed;
  const onRestore = (code: string) => {
    setPut(null);
    void back.restore({ kind, code });
  };
  const form = useItemForm({ ...props, onRestore, item, setItem, value, groupName: groups.nameOf, onClose: ending(onClose), onSaved: ending(onSaved), onGone: ending(onGone), onJoin: onJoin && ending(onJoin) });
  const guard = useLeaveGuard(form.unsaved || form.saving, home);
  const { trouble, fields, saving, named } = form;

  // After half a save the address is that of the item: opened again, it is not added twice.
  const code = item?.code ?? null;
  const shownCode = useRef(code);
  useEffect(() => {
    if (code !== shownCode.current) onCode(code);
    shownCode.current = code;
  }, [code, onCode]);

  // Opened from the list, whose button is gone now.
  useEffect(() => {
    formRef.current?.focus({ preventScroll: true });
    document.documentElement.scrollTop = 0;
  }, []);

  function leaveBy(say: () => void) {
    say();
    guard.goTo(home);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving || ended.current) return;
    const invalid = await form.submit();
    const from = document.activeElement;
    // The errors render first. Someone already in another field by then stays there.
    requestAnimationFrame(() => {
      const box = formRef.current;
      if (!box) return;
      if (!invalid) box.querySelector('[role="alert"]')?.scrollIntoView?.({ block: 'center' });
      else if (document.activeElement === from || !box.contains(document.activeElement)) box.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    });
  }

  return (
    <>
      <FormHead
        kind={kind}
        title={item ? t('paySettings.items.form.editNamed', { name: nameOf(item) }) : t(`paySettings.items.form.add.${kind}`)}
        actions={
          <>
            <Button type="submit" form={FORM_ID} disabled={saving} className="max-md:h-11">
              {saving ? t('paySettings.items.form.saving') : t(item ? 'paySettings.items.form.saveChanges' : 'paySettings.items.form.send')}
            </Button>
            <Button type="button" variant="outline" disabled={saving} className="max-md:h-11" onClick={() => leaveBy(form.sayHalf)}>
              {t('paySettings.items.form.cancel')}
            </Button>
          </>
        }
      />
      <LeaveQuestion guard={guard} text={t(`paySettings.items.form.leave.${kind}`)} onLeave={form.sayHalf} wait={saving ? t(`paySettings.items.form.stillSaving.${kind}`) : undefined} />
      <BackLink kind={kind} />
      <form
        ref={formRef}
        id={FORM_ID}
        noValidate
        tabIndex={-1}
        aria-label={item ? t('paySettings.items.form.editNamed', { name: nameOf(item) }) : t(`paySettings.items.form.add.${kind}`)}
        onSubmit={(event) => void submit(event)}
        className="mx-auto flex max-w-175 flex-col gap-6 outline-none max-md:pb-20"
      >
        {form.hasErrors ? (
          <InlineMessage tone="danger" role="alert">
            {t('paySettings.items.form.summary')}
          </InlineMessage>
        ) : trouble.failure ? (
          <SaveFailureMessage failure={trouble.failure} />
        ) : null}
        {trouble.message}
        {back.trouble.failure ? <SaveFailureMessage failure={back.trouble.failure} /> : null}
        {back.trouble.message}
        <div role="status" className="empty:hidden">
          {put ? <InlineMessage tone="success">{t('paySettings.items.removed.done', { name: put })}</InlineMessage> : null}
        </div>
        <SettingsCard id="item-details" title={t(`paySettings.items.form.details.${kind}`)}>
          <div className="grid items-start gap-4 sm:grid-cols-2">
            {fields.englishName}
            {fields.arabicName}
          </div>
          {fields.taking}
          {fields.twice}
          {named ? null : <p className="text-sm text-muted-foreground">{t(item?.source === 'CONTRACT' ? 'paySettings.items.form.contractName' : 'paySettings.items.form.readyName')}</p>}
          {fields.description}
          {/* The law on deductions, where one is made. */}
          {kind === 'DEDUCTION' ? <InlineMessage tone="warning">{t('names.basis')}</InlineMessage> : null}
          {form.withBasis ? (
            <BasisFields required={form.basisNeeded} values={form.values} basisError={form.error('basis')} error={form.error('note')} onChange={({ basis, note }) => form.change({ basis, note })} />
          ) : null}
          {item && named ? <p className="text-sm text-muted-foreground">{t('paySettings.items.form.renameEffect')}</p> : null}
        </SettingsCard>
        {!value ? null : kind === 'ADDITION' ? <ItemPaymentFields item={item} value={value} groups={groups} disabled={saving} /> : <ItemValueFields item={item} value={value} groups={groups} disabled={saving} />}
        {item ? null : <p className="text-sm text-muted-foreground">{t(`paySettings.items.form.next.${kind}`)}</p>}
        <RemovedItems items={removed} busy={back.busy} onRestore={({ code }) => onRestore(code)} />
      </form>
    </>
  );
}
