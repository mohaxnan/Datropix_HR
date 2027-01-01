import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, DeniedState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { SaveFailureMessage } from '@/components/states/ApiFailureState';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import type { PayItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard, SettingsHead } from '../SettingsHead';
import { ItemValueFields, useSettableGroups } from './ItemValueFields';
import type { ItemTasks } from './ItemsCard';
import { LeaveQuestion } from './LeaveQuestion';
import { ALLOWANCES_HREF, NEW_ALLOWANCE } from './allowancePaths';
import { useItemName } from './itemName';
import { isHousing, useItemValue } from './itemValue';
import { useItemForm } from './useItemForm';

const FORM_ID = 'allowance-form';

const isFormAddress = () => window.location.pathname === ALLOWANCES_HREF.split('?')[0] && new URLSearchParams(window.location.search).has('item');

/** The page of a new allowance (`asked` = `new`) and of one that is there, by its code. */
export function AllowanceFormPage({ asked, tasks, onCode }: { asked: string; tasks: ItemTasks; /** The open form is now that of this item; null: of a new one again. */ onCode: (code: string | null) => void }) {
  const { t } = usePayrollTranslation();
  const { state, reload, items, mayChange } = tasks;
  /** Kept from the first answer on: the list is read again while the form is open, and what is typed must not go with it. */
  const [opened, setOpened] = useState<PayItem | null>();
  if (opened === undefined && mayChange) {
    const found = asked === NEW_ALLOWANCE ? null : items.find((item) => item.code === asked && !item.joined_into && (item.source !== 'CONTRACT' || isHousing(item)));
    if (found !== undefined) setOpened(found);
  }
  if (opened !== undefined) return <AllowanceForm opened={opened} tasks={tasks} onCode={onCode} />;
  return (
    <>
      <FormHead title={t(asked === NEW_ALLOWANCE ? 'paySettings.items.form.add.ALLOWANCE' : 'paySettings.items.form.editAllowance')} />
      <BackLink />
      {state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : mayChange ? (
        <InlineMessage tone="warning">{t('paySettings.items.form.notHere')}</InlineMessage>
      ) : (
        <DeniedState />
      )}
    </>
  );
}

function FormHead(props: { title: string; actions?: ReactNode }) {
  const { t } = usePayrollTranslation();
  return <SettingsHead {...props} above={{ title: t('paySettings.menu.components'), href: ALLOWANCES_HREF }} pinned />;
}

function BackLink() {
  const { t } = usePayrollTranslation();
  return (
    <Link href={ALLOWANCES_HREF} className="mb-4 inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
      {t('paySettings.items.form.back')}
    </Link>
  );
}

function AllowanceForm({ opened, tasks, onCode }: { opened: PayItem | null; tasks: ItemTasks; onCode: (code: string | null) => void }) {
  const { t } = usePayrollTranslation();
  const nameOf = useItemName();
  /** The state the change starts from: read again when somebody else was faster. */
  const [item, setItem] = useState(opened);
  const value = useItemValue(item, tasks.items);
  const groups = useSettableGroups();
  const formRef = useRef<HTMLFormElement>(null);
  const { onClose, onSaved, onGone, ...props } = tasks.formOf(opened);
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
      if (mounted.current && isFormAddress()) guard.goTo(ALLOWANCES_HREF);
    };
  const form = useItemForm({ ...props, item, setItem, value, groupName: groups.nameOf, onClose: ending(onClose), onSaved: ending(onSaved), onGone: ending(onGone) });
  const guard = useLeaveGuard(form.unsaved || form.saving, ALLOWANCES_HREF);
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
    guard.goTo(ALLOWANCES_HREF);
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
        title={item ? t('paySettings.items.form.editNamed', { name: nameOf(item) }) : t('paySettings.items.form.add.ALLOWANCE')}
        actions={
          <>
            <Button type="submit" form={FORM_ID} disabled={saving} className="max-md:h-11">
              {saving ? t('paySettings.items.form.saving') : t(item ? 'paySettings.items.form.saveAllowance' : 'paySettings.items.form.sendAllowance')}
            </Button>
            <Button type="button" variant="outline" disabled={saving} className="max-md:h-11" onClick={() => leaveBy(form.sayHalf)}>
              {t('paySettings.items.form.cancel')}
            </Button>
          </>
        }
      />
      <LeaveQuestion guard={guard} text={t('paySettings.items.form.leave')} onLeave={form.sayHalf} wait={saving ? t('paySettings.items.form.stillSaving') : undefined} />
      <BackLink />
      <form
        ref={formRef}
        id={FORM_ID}
        noValidate
        tabIndex={-1}
        aria-label={item ? t('paySettings.items.form.editNamed', { name: nameOf(item) }) : t('paySettings.items.form.add.ALLOWANCE')}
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
        <SettingsCard id="allowance-details" title={t('paySettings.items.form.details')}>
          <div className="grid items-start gap-4 sm:grid-cols-2">
            {fields.englishName}
            {fields.arabicName}
          </div>
          {fields.taking}
          {named ? null : <p className="text-sm text-muted-foreground">{t(item && isHousing(item) ? 'paySettings.items.form.contractName' : 'paySettings.items.form.readyName')}</p>}
          {item && isHousing(item) ? null : fields.description}
          {item && named ? <p className="text-sm text-muted-foreground">{t('paySettings.items.form.renameEffect')}</p> : null}
        </SettingsCard>
        <ItemValueFields item={item} value={value} groups={groups} disabled={saving} />
        {item ? null : <p className="text-sm text-muted-foreground">{t('paySettings.items.form.next.ALLOWANCE')}</p>}
      </form>
    </>
  );
}
