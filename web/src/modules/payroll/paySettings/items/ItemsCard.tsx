import { MergeIcon, PencilIcon, PlusIcon, Trash2Icon, Undo2Icon } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { ApiFailureState, LoadingSpinner } from '@/components/states';
import { Link } from '@/app/router';
import { Button, buttonVariants } from '@/components/ui/button';
import { InlineMessage, Input } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useMonthLabel } from '@/modules/time/timeUi';
import { EntryNamesLink } from '../../EntryNamesLink';
import { JoinNamesDialog } from '../../JoinNamesDialog';
import { allowanceKey, nameContains, nameKey, takenLine } from '../../entryName';
import type { PayItem, PayItemKind } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { GroupSwitchDialog } from './GroupSwitchDialog';
import { type GroupState, type GroupSwitch, groupLockOf } from './groupSwitch';
import { ItemDeleteDialog, ItemSwitchDialog } from './ItemDialogs';
import { type ItemRow, ItemsTable, RowSwitch } from './itemsUi';
import { usePayItems } from './itemChanges';
import { useItemAbout, useItemName } from './itemName';
import { useSettingsGroup } from '../settingsGroup';
import { NEW_ITEM, itemHref } from './itemPaths';
import { isDescribed, isHousing } from './itemValue';
import type { FormProps, HalfSaved } from './useItemForm';

/** With more items of the company than this the card has a search. */
const FEW_ITEMS = 8;

type Section = PayItem['section'];
const sorted = ({ name_ar, name_en }: PayItem) => (name_en ?? name_ar).toLowerCase();
const byNameDown = (a: PayItem, b: PayItem) => (sorted(a) < sorted(b) ? 1 : sorted(a) > sorted(b) ? -1 : 0);
/** What comes from another part of the company stands before what is a matter of pay alone. */
const FIRST: readonly string[] = ['ADD_READY_EXPENSE_CLAIM', 'ADD_READY_BUSINESS_TRIP', 'ADD_READY_FLIGHT_TICKET'];
const byFirst = (a: PayItem, b: PayItem) => FIRST.toReversed().indexOf(b.code) - FIRST.toReversed().indexOf(a.code);
/** Somebody has it, or it was used: turning it off is asked first. Everything else is saved at once. */
const isHad = (item: PayItem) => (item.employee_count ?? 0) > 0 || item.use_count > 0 || item.open_runs.length > 0;
type Task = { what: 'off' | 'on' | 'delete'; item: PayItem; /** He said so already, in place of deleting it. */ sure?: true } | { what: 'join'; item: PayItem; /** The one that is meant already. */ into?: string };
export type Said = { tone: 'success' | 'warning'; text: string; /** The focus stays where it is: on the switch that was pressed. */ stay?: boolean };

/** What is said of a form that was left in the middle: never "not saved" when nobody knows. */
function halfText({ saved, unknown }: HalfSaved, kind: PayItemKind) {
  if (kind === 'ADDITION') return `paySettings.items.pay.left.${unknown ? 'unknown' : 'not'}.${saved}` as const;
  if (unknown) return ({ added: 'paySettings.items.done.unknownNew', part: 'paySettings.items.done.unknownHalf', none: 'paySettings.items.done.unknown' } as const)[saved];
  return saved === 'added' ? 'paySettings.items.done.halfNew' : 'paySettings.items.done.half';
}

/** How the last change ended. It may open with the list: an item is changed on a page of its own. */
export function SaidMessage({ said }: { said: Said | null }) {
  const box = useRef<HTMLDivElement>(null);
  // The row may be gone, and the button that had the focus with it.
  useEffect(() => {
    if (said && !said.stay) box.current?.focus();
  }, [said]);
  return (
    <div ref={box} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
      {said ? <InlineMessage tone={said.tone}>{said.text}</InlineMessage> : null}
    </div>
  );
}

