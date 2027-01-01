import { useCallback, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice, usePick } from '@/modules/approvals/approvalsUi';
import { EOS_PATHS } from '@/modules/eos/paths';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { DeleteEntryDialog } from '../EntryDialog';
import { FormulaStops } from '../formula/LineFormula';
import { payrollApi } from '../payrollApi';
import type { AllowedByCourt as Allowed, PayrollRun, RunEntry, SendingStop, StopEntry } from '../payrollTypes';
import { Sar, useLineLabel } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { calculatedSince } from '../lateChanges';
import { LineButton, RunLine } from '../run/RunLine';
import { EntryConsentDialog } from './ConsentDialogs';
import { CourtDecisionDialog } from './CourtDecisions';
import type { LoadedHalves } from './HalfMoves';
import { MoveEntryDialog } from './MoveEntryDialog';

export interface LoadedStops {
  /** Null while not known: not read yet, or it could not be read. */
  items: readonly SendingStop[] | null;
  /** Above half with a court decision; nobody is stopped by these. */
  allowed: readonly Allowed[];
  failed: boolean;
  /** Where and how often the run was refused because of them; each refusal takes the focus. */
  refused: { at: 'send' | 'lock'; count: number } | null;
  refresh: () => Promise<readonly SendingStop[] | null>;
  /** `calculatedAt` = the calculation that was refused. */
  refuse: (at: 'send' | 'lock', calculatedAt: string | null) => void;
}

/** Who stops this run from being sent. Asked once it was calculated, and again when it moves. */
export function useSendingStops({ id, status, calculated_at, needs_recalculation }: PayrollRun): LoadedStops {
  const client = useApiClient();
  const [items, setItems] = useState<readonly SendingStop[] | null>(null);
  const [allowed, setAllowed] = useState<readonly Allowed[]>([]);
  const [failed, setFailed] = useState(false);
  const [refusal, setRefused] = useState<{ at: 'send' | 'lock'; count: number; calculatedAt: string | null } | null>(null);
  const turn = useRef(0);
  const calculated = calculated_at !== null;
  const refresh = useCallback(async () => {
    turn.current += 1;
    const mine = turn.current;
    const outcome = await callApi(() => payrollApi.sendingStops(client, id));
    if (mine === turn.current) {
      setFailed(!outcome.ok);
      setItems(outcome.ok ? outcome.data.items : null);
      setAllowed(outcome.ok ? (outcome.data.allowed_by_court ?? []) : []);
    }
    return outcome.ok ? outcome.data.items : null;
  }, [client, id]);
  useEffect(() => {
    if (calculated) void refresh();
    else {
      setItems([]);
      setAllowed([]);
      setFailed(false);
    }
    return () => {
      turn.current += 1;
    };
  }, [refresh, calculated, status, calculated_at, needs_recalculation]);
  // Nobody stops it any more: whoever stops it later was not the reason of that refusal.
  const nobody = items?.length === 0;
  useEffect(() => {
    if (nobody) setRefused(null);
  }, [nobody]);
  const refuse = useCallback((at: 'send' | 'lock', calculatedAt: string | null) => setRefused((prev) => ({ at, count: (prev?.count ?? 0) + 1, calculatedAt })), []);
  // Calculated again: the refusal was about the old numbers.
  const refused = refusal && !calculatedSince({ calculated_at }, refusal.calculatedAt) ? refusal : null;
  return { items, allowed, failed, refused, refresh, refuse };
}

interface StopsProps {
  run: PayrollRun;
  /** The entries of the run. */
  entries: readonly RunEntry[];
  editable: boolean;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  onDeleted: (entry: RunEntry) => void;
  /** Somebody else changed an entry or the run: both are read again. */
  onStale: () => void;
  /** Splits and moves left half-way: their entries are finished there, not split again here. */
  halves?: LoadedHalves;
}

