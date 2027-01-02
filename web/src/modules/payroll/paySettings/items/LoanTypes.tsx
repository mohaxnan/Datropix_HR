import { PencilIcon, Trash2Icon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingSpinner } from '@/components/states';
import { Button, buttonVariants } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import type { LoanType } from '@/modules/loans/loanTypes';
import type { SettingView } from '@/modules/settings/settingsModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { LoanTypeDeleteDialog, LoanTypeSwitchDialog } from './LoanTypeDialogs';
import { LoanTypePage } from './LoanTypePage';
import { useItemName } from './itemName';
import { useSettingsGroup } from '../settingsGroup';
import { NEW_ITEM, loanTypeHref } from './itemPaths';
import { type ItemRow, ItemsTable, RowSwitch } from './itemsUi';
import { AddTypeLink, InPlaceOfTab, useAskedType, useBackFromPage } from './loanPage';
import { ADVANCE_KEY } from './loanPolicy';
import { useLoanTypes } from './loanTypeChanges';

type Task = { what: 'off' | 'on' | 'delete'; type: LoanType; /** He said so already, in place of deleting it. */ sure?: true };
type Said = { tone: 'success' | 'warning'; text: string; /** The focus stays on the switch. */ stay?: boolean };

/** What a type is. */
export function TypeAbout({ type }: { type: LoanType }) {
  const { t } = usePayrollTranslation();
  const about = type.description ?? (type.ready ? t(`paySettings.loans.what.${type.kind}`) : null);
  return about ? <bdi className="block wrap-anywhere whitespace-pre-line">{about}</bdi> : null;
}

/** How many loans have a type. None is not said; that it is not shown to him is, or it would look like none. */
export function useTypeCount() {
  const { t } = usePayrollTranslation();
  return ({ loan_count: n }: LoanType) => (n === null ? t('paySettings.loans.types.countHidden') : n > 0 ? t('paySettings.loans.types.count', { n }) : null);
}