/** What can be done to the items of one kind, and the dialogs for it. `group`: each says how it stands for this pay group too. */
export function usePayItemTasks(kind: PayItemKind, group?: string) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const mayJoinNames = usePermissions().can(PERMISSION.payrollRunManage) && kind !== 'ALLOWANCE';
  const nameOf = useItemName();
  const { state, reload, setData, read } = usePayItems(kind, group);
  const [task, setTask] = useState<Task | null>(null);
  const [said, setSaid] = useState<Said | null>(null);

  const items = state.status === 'ready' ? state.data.items : [];
  const mayChange = state.status === 'ready' && state.data.may_change;
  /** The ready ones the company took off the list. */
  const removed = state.status === 'ready' ? (state.data.removed_items ?? []) : [];
  /** What an item can be joined into: another one of the company that is in use. */
  const othersOf = (item: PayItem) => items.filter((other) => other.code !== item.code && other.source === 'COMPANY' && !other.stopped_at);
  const mayJoin = (item: PayItem) => mayJoinNames && item.source === 'COMPANY' && !item.joined_into && othersOf(item).length > 0;

  function open(next: Task) {
    setSaid(null);
    setTask(next);
  }

  /** The change shows at once; the list is then read again, for its order and the counts. */
  function finish(text: string, change?: (before: PayItem[]) => PayItem[], tone: Said['tone'] = 'success', stay = false) {
    if (change && state.status === 'ready') setData({ ...state.data, items: change(state.data.items) });
    setTask(null);
    setSaid({ tone, text, stay });
    void read();
  }
  /** The answer to a change says nothing of the pay group: what was known of it stays, and a new item follows the company. */
  const put = (item: PayItem) => (before: PayItem[]) =>
    before.some(({ code }) => code === item.code)
      ? before.map((one) => (one.code === item.code ? { ...item, pay_group_setting: item.pay_group_setting ?? one.pay_group_setting } : one))
      : [...before, group ? { ...item, pay_group_setting: { enabled: item.stopped_at === null, enabled_inherited: true, version: 0 } } : item];

  const message = <SaidMessage said={said} />;
  const clearMessage = useCallback(() => setSaid(null), []);

  const close = () => setTask(null);
  const keyOf = kind === 'ALLOWANCE' ? allowanceKey : nameKey;
  const onGone = (item: PayItem) => (joined: boolean) => finish(t(joined ? 'paySettings.items.done.joined' : 'paySettings.items.done.gone', { name: nameOf(item) }), undefined, 'warning');
  /** What was calculated before is not right any more: which runs, when the list says it. `alone`: after a sentence that names the item. */
  function again(after: PayItem, recalculate: boolean, alone = false): string | null {
    if (!recalculate) return null;
    const name = nameOf(after);
    // The list does not say which runs pay housing.
    if (isHousing(after)) return t(alone ? 'paySettings.items.done.againHousing' : 'paySettings.items.done.recalculateHousing', { name });
    const months = [...new Set(after.open_runs.filter(({ status }) => status === 'CALCULATED').map(({ month }) => monthLabel(month)))];
    return months.length > 0 ? t(alone ? 'paySettings.items.done.again' : 'paySettings.items.done.recalculate', { name, months: months.join(t('paySettings.items.form.and')) }) : null;
  }

  /** What the form of an item needs, and what it ends with. */
  const formOf = (item: PayItem | null): FormProps => ({
    kind,
    item,
    items,
    read,
    sameNamed: (typed) => items.find((other) => other.code !== item?.code && keyOf(other.name_ar) === keyOf(typed)),
    onJoin: mayJoinNames ? (from, into) => setTask({ what: 'join', item: from, into }) : undefined,
    onClose: close,
    onGone: item ? onGone(item) : close,
    onSaved: (after, recalculate) => finish(again(after, recalculate) ?? t(item ? 'paySettings.items.done.saved' : 'paySettings.items.done.added', { name: nameOf(after) }), put(after)),
    onHalf: (after, how) =>
      finish([t(halfText(how, kind), { name: nameOf(after) }), again(after, how.recalculate, true)].filter(Boolean).join(' '), put(after), 'warning'),
  });
  let dialog: ReactNode = null;
  if (task?.what === 'off' || task?.what === 'on') {
    const stop = task.what === 'off';
    const atOnce = !(stop && isHad(task.item)) || task.sure === true;
    dialog = (
      <ItemSwitchDialog
        item={task.item}
        items={items}
        stop={stop}
        atOnce={atOnce}
        read={read}
        onClose={close}
        onGone={onGone(task.item)}
        onSaved={(after) => finish(t(stop ? 'paySettings.items.turn.offDone' : 'paySettings.items.turn.onDone', { name: nameOf(after) }), put(after), 'success', atOnce && !task.sure)}
      />
    );
  } else if (task?.what === 'delete') {
    dialog = (
      <ItemDeleteDialog
        item={task.item}
        items={items}
        read={read}
        onClose={close}
        onGone={onGone(task.item)}
        onInstead={(item) => open({ what: 'off', item, sure: true })}
        onSaved={({ code }) => finish(t(task.item.source === 'READY' ? 'paySettings.items.removed.gone' : 'paySettings.items.done.deleted', { name: nameOf(task.item) }), (before) => before.filter((one) => one.code !== code))}
      />
    );
  } else if (task?.what === 'join') {
    dialog = (
      <JoinNamesDialog
        name={task.item}
        others={othersOf(task.item)}
        chosen={task.into}
        onClose={close}
        onOutdated={() => {
          close();
          void read();
        }}
        onJoined={({ from, into, runs_to_calculate }) =>
          finish(
            [t('join.done', { from: from.name_ar, into: into.name_ar }), runs_to_calculate > 0 ? t('join.doneAgain', { n: runs_to_calculate }) : null].filter(Boolean).join(' '),
            (before) =>
              before.map((one) =>
                one.code === from.code || one.joined_into === from.code ? { ...one, joined_into: into.code, stopped_at: one.stopped_at ?? from.stopped_at ?? null } : one,
              ),
          )
        }
      />
    );
  }

  /** The item whose switch is on its way without a question. */
  const turning = task?.what === 'on' || (task?.what === 'off' && !isHad(task.item)) ? task.item.code : null;
  const onRestored = (item: PayItem) => finish(t('paySettings.items.removed.done', { name: nameOf(item) }), put(item));
  return { state, reload, read, items, removed, onRestored, mayChange, mayJoin, open, turning, finish, formOf, message, hasMessage: said !== null, clearMessage, dialog };
}

