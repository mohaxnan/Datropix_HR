import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import type { LoanType } from '@/modules/loans/loanTypes';
import type { SettingView } from '@/modules/settings/settingsModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { saveSettings } from './companySettings';
import { useItemName } from './itemName';
import { Alert, useTrouble } from './itemTrouble';
import { ADVANCE_KEY } from './loanPolicy';
import { type ReadTypes, changeType, removeType } from './loanTypeChanges';
import { useAtOnce } from './useAtOnce';

// The questions about a type of loan (T-0279 S4): on / off, delete; built as those of the pay items.

/** What the server refuses for the type as a whole, each in its own words. */
export const REFUSED: Record<string, string> = {
  TYPE_USED: 'paySettings.loans.types.refused.used',
  READY_TYPE: 'paySettings.loans.types.refused.ready',
  STALE_VERSION: 'paySettings.loans.types.refused.stale',
};

interface DialogProps {
  type: LoanType;
  read: ReadTypes;
  onClose: () => void;
  onSaved: (type: LoanType) => void;
  /** The type is not there any more. */
  onGone: () => void;
}

/**
 * Off or on; `atOnce`: without the question. A type that follows the rule of an advance is also held back by a setting of the policy: turning it
 * on turns that on too, and the question names the other types that come back with it.
 */
