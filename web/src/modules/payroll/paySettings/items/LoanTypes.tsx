import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { LoanType } from '@/modules/loans/loanTypes';
import type { SettingView } from '@/modules/settings/settingsModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { LoanTypeDeleteDialog, LoanTypeFormDialog, LoanTypeSwitchDialog } from './LoanTypeDialogs';
import { useItemName } from './itemName';
import { type ItemRow, ItemsTable, RowSwitch } from './itemsUi';
import { ADVANCE_KEY } from './loanPolicy';
import { useLoanTypes } from './loanTypeChanges';

type Task = { what: 'add' } | { what: 'edit' | 'off' | 'on' | 'delete'; type: LoanType };
type Said = { tone: 'success' | 'warning'; text: string };

/** What a type is, and how many loans have it. */
export function TypeAbout({ type }: { type: LoanType }) {
  const { t } = usePayrollTranslation();
  const about = type.description ?? (type.ready ? t(`paySettings.loans.what.${type.kind}`) : null);
  const count = type.loan_count === null ? null : type.loan_count > 0 ? t('paySettings.loans.types.count', { n: type.loan_count }) : t('paySettings.loans.types.none');
  return (
    <>
      {about ? <bdi className="block wrap-anywhere whitespace-pre-line">{about}</bdi> : <span className="block max-lg:hidden">-</span>}
      {count ? <span className="block text-muted-foreground">{count}</span> : null}
    </>
  );
}

/** The company's types of loan (T-0279 S4): the ready ones, then its own, and what this reader may do to each. */
export function LoanTypes({ settings, onSettings, perEntity }: { settings: SettingView[]; onSettings: (settings: SettingView[]) => void; /** There are several legal entities, each of which may have its own setting for a type. */ perEntity: boolean }) {
  const { t } = usePayrollTranslation();
  const nameOf = useItemName();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const { state, reload, setData, read } = useLoanTypes();
  const [task, setTask] = useState<Task | null>(null);
  const [said, setSaid] = useState<Said | null>(null);
  const saidRef = useRef<HTMLDivElement>(null);
  const table = useRef<HTMLDivElement>(null);
  const ready = state.status === 'ready';
  // The row may be gone, and the button that had the focus with it.
  useEffect(() => {
    if (said) saidRef.current?.focus();
  }, [said]);
  // From the search of the settings: to the switch of the ready advance.
  useEffect(() => {
    if (ready && focusKey === ADVANCE_KEY) table.current?.querySelector<HTMLElement>('[data-item="ADVANCE"] [role="switch"]')?.focus();
  }, [focusKey, ready]);

  if (state.status === 'loading') return <LoadingState lines={4} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  const list = state.data;
  const { items: types, may_change: mayChange } = list;

  function open(next: Task) {
    setSaid(null);
    setTask(next);
  }
  /** The change shows at once; the list is then read again, for what else it changed. */
  function finish(text: string, change?: (before: LoanType[]) => LoanType[], tone: Said['tone'] = 'success') {
    if (change) setData({ ...list, items: change(types) });
    setTask(null);
    setSaid({ tone, text });
    void read();
  }
  const put = (type: LoanType) => (before: LoanType[]) => (before.some(({ id }) => id === type.id) ? before.map((one) => (one.id === type.id ? type : one)) : [...before, type]);

  const rows = types.map((type): ItemRow => {
    const name = nameOf(type);
    const button = (what: 'edit' | 'delete', icon: ReactNode) => (
      <Button type="button" variant="ghost" size="icon" className="max-md:size-11" title={t(`paySettings.items.act.${what}`)} onClick={() => open({ what, type })}>
        {icon}
        <span className="sr-only">
          {t(`paySettings.items.act.${what}`)}: {name}
        </span>
      </Button>
    );
    return {
      key: type.ready ? type.kind : type.id,
      name_ar: type.name_ar,
      name_en: type.name_en,
      // "Active" = it can be asked for: a type the policy holds back is not.
      state: type.offered ? 'on' : 'off',
      about: <TypeAbout type={type} />,
      actions: mayChange ? (
        <>
          {!type.ready && type.loan_count === 0 ? button('delete', <Trash2Icon aria-hidden="true" />) : null}
          {button('edit', <PencilIcon aria-hidden="true" />)}
          <RowSwitch on={type.offered} label={t('paySettings.items.use', { name })} onPress={() => open({ what: type.offered ? 'off' : 'on', type })} />
        </>
      ) : undefined,
    };
  });

  const close = () => setTask(null);
  const gone = (type: LoanType) => () => finish(t('paySettings.items.done.gone', { name: nameOf(type) }), (before) => before.filter(({ id }) => id !== type.id), 'warning');
  return (
    <div className="flex flex-col gap-3">
      <div ref={saidRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
        {said ? <InlineMessage tone={said.tone}>{said.text}</InlineMessage> : null}
      </div>
      {mayChange ? (
        <Button type="button" variant="outline" className="self-end max-md:h-11" onClick={() => open({ what: 'add' })}>
          <PlusIcon aria-hidden="true" />
          {t('paySettings.loans.types.add')}
        </Button>
      ) : null}
      <div ref={table}>
        <ItemsTable label={t('paySettings.items.tab.loans')} rows={rows} />
      </div>
      {task?.what === 'add' || task?.what === 'edit' ? (
        <LoanTypeFormDialog
          type={task.what === 'edit' ? task.type : null}
          types={types}
          perEntity={perEntity}
          read={read}
          onClose={close}
          onGone={task.what === 'edit' ? gone(task.type) : close}
          onSaved={(after) => finish(t(task.what === 'edit' ? 'paySettings.items.done.saved' : 'paySettings.items.done.added', { name: nameOf(after) }), put(after))}
        />
      ) : task?.what === 'off' || task?.what === 'on' ? (
        <LoanTypeSwitchDialog
          type={task.type}
          stop={task.what === 'off'}
          types={types}
          perEntity={perEntity}
          settings={settings}
          onSettings={onSettings}
          read={read}
          onClose={close}
          onGone={gone(task.type)}
          onSaved={(after) => finish(t(task.what === 'off' ? 'paySettings.items.turn.offDone' : 'paySettings.items.turn.onDone', { name: nameOf(after) }), put(after))}
        />
      ) : task?.what === 'delete' ? (
        <LoanTypeDeleteDialog
          type={task.type}
          read={read}
          onClose={close}
          onSaved={({ id }) => finish(t('paySettings.items.done.deleted', { name: nameOf(task.type) }), (before) => before.filter((one) => one.id !== id))}
        />
      ) : null}
    </div>
  );
}