/** The company's types of loan (T-0279 S4): the ready ones, then its own, and what this reader may do to each. */
export function LoanTypes({ settings, onSettings, perEntity }: { settings: SettingView[]; onSettings: (settings: SettingView[]) => void; /** There are several legal entities, each of which may have its own setting for a type. */ perEntity: boolean }) {
  const { t } = usePayrollTranslation();
  const { keep, inSetup } = useSettingsGroup();
  const nameOf = useItemName();
  const focusKey = new URLSearchParams(useLocationSearch()).get('focus');
  const { state, reload, setData, read } = useLoanTypes();
  const countOf = useTypeCount();
  const [task, setTask] = useState<Task | null>(null);
  const [said, setSaid] = useState<Said | null>(null);
  const [opened, setOpened] = useState<{ asked: string; type: LoanType | null } | null>(null);
  const saidRef = useRef<HTMLDivElement>(null);
  const table = useRef<HTMLDivElement>(null);
  const asked = useAskedType();
  useBackFromPage(asked, said, saidRef, () => setSaid(null));
  const ready = state.status === 'ready';
  // From the search of the settings: to the switch of the ready advance.
  useEffect(() => {
    if (ready && focusKey === ADVANCE_KEY) table.current?.querySelector<HTMLElement>('[data-item="ADVANCE"] [role="switch"]')?.focus();
  }, [focusKey, ready]);

  if (state.status === 'loading') return <LoadingSpinner />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  const list = state.data;
  const { items: types, may_change: mayChange } = list;

  function open(next: Task) {
    setSaid(null);
    setTask(next);
  }
  /** The change shows at once; the list is then read again, for what else it changed. */
  function finish(text: string, change?: (before: LoanType[]) => LoanType[], tone: Said['tone'] = 'success', stay = false) {
    if (change) setData({ ...list, items: change(types) });
    setTask(null);
    setSaid({ tone, text, stay });
    void read();
  }
  const put = (type: LoanType) => (before: LoanType[]) => (before.some(({ id }) => id === type.id) ? before.map((one) => (one.id === type.id ? type : one)) : [...before, type]);

  /** Off for a type that loans have is asked first; not knowing counts as having. */
  const asksFirst = ({ what, type, sure }: Task) => what === 'off' && type.loan_count !== 0 && !sure;
  const rows = types.map((type): ItemRow => {
    const name = nameOf(type);
    const button = (what: 'delete', icon: ReactNode) => (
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
      more: { tone: 'info', lines: [countOf(type)].filter(Boolean) },
      actions: mayChange ? (
        <>
          {inSetup ? null : button('delete', <Trash2Icon aria-hidden="true" />)}
          <Link href={keep(loanTypeHref(type.id))} data-form-of={type.id} title={t('paySettings.items.act.edit')} className={cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'max-md:size-11')}>
            <PencilIcon aria-hidden="true" />
            <span className="sr-only">
              {t('paySettings.items.act.edit')}: {name}
            </span>
          </Link>
          <RowSwitch on={type.offered} busy={task?.type.id === type.id && task.what !== 'delete'} label={t('paySettings.items.use', { name })} onPress={() => (task ? undefined : open({ what: type.offered ? 'off' : 'on', type }))} />
        </>
      ) : undefined,
    };
  });

  /** The type of the address; what is typed stays when it is gone from the list meanwhile. */
  const found = types.find(({ id }) => id === asked);
  if (mayChange && asked && opened?.asked !== asked && (asked === NEW_ITEM || found)) setOpened({ asked, type: found ?? null });
  const page = asked && opened?.asked === asked ? opened : null;
  const close = () => setTask(null);
  const gone = (type: LoanType) => () => finish(t('paySettings.items.done.gone', { name: nameOf(type) }), (before) => before.filter(({ id }) => id !== type.id), 'warning');
  return (
    <div className="flex flex-col gap-3">
      <div ref={saidRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
        {said ? <InlineMessage tone={said.tone}>{said.text}</InlineMessage> : null}
      </div>
      {asked && !page ? <InlineMessage tone="warning">{t('paySettings.loans.types.notHere')}</InlineMessage> : null}
      {mayChange ? <AddTypeLink /> : null}
      <div ref={table}>
        <ItemsTable label={t('paySettings.items.tab.loans')} rows={rows} height="tall" />
      </div>
      {page ? (
        <InPlaceOfTab>
          <LoanTypePage
            key={asked}
            type={page.type}
            types={types}
            perEntity={perEntity}
            read={read}
            onGone={page.type ? gone(page.type) : () => undefined}
            onSaved={(after) => finish(t(page.type ? 'paySettings.items.done.saved' : 'paySettings.items.done.added', { name: nameOf(after) }), put(after))}
          />
        </InPlaceOfTab>
      ) : null}
      {task?.what === 'off' || task?.what === 'on' ? (
        <LoanTypeSwitchDialog
          type={task.type}
          stop={task.what === 'off'}
          atOnce={!asksFirst(task)}
          types={types}
          perEntity={perEntity}
          settings={settings}
          onSettings={onSettings}
          read={read}
          onClose={close}
          onGone={gone(task.type)}
          onSaved={(after, also) => finish([t(task.what === 'off' ? 'paySettings.items.turn.offDone' : 'paySettings.items.turn.onDone', { name: nameOf(after) }), also].filter(Boolean).join(' '), put(after), 'success', !asksFirst(task) && !task.sure)}
        />
      ) : task?.what === 'delete' ? (
        <LoanTypeDeleteDialog
          type={task.type}
          read={read}
          onClose={close}
          onInstead={(type) => open({ what: 'off', type, sure: true })}
          onSaved={({ id }) => finish(t('paySettings.items.done.deleted', { name: nameOf(task.type) }), (before) => before.filter((one) => one.id !== id))}
        />
      ) : null}
    </div>
  );
}