export type ItemTasks = ReturnType<typeof usePayItemTasks>;

/** One card of the page: the items of a section, with what this reader may do to each. */
export function ItemsCard({ tasks, kind, section, add = false, group, onGroupGone, mark, children }: { tasks: ItemTasks; kind: PayItemKind; section: Section; /** With the button that adds one. */ add?: boolean; /** The switches are those of this pay group. */ group?: { id: string; name: string }; onGroupGone?: () => void; /** Beside the title. */ mark?: ReactNode; children?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { keep, inSetup } = useSettingsGroup();
  const monthLabel = useMonthLabel();
  const nameOf = useItemName();
  const aboutItem = useItemAbout();
  const { can } = usePermissions();
  const { state, reload, items, mayChange, mayJoin, open, turning } = tasks;
  const [search, setSearch] = useState('');
  // The list is there for every company: only the pay group of the question can be missing.
  const noGroup = group !== undefined && state.status === 'failed' && state.failure.code === 'NOT_FOUND';
  const groupGone = useRef(onGroupGone);
  useEffect(() => {
    groupGone.current = onGroupGone;
  });
  useEffect(() => {
    if (noGroup) groupGone.current?.();
  }, [noGroup]);
  const mine = items.filter((item) => item.section === section);
  const [asked, setAsked] = useState<{ item: PayItem; state: GroupState; to: GroupSwitch; /** The pay group it was asked about. */ of: string } | null>(null);
  const searched = mine.filter(({ source }) => source === 'COMPANY').length > FEW_ITEMS;
  // Joined for good stands last. The fixed card has the order of the server, the others that of the English names from Z to A, ready and own together, after the two of `FIRST`.
  const found = (searched ? mine.filter((item) => nameContains(item, nameKey(search))) : mine).toSorted((a, b) => Number(a.joined_into !== null) - Number(b.joined_into !== null) || (section === 'FIXED' ? 0 : byFirst(a, b) || byNameDown(a, b)));
  const card = kind === 'ALLOWANCE' ? section : kind;
  const title = t(`paySettings.items.card.${card}`);

  const addLabel = t(`paySettings.items.add.${kind}`);

  function use(item: PayItem): string | null {
    if (item.source === 'CONTRACT') return null;
    if (item.joined_into) return t('join.wentInto', { name: items.find(({ code }) => code === item.joined_into)?.name_ar ?? t('join.another') });
    if (item.kind === 'ALLOWANCE') return item.employee_count ? t('paySettings.items.employees', { n: item.employee_count }) : null;
    return item.last_month ? t('names.usedPhone', { n: item.use_count, month: monthLabel(item.last_month) }) : null;
  }

  function turnForGroup(item: PayItem, state: GroupState, to: GroupSwitch) {
    if (!asked) setAsked({ item, state, to, of: group!.id });
  }
  /** Off for who may have it is asked first; back to the company counts as off when the company has it off. */
  const asksFirst = (item: PayItem, state: GroupState, to: GroupSwitch) => state.enabled && !(to ?? item.stopped_at === null) && isHad(item);

  const rows = found.map((item): ItemRow => {
    const { code, source, kind: itemKind } = item;
    const contract = source === 'CONTRACT';
    const name = nameOf(item);
    const button = (what: 'join' | 'delete', icon: ReactNode) => (
      <Button type="button" variant="ghost" size="icon" className="max-md:size-11" title={t(`paySettings.items.act.${what}`)} onClick={() => open({ what, item })}>
        {icon}
        <span className="sr-only">
          {t(`paySettings.items.act.${what}`)}: {name}
        </span>
      </Button>
    );
    const edit = (
      <Link href={keep(itemHref(itemKind, code))} data-form-of={code} title={t('paySettings.items.act.edit')} className={cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'max-md:size-11')}>
        <PencilIcon aria-hidden="true" />
        <span className="sr-only">
          {t('paySettings.items.act.edit')}: {name}
        </span>
      </Link>
    );
    const about = aboutItem.of(item) ?? (contract ? t(`paySettings.items.what.${code as 'BASIC' | 'HOUSING' | 'OTHER'}`) : null);
    const line = use(item);
    /** The calculation may take it by itself too: said beside every description. */
    const double = itemKind === 'DEDUCTION' && !item.joined_into ? takenLine(item.also_taken_by_system) : null;
    const setting = group ? (item.pay_group_setting ?? undefined) : undefined;
    const lock = setting ? groupLockOf(item, setting) : item.switch_lock;
    /** Why it cannot be turned off. */
    const locked = lock ? t(`paySettings.items.lock.${lock}`) : null;
    const own = setting !== undefined && !setting.enabled_inherited;
    /** In a pay group what stands for every group is not changed from here: names are joined and deleted for the company. */
    const groupActions = !setting || !mayChange ? null : (
      <>
        {/* Following a company that has it off would turn it off as well. */}
        {own && !(locked && item.stopped_at) ? (
          <Button type="button" variant="ghost" size="icon" className="max-md:size-11" title={t('paySettings.items.groupSwitch.follow')} onClick={() => turnForGroup(item, setting, null)}>
            <Undo2Icon aria-hidden="true" />
            <span className="sr-only">
              {t('paySettings.items.groupSwitch.follow')}: {name}
            </span>
          </Button>
        ) : null}
        {edit}
        <RowSwitch on={setting.enabled} why={locked ?? undefined} busy={asked?.item.code === code} label={t('paySettings.items.use', { name })} onPress={locked ? undefined : () => turnForGroup(item, setting, !setting.enabled)} />
      </>
    );
    const turn = (
      <RowSwitch
        on={!item.stopped_at}
        busy={turning === code}
        label={t('paySettings.items.use', { name })}
        why={locked ?? undefined}
        onPress={
          locked
            ? undefined
            : () => {
                // One after the other: the answer of the first says how the list stands.
                if (!turning) open({ what: item.stopped_at ? 'on' : 'off', item });
              }
        }
      />
    );
    const missing = itemKind === 'DEDUCTION' && source === 'COMPANY' && !item.joined_into && !item.legal_basis;
    const basis = itemKind === 'DEDUCTION' && source === 'COMPANY' && !item.joined_into ? (item.legal_basis ? t('basis.is', { basis: t(`basis.name.${item.legal_basis}`) }) : t('basis.missing')) : null;
    return {
      key: code,
      name_ar: item.name_ar,
      name_en: item.name_en,
      state: !group || item.joined_into ? (item.stopped_at ? 'off' : 'on') : !setting ? 'unknown' : setting.enabled ? 'on' : 'off',
      stateText: item.joined_into ? t('paySettings.items.state.joined') : group && !setting ? t('paySettings.items.groupSwitch.unread') : undefined,
      basis: itemKind !== 'ALLOWANCE' ? undefined : t(`paySettings.items.basis.${item.calculation}`),
      about: (
        <>
          {about ? <bdi className="block wrap-anywhere whitespace-pre-line">{about}</bdi> : itemKind === 'ALLOWANCE' ? <span className="block max-lg:hidden">-</span> : null}
        </>
      ),
      more: {
        tone: double || missing ? 'warning' : 'info',
        lines: [double ? t(`names.twice.${double}`) : null, locked, line, basis, own && !item.joined_into ? t('paySettings.items.amount.ownSwitch') : null].filter((text) => text !== null),
      },
      // Of the contract it is changed there, but for how housing is worked out and two descriptions; joined for good, there is nothing left to do with it.
      actions: group
        ? item.joined_into ? undefined : groupActions
        : isDescribed(item) && mayChange ? (
          <>
            {edit}
            {/* Of the rest of the contract nothing in place of the switch, so that the pencils stand in one line. */}
            {isHousing(item) ? turn : <span aria-hidden="true" className="size-9 shrink-0 max-md:size-11" />}
          </>
        ) : contract || item.joined_into || !(mayChange || mayJoin(item)) ? undefined : (
          <>
            {mayJoin(item) && !inSetup ? button('join', <MergeIcon aria-hidden="true" />) : null}
            {mayChange ? (
              <>
                {item.section !== 'FIXED' && !inSetup ? button('delete', <Trash2Icon aria-hidden="true" />) : null}
                {edit}
                {turn}
              </>
            ) : null}
          </>
        ),
    };
  });

  return (
    <SettingsCard
      id={`pay-items-${card}`}
      title={title}
      mark={mark}
      about={t(`paySettings.items.about.${card}`)}
      action={
        !add || !mayChange ? undefined : (
          <Link href={keep(itemHref(kind, NEW_ITEM))} data-form-of={NEW_ITEM} className={cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11')} aria-label={kind === 'ALLOWANCE' ? undefined : /* The label names what is added and not that something is. */ t('paySettings.items.add.label', { what: addLabel })}>
            <PlusIcon aria-hidden="true" />
            {addLabel}
          </Link>
        )
      }
    >
      {children}
      {kind !== 'ALLOWANCE' && state.status === 'ready' && !mayChange && can(PERMISSION.payrollRunManage) ? <EntryNamesLink /> : null}
      {state.status === 'loading' ? (
        <LoadingSpinner />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : (
        <>
          {searched ? (
            <Input type="search" className="max-w-sm max-md:h-11" aria-label={t('names.search')} placeholder={t('names.search')} value={search} onChange={(event) => setSearch(event.target.value)} />
          ) : null}
          {rows.length > 0 ? <ItemsTable label={title} rows={rows} basis={kind === 'ALLOWANCE'} height={kind === 'DEDUCTION' ? 'short' : 'normal'} /> : <p role="status" className="text-sm text-muted-foreground">{t('paySettings.items.noneFound')}</p>}
        </>
      )}
      {asked && group && asked.of === group.id ? (
        <GroupSwitchDialog
          item={asked.item}
          atOnce={!asksFirst(asked.item, asked.state, asked.to)}
          state={asked.state}
          to={asked.to}
          read={tasks.read}
          name={nameOf(asked.item)}
          group={group}
          onClose={() => setAsked(null)}
          onGone={() => {
            setAsked(null);
            tasks.finish(t('paySettings.items.groupSwitch.gone'), undefined, 'warning');
            onGroupGone?.();
          }}
          onSaved={(setting) => {
            setAsked(null);
            const { enabled, enabled_inherited, version } = setting;
            const name = nameOf(asked.item);
            tasks.finish(setting.enabled_inherited ? t(setting.enabled ? 'paySettings.items.groupSwitch.followDoneOn' : 'paySettings.items.groupSwitch.followDoneOff', { name, group: group.name }) : t(setting.enabled ? 'paySettings.items.groupSwitch.onDone' : 'paySettings.items.groupSwitch.offDone', { name, group: group.name }), (before) => before.map((one) => (one.code === setting.code ? { ...one, pay_group_setting: { enabled, enabled_inherited, version } } : one)), 'success', asked.to !== null && !asksFirst(asked.item, asked.state, asked.to));
          }}
        />
      ) : null}
    </SettingsCard>
  );
}
