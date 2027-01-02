import { BanIcon, CircleCheckIcon, CircleDashedIcon, ClockIcon, type LucideIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, type ClientResult, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { newEntryKey } from '../../entryMonth';
import { payrollApi } from '../../payrollApi';
import { factText } from '../../runSelectionModel';
import { type FilterFact, type FilterOptions, type Filters, filterOptions, passes, validFilters } from '../../tableView';
import type { PayslipEmployee } from '../../payrollTypes';
import { useTransfersTranslation } from './useTransfersTranslation';
import { MAX_IN_TRANSFER, type RunPaymentBlock, type TransferResult, type TransferState, fieldErrors, refusedBy, wholeProblem } from './transfersModel';
import type { BlockPerson } from './transfersModel';

const TRANSFER_LOOK: Record<TransferState, { tone: 'success' | 'warning' | 'muted'; icon: LucideIcon }> = {
  PREPARED: { tone: 'warning', icon: ClockIcon },
  PAID: { tone: 'success', icon: CircleCheckIcon },
  CANCELLED: { tone: 'muted', icon: BanIcon },
};

export function TransferBadge({ state }: { state: TransferState }) {
  const { t } = useTransfersTranslation();
  const look = TRANSFER_LOOK[state] ?? TRANSFER_LOOK.PREPARED;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`transfers.state.${state}`)}
    </Badge>
  );
}

const BLOCK_LOOK: Record<RunPaymentBlock['state'], { tone: 'success' | 'warning' | 'muted'; icon: LucideIcon }> = {
  NOT_PAID: { tone: 'muted', icon: ClockIcon },
  PARTLY: { tone: 'warning', icon: CircleDashedIcon },
  PAID: { tone: 'success', icon: CircleCheckIcon },
};

export function BlockBadge({ state }: { state: RunPaymentBlock['state'] }) {
  const { t } = useTransfersTranslation();
  const look = BLOCK_LOOK[state] ?? BLOCK_LOOK.NOT_PAID;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`transfers.blockState.${state}`)}
    </Badge>
  );
}

type Named = { employee: Pick<PayslipEmployee, 'full_name_ar' | 'full_name_en'> };
export function usePersonName() {
  const { t } = useTransfersTranslation();
  const pick = usePick();
  return ({ employee }: Named): string => pick(employee.full_name_ar ?? '', employee.full_name_en ?? '') || t('common.unknownEmployee');
}

/** Name or number, and the facts a payment is filtered by: one search for every list of people here. */
const FACTS: readonly FilterFact[] = ['department', 'jobTitle', 'nationality', 'location'];
export function usePeopleFilter<Row extends { employee: PayslipEmployee }>(rows: readonly Row[]) {
  const { t } = useTransfersTranslation();
  const { i18n } = useTranslation();
  const pick = usePick();
  const nameOf = usePersonName();
  const [query, setQuery] = useState('');
  const [wanted, setWanted] = useState<Filters>({});
  const people = rows.map(({ employee }) => employee);
  const words = { notRecorded: t('view.notRecorded'), nonSaudi: t('view.nonSaudi') };
  const options = Object.fromEntries(FACTS.map((fact) => [fact, filterOptions(people, fact, (person) => factText(person, fact, pick, t), words, i18n.language)])) as FilterOptions;
  const filters = validFilters(wanted, options);
  const needle = query.trim().toLowerCase();
  return {
    facts: FACTS,
    query,
    setQuery,
    filters,
    setFilters: setWanted,
    options,
    active: FACTS.filter((fact) => filters[fact]).length,
    fact: (row: Row, fact: FilterFact) => factText(row.employee, fact, pick, t),
    shown: rows.filter((row) => passes(row.employee, filters) && (!needle || [nameOf(row), row.employee.employee_code].some((text) => text.toLowerCase().includes(needle)))),
    clear() {
      setQuery('');
      setWanted({});
    },
  };
}

/**
 * One change of a transfer, all of it or nothing. A refusal reads the page again, so that what stands behind the form is
 * what the server says now.
 */