export function LoanTypeSwitchDialog({
  type: opened,
  stop,
  atOnce,
  types,
  perEntity,
  settings,
  onSettings,
  read,
  onClose,
  onSaved,
  onGone,
}: Omit<DialogProps, 'onSaved'> & { /** `also`: what else changed with it, when nobody was asked before. */ onSaved: (type: LoanType, also: string | null) => void; stop: boolean; atOnce: boolean; types: readonly LoanType[]; /** A legal entity may have its own setting for the type. */ perEntity: boolean; settings: readonly SettingView[]; onSettings: (settings: SettingView[]) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [type, setType] = useState(opened);
  const [saving, setSaving] = useState(false);
  const trouble = useTrouble(REFUSED);
  const name = nameOf(type);
  /** The type itself was turned on here, and the setting of the company was not yet. */
  const [half, setHalf] = useState(false);
  /** The policy stands in the way: a type that is not stopped says so itself, for one that is stopped the setting is asked. */
  const isHeldBack = (one: LoanType) => one.kind === 'ADVANCE' && (one.stopped_at === null ? !one.offered : settings.find(({ key }) => key === ADVANCE_KEY)?.value !== true);
  const heldBack = !stop && isHeldBack(type);
  const others = types.filter(({ id }) => id !== type.id);
  const alsoOn = heldBack ? others.filter((other) => other.kind === 'ADVANCE' && other.stopped_at === null) : [];

  const withIt = [t('paySettings.loans.types.policyToo'), ...(alsoOn.length > 0 ? [t('paySettings.loans.types.alsoOn', { names: alsoOn.map(nameOf).join(t('paySettings.items.form.and')) })] : [])];

  /** The policy lets advances be asked for again. Only an answer that says so counts; anything else is said. */
  async function release(now: LoanType, turnedOn: boolean): Promise<void> {
    // The setting on the page may be older than the type: it is off now, and that is what he was asked about.
    const seen = settings.map((setting) => (setting.key === ADVANCE_KEY ? { ...setting, value: false } : setting));
    const outcome = await saveSettings(client, seen, [{ key: ADVANCE_KEY, value: true }]);
    if (outcome.kind !== 'failed' && outcome.settings) onSettings(outcome.settings);
    const list = await read();
    const fresh = list?.find(({ id }) => id === now.id);
    if (list && !fresh) return onGone();
    // Somebody who was asked has read it.
    const also = hidden ? withIt.join(' ') : null;
    if (fresh?.offered) return onSaved(fresh, also);
    if (fresh) setType(fresh);
    if (outcome.kind === 'saved') {
      if (!fresh) return onSaved({ ...now, offered: true }, also);
      return trouble.setNotice(t('paySettings.loans.types.refused.stale'));
    }
    const lost = outcome.kind === 'unknown' && !outcome.settings ? 'unknown' : 'notSaved';
    if (turnedOn) {
      trouble.setNotice(t(`paySettings.loans.types.half.${lost}`, { name }));
      // Trying again does not help him then; the other reasons would say that nothing was changed.
      if (outcome.kind === 'failed' && ['denied', 'unauthenticated'].includes(outcome.failure.kind)) trouble.setFailure(outcome.failure);
    } else if (outcome.kind === 'failed') trouble.setFailure(outcome.failure);
    else trouble.lost(lost);
  }

  async function submit() {
    trouble.clear();
    setSaving(true);
    await save();
    setSaving(false);
    return false;
  }

  async function save(): Promise<void> {
    let now = type;
    let turnedOn = half;
    if (stop !== (type.stopped_at !== null)) {
      const outcome = await changeType(client, type, { stopped: stop }, read);
      if (outcome.kind === 'gone') return onGone();
      if (outcome.kind === 'refused') return trouble.setFailure(outcome.failure);
      if (outcome.kind === 'notSaved' || outcome.kind === 'unknown') return trouble.lost(outcome.kind);
      setType(outcome.item);
      if (outcome.kind !== 'saved') return trouble.setNotice(t('paySettings.loans.types.refused.stale'));
      now = outcome.item;
      turnedOn = !stop;
      setHalf(turnedOn);
    }
    if (stop || now.offered) return onSaved(now, null);
    // The question did not speak of the setting: it does now, and he is asked again.
    if (!heldBack) {
      void read();
      return trouble.setNotice(t('paySettings.loans.types.policyOff', { name }));
    }
    return release(now, turnedOn);
  }

  const hidden = useAtOnce(atOnce, submit);
  if (hidden) return null;

  const effects = [
    t(stop ? 'paySettings.loans.turnOff' : 'paySettings.loans.turnOn'),
    ...(heldBack ? [t('paySettings.loans.types.policyToo')] : []),
    ...(perEntity ? [t('paySettings.loans.entity.types.companyKeeps')] : []),
    t('paySettings.loans.keeps'),
    ...(alsoOn.length > 0 ? [t('paySettings.loans.types.alsoOn', { names: alsoOn.map(nameOf).join(t('paySettings.items.form.and')) })] : []),
    ...(stop ? [t('paySettings.items.switch.again')] : []),
  ];

  return (
    <FormDialog
      title={t(stop ? 'paySettings.items.turn.off' : 'paySettings.items.turn.on', { name })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(stop ? 'paySettings.items.turn.offAction' : 'paySettings.items.turn.onAction')}
    >
      {stop && !others.some(({ offered }) => offered) ? <InlineMessage tone="warning">{t(perEntity ? 'paySettings.loans.entity.types.companyLast' : 'paySettings.loans.types.lastOne')}</InlineMessage> : null}
      <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
        {effects.map((effect) => (
          <li key={effect}>{effect}</li>
        ))}
      </ul>
      {trouble.message}
    </FormDialog>
  );
}

/** The question before a type goes for good. */
export function LoanTypeDeleteDialog({ type: opened, read, onClose, onSaved, onInstead, everywhere = false }: Omit<DialogProps, 'onGone'> & { /** He is at one legal entity, and it leaves the list of all of them. */ everywhere?: boolean; /** Turn it off in place of deleting it. */ onInstead: (type: LoanType) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const nameOf = useItemName();
  const [type, setType] = useState(opened);
  const [saving, setSaving] = useState(false);
  const trouble = useTrouble(REFUSED);
  const [refused, setRefused] = useState(false);
  const used = refused || (type.loan_count ?? 0) > 0;
  const stays = used || type.ready;
  const instead = stays && type.offered;

  async function submit() {
    if (stays) {
      if (instead) onInstead(type);
      return false;
    }
    trouble.clear();
    setSaving(true);
    const outcome = await removeType(client, type, read);
    setSaving(false);
    if (outcome.kind === 'saved') onSaved(type);
    else if (outcome.kind === 'stale') {
      setType(outcome.item);
      if (!outcome.item.loan_count) trouble.setNotice(t('paySettings.loans.types.refused.stale'));
    } else if (outcome.kind === 'refused') {
      if (outcome.failure.details.some(({ code }) => code === 'TYPE_USED')) setRefused(true);
      else trouble.setFailure(outcome.failure);
      void read().then((now) => setType((before) => now?.find(({ id }) => id === before.id) ?? before));
    } else if (outcome.kind === 'notSaved' || outcome.kind === 'unknown') trouble.lost(outcome.kind);
    return false;
  }

  return (
    <FormDialog
      title={t('paySettings.items.delete.title', { name: nameOf(type) })}
      saving={saving}
      failure={trouble.failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(stays ? 'paySettings.items.delete.instead' : 'paySettings.items.delete.action')}
      submitVariant={stays ? 'default' : 'destructive'}
      hideSubmit={stays && !instead}
    >
      {stays ? (
        <Alert>
          <p>{t(type.ready ? (instead ? 'paySettings.loans.types.refused.ready' : 'paySettings.loans.types.refused.readyOff') : instead ? 'paySettings.loans.types.refused.used' : 'paySettings.loans.types.refused.usedOff')}</p>
          {type.loan_count ? <p>{t('paySettings.loans.types.count', { n: type.loan_count })}</p> : null}
        </Alert>
      ) : (
        <p className="text-sm">
          {t('paySettings.loans.types.deleteAbout')} {everywhere ? t('paySettings.loans.entity.types.deleteEverywhere') : null}
        </p>
      )}
      {trouble.message}
    </FormDialog>
  );
}