type Open =
  | { what: 'move'; stop: SendingStop; entry: StopEntry }
  | { what: 'consent'; stop: SendingStop; entry: StopEntry }
  | { what: 'delete'; stop: SendingStop; entry: StopEntry }
  | { what: 'court'; stop: SendingStop };

const stoppedPeople = (items: readonly SendingStop[]) => new Set(items.map((stop) => stop.employee.id)).size;

/** On the page: that the run cannot be sent, and the way to the people who stop it. A refusal takes the focus here. */
export function SendingStopsLine({ stops, run, onOpen }: { stops: LoadedStops; run: Pick<PayrollRun, 'status'>; onOpen: () => void }) {
  const { t } = usePayrollTranslation();
  const { items, refused, failed, refresh } = stops;
  const people = stoppedPeople(items ?? []);
  const unknown = failed && run.status === 'CALCULATED';
  if (people === 0 && !unknown) return null;
  return (
    <RunLine
      tone={unknown && !refused ? 'warning' : 'stop'}
      turn={refused?.count}
      actions={
        unknown ? (
          <LineButton onClick={() => void refresh()}>{t('approval.retry')}</LineButton>
        ) : (
          <LineButton dialog onClick={onOpen}>
            {t('runPage.line.people')}
          </LineButton>
        )
      }
    >
      <span className="font-semibold">
        {t(refused?.at === 'lock' ? 'lock.refusedTitle' : refused ? 'send.refusedTitle' : unknown ? 'stops.unknownTitle' : 'stops.title')}
        {refused || unknown ? null : '.'}
      </span>{' '}
      {unknown ? t('stops.unknown') : t('runPage.line.stops', { count: people })}
    </RunLine>
  );
}

/** In its panel: each person who stops the run from being sent, why, how much, and each way to repair it. */
export function SendingStops({ stops, ...props }: StopsProps & { stops: LoadedStops }) {
  const { t } = usePayrollTranslation();
  const [said, setSaid] = useState<string | null>(null);
  const list = stops.items ?? [];
  // After the new calculation the message about the last step is history.
  useEffect(() => setSaid(null), [props.run.calculated_at]);
  return (
    <div className="flex flex-col gap-3">
      <Notice text={said} />
      <p className="text-sm">{list.length === 0 ? t('runPage.line.noStops') : t(stops.refused?.at === 'lock' ? 'stops.lockLead' : 'stops.lead', { count: stoppedPeople(list) })}</p>
      {list.length > 0 && props.run.needs_recalculation ? <InlineMessage tone="info">{t('stops.recalculate')}</InlineMessage> : null}
      {list.length > 0 ? (
        <List
          {...props}
          items={list}
          onSaid={(text) => {
            setSaid(text);
            void stops.refresh();
          }}
        />
      ) : null}
    </div>
  );
}