export function useTransferSave({ onSaved, onReread, onClose }: { onSaved: (result: TransferResult) => void; onReread: () => Promise<unknown>; onClose: () => void }) {
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [whole, setWhole] = useState<string | null>(null);
  const [refused, setRefused] = useState<ReadonlyMap<string, string>>(new Map());
  /** The last save got no answer: it may be stored. */
  const [unsure, setUnsure] = useState(false);
  const key = useRef<{ key: string; content: string } | null>(null);
  const busy = useRef(false);

  return {
    saving,
    failure,
    whole,
    refused,
    unsure,
    /** One key per content: the same save sent again is stored once. */
    keyFor(content: unknown): string {
      const text = JSON.stringify(content);
      if (key.current?.content !== text) key.current = { key: newEntryKey(), content: text };
      return key.current.key;
    },
    async save(send: () => Promise<ClientResult<TransferResult>>, sent?: readonly BlockPerson[]): Promise<CallOutcome<TransferResult> | null> {
      // A second press before the screen was drawn again.
      if (busy.current) return null;
      busy.current = true;
      setSaving(true);
      setFailure(null);
      setWhole(null);
      setRefused(new Map());
      const outcome = await callApi(send);
      if (outcome.ok) {
        onSaved(outcome.data);
        return outcome;
      }
      const { details } = outcome.failure;
      const people = refusedBy(details, sent);
      const reason = wholeProblem(details);
      if (people.size > 0 || reason) await onReread();
      busy.current = false;
      setSaving(false);
      setUnsure(isUnsure(outcome.failure));
      if (people.size > 0) setRefused(people);
      else if (reason) setWhole(reason);
      else if (Object.keys(fieldErrors(details)).length === 0) setFailure(outcome.failure);
      return outcome;
    },
    close() {
      if (unsure) void onReread();
      onClose();
    },
  };
}
export type TransferSave = ReturnType<typeof useTransferSave>;

/** Codes with a sentence of their own here; the others share the words of the payments of single people. */
const OWN_WORDS: ReadonlySet<string> = new Set(['ALREADY_PAID', 'IN_TRANSFER', 'OTHER_WAY', 'CARRIED', 'STALE', 'RECEIVED_BY_EMPLOYEE']);
const SHARED_WORDS: ReadonlySet<string> = new Set(['NOT_IN_RUN', 'DUPLICATE', 'NOTHING_TO_PAY', 'OWN_SALARY', 'RECEIPT_RECORDED', 'LOAN_REPAID']);

/** Why nothing was saved: the whole change, or person by person. `names`: by employee id. */
export function TransferRefusals({ save, names }: { save: TransferSave; names: ReadonlyMap<string, string> }) {
  const { t } = useTransfersTranslation();
  const say = (id: string, code: string): ReactNode => {
    const name = names.get(id) ?? t('common.unknownEmployee');
    if (SHARED_WORDS.has(code)) return t(`payments.refused.${code}`, { name });
    return t(`transfers.person.${OWN_WORDS.has(code) ? code : 'STALE'}`, { name });
  };
  return (
    <>
      {save.whole ? (
        <InlineMessage tone="danger" role="alert">
          {t(save.whole, { max: MAX_IN_TRANSFER })}
        </InlineMessage>
      ) : null}
      {save.refused.size > 0 ? (
        <InlineMessage tone="danger" role="alert">
          <p className="font-semibold">{t('payments.refused.title')}</p>
          <ul className="list-disc ps-5">
            {[...save.refused].map(([id, code]) => (
              <li key={id}>{say(id, code)}</li>
            ))}
          </ul>
        </InlineMessage>
      ) : null}
      {save.unsure && !save.saving ? (
        <InlineMessage tone="warning" role="alert">
          {t('payments.unsure')}
        </InlineMessage>
      ) : null}
    </>
  );
}

/** The same for a transfer that is there already: its people are read only when one of them has to be named. */
export function RefusalsOfTransfer({ save, transferId }: { save: TransferSave; transferId: string }) {
  const client = useApiClient();
  const nameOf = usePersonName();
  const wanted = save.refused.size > 0;
  const { state } = useApiLoad(async () => (wanted ? await payrollApi.transfer(client, transferId) : { data: null, response: new Response() }), [client, transferId, wanted]);
  const people = state.status === 'ready' ? (state.data?.people ?? []) : [];
  return <TransferRefusals save={save} names={new Map(people.map((person) => [person.employee.employee_id, nameOf(person)]))} />;
}
