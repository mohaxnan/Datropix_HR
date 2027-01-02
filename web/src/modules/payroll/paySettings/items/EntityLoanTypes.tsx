import { PencilIcon, Trash2Icon, Undo2Icon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { ApiFailureState, LoadingSpinner } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import type { LoanPolicyEntity, LoanType } from '@/modules/loans/loanTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { useSettingsGroup } from '../settingsGroup';
import { LoanTypePage } from './LoanTypePage';
import { LoanTypeDeleteDialog } from './LoanTypeDialogs';
import { TypeAbout, useTypeCount } from './LoanTypes';
import { WaysFields } from './WaysFields';
import { useItemName } from './itemName';
import { NEW_ITEM } from './itemPaths';
import { useTrouble } from './itemTrouble';
import { type ItemRow, ItemsTable, RowSwitch } from './itemsUi';
import { AddTypeLink, InPlaceOfTab, useAskedType, useBackFromPage } from './loanPage';
import { useAtOnce } from './useAtOnce';
import { type OfEntity, PAYOUT_WAYS, type ReadTypes, changeTypeOfEntity, differences, typeValues, useLoanTypes } from './loanTypeChanges';

type What = 'payout' | 'off' | 'on' | 'reset';
type Task = { what: What | 'delete'; type: LoanType; /** He said so already, in place of deleting it. */ sure?: true };
type Said = { tone: 'success' | 'warning'; text: string; /** The focus stays on the switch. */ stay?: boolean };

/** The setting of the company about advances keeps it from being asked for, although it is on here. */
const isHeldBack = (type: LoanType) => type.stopped_at === null && !type.offered;
/** Only turning off a type that loans have is asked first; not knowing counts as having. */
const isAtOnce = ({ what, type, sure }: Task) => what === 'on' || (what === 'off' && (type.loan_count === 0 || sure === true));
const ownParts = ({ of_entity: own }: LoanType) => [...(own && !own.switch_inherited ? (['switch'] as const) : []), ...(own && !own.payout_inherited ? (['payout'] as const) : [])];

/** The types of loan as one legal entity has them (T-0280 S4c): on or off, and how they are paid out. Their names are the company's. */
export function EntityLoanTypes({ entity, mayAdd, onSaved }: { entity: LoanPolicyEntity; /** He may change the company's list too. */ mayAdd: boolean; onSaved: () => void }) {
  const { t } = usePayrollTranslation();
  const { inSetup } = useSettingsGroup();
  const nameOf = useItemName();
  const { state, reload, setData, read } = useLoanTypes(entity.id);
  const countOf = useTypeCount();
  const [task, setTask] = useState<Task | null>(null);
  const [said, setSaid] = useState<Said | null>(null);
  const saidRef = useRef<HTMLDivElement>(null);
  const asked = useAskedType();
  useBackFromPage(asked, said, saidRef, () => setSaid(null));

  if (state.status === 'loading') return <LoadingSpinner />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  const list = state.data;
  const { items: types, may_change: mayChange } = list;
  const where = nameOf(entity);

  function open(next: Task) {
    setSaid(null);
    setTask(next);
  }
  /** The change shows at once; the list is then read again, for what else it changed. */
  function finish(said: Said, after?: LoanType) {
    if (after) setData({ ...list, items: types.map((one) => (one.id === after.id ? after : one)) });
    setTask(null);
    setSaid(said);
    void read();
    onSaved();
  }

  const rows = types.map((type): ItemRow => {
    const name = nameOf(type);
    const own = ownParts(type);
    const button = (what: What | 'delete', icon: ReactNode, text: string = t(what === 'delete' ? 'paySettings.items.act.delete' : `paySettings.loans.entity.types.act.${what}`)) => (
      <Button type="button" variant="ghost" size="icon" className="max-md:size-11" title={text} onClick={() => open({ what, type })}>
        {icon}
        <span className="sr-only">
          {text}: {name}
        </span>
      </Button>
    );
    return {
      key: type.ready ? type.kind : type.id,
      name_ar: type.name_ar,
      name_en: type.name_en,
      state: type.offered ? 'on' : 'off',
      about: <TypeAbout type={type} />,
      more: {
        tone: isHeldBack(type) ? 'warning' : 'info',
        lines: [
          isHeldBack(type) ? t('paySettings.loans.entity.types.heldBack') : null,
          t(`paySettings.loans.entity.types.whose.${own.length === 0 ? 'company' : own.length === 2 ? 'both' : own[0]!}`),
          countOf(type),
        ].filter(Boolean),
      },
      actions: mayChange ? (
        <>
          {own.length > 0 ? button('reset', <Undo2Icon aria-hidden="true" />) : null}
          {mayAdd && !inSetup ? button('delete', <Trash2Icon aria-hidden="true" />) : null}
          {button('payout', <PencilIcon aria-hidden="true" />)}
          {isHeldBack(type) ? null : <RowSwitch on={type.offered} busy={task?.type.id === type.id && (task.what === 'on' || task.what === 'off')} label={t('paySettings.items.use', { name })} onPress={() => (task ? undefined : open({ what: type.offered ? 'off' : 'on', type }))} />}
        </>
      ) : undefined,
    };
  });

  function saved({ what, type: before, sure }: Task & { what: What }, after: LoanType) {
    const name = nameOf(after);
    if (what !== 'off' && isHeldBack(after)) return finish({ tone: 'warning', text: t('paySettings.loans.entity.types.stillHeld', { name }) }, after);
    finish({ tone: 'success', text: t(`paySettings.loans.entity.types.done.${what}`, { name, where }), stay: isAtOnce({ what, type: before }) && !sure }, after);
  }
  const close = () => setTask(null);
  return (
    <div className="flex flex-col gap-3">
      <div ref={saidRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none empty:hidden">
        {said ? <InlineMessage tone={said.tone}>{said.text}</InlineMessage> : null}
      </div>
      {asked && !(asked === NEW_ITEM && mayAdd) ? <InlineMessage tone="warning">{t('paySettings.loans.types.notHere')}</InlineMessage> : null}
      {mayAdd ? <AddTypeLink /> : null}
      <ItemsTable label={t('paySettings.items.tab.loans')} rows={rows} height="tall" />
      {asked === NEW_ITEM && mayAdd ? (
        <InPlaceOfTab>
          <LoanTypePage type={null} types={types} read={read} onGone={() => undefined} onSaved={(after) => finish({ tone: 'success', text: t('paySettings.loans.entity.types.added', { name: nameOf(after) }) })} />
        </InPlaceOfTab>
      ) : null}
      {task?.what === 'delete' ? (
        <LoanTypeDeleteDialog
          type={task.type}
          everywhere
          read={read}
          onClose={close}
          onInstead={(type) => open({ what: 'off', type, sure: true })}
          onSaved={() => finish({ tone: 'success', text: t('paySettings.items.done.deleted', { name: nameOf(task.type) }) })}
        />
      ) : task ? (
        <EntityTypeDialog
          what={task.what}
          atOnce={isAtOnce(task)}
          type={task.type}
          types={types}
          entity={entity}
          read={read}
          onClose={close}
          onGone={() => finish({ tone: 'warning', text: t('paySettings.items.done.gone', { name: nameOf(task.type) }) })}
          onSaved={(after) => saved({ ...task, what: task.what as What }, after)}
        />
      ) : null}
    </div>
  );
}

interface DialogProps {
  what: What;
  /** Without the question. */
  atOnce: boolean;
  type: LoanType;
  types: readonly LoanType[];
  entity: LoanPolicyEntity;
  read: ReadTypes;
  onClose: () => void;
  onGone: () => void;
  onSaved: (type: LoanType) => void;
}

/** One change of a type for this entity: only what it is about is changed. */
function EntityTypeDialog({ what, atOnce, type: opened, types, entity, read, onClose, onGone, onSaved }: DialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [type, setType] = useState(opened);
  const [ways, setWays] = useState(() => typeValues(opened));
  const [missing, setMissing] = useState(false);
  const [saving, setSaving] = useState(false);
  const trouble = useTrouble({});
  const name = nameOf(type);
  const where = nameOf(entity);

  async function submit() {
    trouble.clear();
    const payout = { payout_ways: ways.payout_ways, default_payout: ways.default_payout };
    if (what === 'payout') {
      setMissing(payout.payout_ways.length === 0);
      if (payout.payout_ways.length === 0) return true;
      if (differences(typeValues(type), ways).length === 0) {
        onClose();
        return false;
      }
    }
    const change: OfEntity = what === 'payout' ? { payout } : what === 'reset' ? { stopped: null, payout: null } : { stopped: what === 'off' };
    setSaving(true);
    const outcome = await changeTypeOfEntity(client, type, entity.id, change, read);
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(outcome.item);
    else if (outcome.kind === 'gone') onGone();
    else if (outcome.kind === 'stale' || outcome.kind === 'differs') {
      setType(outcome.item);
      setWays(typeValues(outcome.item));
      trouble.setNotice(t(what === 'payout' ? 'paySettings.loans.entity.types.stalePayout' : 'paySettings.loans.types.refused.stale'));
    } else if (outcome.kind === 'refused') trouble.setFailure(outcome.failure);
    else trouble.lost(outcome.kind);
    return false;
  }

  const hidden = useAtOnce(atOnce, submit);
  if (hidden) return null;

  const last = what === 'off' && !types.some((one) => one.id !== type.id && one.offered);
  return (
    <FormDialog
      title={t(`paySettings.loans.entity.types.title.${what}`, { name })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={missing}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(what === 'payout' ? 'paySettings.items.form.save' : what === 'reset' ? 'paySettings.loans.entity.resetAction' : `paySettings.items.turn.${what}Action`)}
      stickyActions={what === 'payout'}
    >
      {last ? <InlineMessage tone="warning">{t('paySettings.loans.entity.types.lastOne', { name: where })}</InlineMessage> : null}
      {trouble.message}
      <p className="text-sm">{t(`paySettings.loans.entity.types.effect.${what}`, { name: where })}</p>
      {what === 'payout' ? (
        <WaysFields
          offered={PAYOUT_WAYS}
          value={{ ways: ways.payout_ways, default: ways.default_payout }}
          text={{
            title: t('paySettings.loans.types.payout.title'),
            question: t('paySettings.loans.types.payout.question'),
            note: t('paySettings.loans.types.payout.note'),
            name: (way) => t(`paySettings.loans.types.payout.way.${way}`),
            about: (way) => t(`paySettings.loans.types.payout.about.${way}`),
          }}
          error={missing ? t('paySettings.loans.types.payout.missing') : undefined}
          onChange={(next) => setWays({ ...ways, payout_ways: [...next.ways], default_payout: next.default })}
        />
      ) : null}
      {what === 'payout' ? null : <p className="text-sm text-muted-foreground">{t('paySettings.loans.keeps')}</p>}
    </FormDialog>
  );
}