function List({ run, entries, editable, onEdited, onDeleted, onStale, halves, items, onSaid }: StopsProps & { items: readonly SendingStop[]; onSaid: (text: string | null) => void }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const lineLabel = useLineLabel();
  // A court decision moves money as well: it needs the managing right on top of the amounts one (s775-1).
  // Both for the whole company: a role in the pay group records none.
  const { can } = usePermissions();
  const mayCourt = editable && can(PERMISSION.payrollRunManage) && can(PERMISSION.payrollRunEditAmounts);
  const [open, setOpen] = useState<Open | null>(null);
  const nameOf = ({ employee }: SendingStop) => pick(employee.full_name_ar, employee.full_name_en);
  const labelOf = (entry: StopEntry) => lineLabel(entry);
  const close = () => setOpen(null);
  /** The stored entry behind the stop: its version and note. Gone meanwhile = nothing to open. */
  const stored = open && open.what !== 'court' ? entries.find((entry) => entry.id === open.entry.entry_id) : undefined;
  const stale = () => {
    onStale();
    onSaid(null);
  };
  return (
    <>
      <ul className="divide-y divide-border rounded-card border border-border bg-card">
        {items.map((stop) => (
          <li key={`${stop.employee.id}-${stop.code}`} className="flex flex-col gap-3 p-4 text-sm">
            <h3 className="font-semibold">
              {nameOf(stop)} <bdi dir="ltr" className="font-mono text-xs font-normal text-muted-foreground">{stop.employee.employee_code}</bdi>
            </h3>
            {stop.code === 'CONTRACT_ENDED' ? (
              <ContractEnded stop={stop} />
            ) : stop.code === 'FORMULA_STOPPED' ? (
              <FormulaStopped stop={stop} reopened={(run.reopen_count ?? 0) > 0} />
            ) : (
              <>
                {stop.code === 'DEDUCTIONS_OVER_HALF' ? <OverHalf stop={stop} /> : <p>{t('stops.consent')}</p>}
                <ul className="flex flex-col gap-3">
                  {stop.entries.map((entry) => (
                    <li key={entry.entry_id} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 rounded-input border border-border p-3">
                      <p className="min-w-0 wrap-anywhere">
                        <span className="font-medium">{labelOf(entry)}</span>
                        {entry.days ? ` · ${t('payslip.days', { count: entry.days })}` : null}
                        {' · '}
                        <Sar halalas={entry.amount} unit />
                      </p>
                      {editable ? (
                        <div className="flex flex-wrap gap-2">
                          {stop.code === 'CONSENT_MISSING' ? (
                            <>
                              <Act label={t('consent.open')} of={`${labelOf(entry)}, ${nameOf(stop)}`} onClick={() => setOpen({ what: 'consent', stop, entry })} />
                              <Act label={t('entries.remove')} of={`${labelOf(entry)}, ${nameOf(stop)}`} onClick={() => setOpen({ what: 'delete', stop, entry })} />
                            </>
                          ) : halves?.found.some((half) => half.entry.id === entry.entry_id) ? (
                            <p className="text-muted-foreground">{t('move.halfHere')}</p>
                          ) : entry.can_split || entry.can_move ? (
                            <Act
                              label={t(entry.can_split ? 'move.openSplit' : 'move.open')}
                              of={`${labelOf(entry)}, ${nameOf(stop)}`}
                              onClick={() => setOpen({ what: 'move', stop, entry })}
                            />
                          ) : null}
                        </div>
                      ) : null}
                    </li>
                  ))}
                </ul>
                {stop.code === 'DEDUCTIONS_OVER_HALF' && mayCourt ? (
                  <p>
                    {t('stops.court')}{' '}
                    <button type="button" className="inline-flex min-h-11 items-center text-primary underline underline-offset-4 sm:min-h-0" onClick={() => setOpen({ what: 'court', stop })}>
                      {t('court.add')} <span className="sr-only">({nameOf(stop)})</span>
                    </button>
                  </p>
                ) : null}
              </>
            )}
          </li>
        ))}
      </ul>
      {editable ? null : <p className="mt-2 text-sm text-muted-foreground">{t('stops.who')}</p>}
      {open && open.what !== 'court' && !stored ? (
        <InlineMessage tone="warning" role="alert" className="mt-3">
          <p>{t('stops.entryGone')}</p>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="mt-2 max-md:h-11"
            onClick={() => {
              close();
              stale();
            }}
          >
            {t('approval.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {open?.what === 'move' && stored ? (
        <MoveEntryDialog
          run={run}
          entry={stored}
          stop={open.entry}
          overBy={open.stop.over_by ?? 0}
          label={labelOf(open.entry)}
          onClose={(half) => {
            close();
            if (half) onSaid(t('move.leftHalf', { name: labelOf(open.entry) }));
            // Also when the first step's answer was lost: the later months show whether it was saved (q546-1).
            halves?.check();
          }}
          onEdited={onEdited}
          onDeleted={onDeleted}
          onStale={onStale}
          onUndone={halves?.forget}
          onDone={(text) => {
            close();
            onSaid(text);
            halves?.check();
          }}
        />
      ) : null}
      {open?.what === 'consent' && stored ? (
        <EntryConsentDialog
          run={run}
          entry={stored}
          name={nameOf(open.stop)}
          onClose={close}
          onRefused={stale}
          onSaved={(before, after) => {
            close();
            onEdited(before, after);
            onSaid(t('consent.saved'));
          }}
        />
      ) : null}
      {open?.what === 'delete' && stored ? (
        <DeleteEntryDialog
          entry={stored}
          name={nameOf(open.stop)}
          month={run.month}
          onClose={close}
          onRefused={stale}
          onDeleted={() => {
            close();
            onDeleted(stored);
            onSaid(t('saved.deleted'));
          }}
        />
      ) : null}
      {open?.what === 'court' ? (
        <CourtDecisionDialog
          employeeId={open.stop.employee.id}
          name={nameOf(open.stop)}
          onClose={close}
          onSaved={() => {
            close();
            onSaid(t('court.saved'));
          }}
        />
      ) : null}
    </>
  );
}

function Act({ label, of, onClick }: { label: string; of: string; onClick: () => void }) {
  return (
    <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={onClick}>
      {label} <span className="sr-only">({of})</span>
    </Button>
  );
}

function OverHalf({ stop }: { stop: SendingStop }) {
  const { t } = usePayrollTranslation();
  const sum = (label: string, halalas: number | null, strong = false) => (
    <div>
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className={strong ? 'font-semibold text-danger-fg' : 'font-semibold'}>
        <Sar halalas={halalas ?? 0} unit />
      </dd>
    </div>
  );
  return (
    <>
      <p>{t('stops.overHalf')}</p>
      <dl className="grid grid-cols-1 gap-x-6 gap-y-2 sm:grid-cols-3">
        {sum(t('stops.taken'), stop.amount)}
        {sum(t('stops.limit'), stop.limit)}
        {sum(t('stops.overBy'), stop.over_by, true)}
      </dl>
      {stop.entries.length > 0 ? <p>{t('stops.repair')}</p> : <p>{t('stops.noEntries')}</p>}
    </>
  );
}

/** A reopened run keeps the formula it was approved with: changing it does not help there. */
function FormulaStopped({ stop, reopened }: { stop: SendingStop; reopened: boolean }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  return (
    <>
      <p>{t(reopened ? 'stops.formulaReopened' : 'stops.formula')}</p>
      <FormulaStops stops={stop.formula_stops ?? []} />
      {can(PERMISSION.payrollComponentManage) && !reopened ? (
        <p>
          <Link href="/admin/settings/pay-components?tab=allowances" className="inline-flex min-h-11 items-center text-primary underline underline-offset-4 sm:min-h-0">
            {t('stops.openFormula')}
          </Link>
        </p>
      ) : null}
    </>
  );
}

/** Renew, or his last day. What Art. 37 means for a non-Saudi is for HR to decide. */
function ContractEnded({ stop }: { stop: SendingStop }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const { can } = usePermissions();
  const { id } = stop.employee;
  const link = 'inline-flex min-h-11 items-center text-primary underline underline-offset-4 sm:min-h-0';
  return (
    <>
      <p>{t('stops.contractEnded', { date: stop.contract_ended_on ? dates.civil(stop.contract_ended_on) : '' })}</p>
      <ul className="flex list-disc flex-col gap-1 ps-5">
        <li>
          {t('stops.stayed')}{' '}
          {can(PERMISSION.employeeRead) ? (
            <Link href={PEOPLE_PATHS.employeeContract(id)} className={link}>
              {t('payMonth.fix.contract')}
            </Link>
          ) : null}
        </li>
        <li>
          {t('stops.left')}{' '}
          {can(PERMISSION.eosManage) ? (
            <Link href={`${EOS_PATHS.calculator}?employee=${encodeURIComponent(id)}`} className={link}>
              {t('stops.endService')}
            </Link>
          ) : null}
        </li>
      </ul>
      {stop.article_37 ? <InlineMessage tone="info">{t('stops.article37')}</InlineMessage> : null}
    </>
  );
}
