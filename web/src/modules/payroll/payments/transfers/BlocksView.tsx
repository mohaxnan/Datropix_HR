import { BanknoteIcon, ClockIcon, TriangleAlertIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import '@/modules/payroll/words/run';
import { useMayOpen, useRunRights } from '../../groupRights';
import { PAYROLL_PATHS } from '../../paths';
import { payrollApi } from '../../payrollApi';
import type { PayrollRun } from '../../payrollTypes';
import { Sar } from '../../payrollUi';
import { useTransfersTranslation } from './useTransfersTranslation';
import { AgainstUnknown, useAgainst } from './Against';
import { BlockCard, type BlockStep } from './BlockCard';
import { ChoosePeople } from './ChoosePeople';
import { CancelTransferDialog, PayPeopleDialog, PrepareDialog, TransferChoice } from './TransferDialogs';
import {
  type BlockPerson, type PaymentProblem, type PaymentWay, type RunPaymentBlocks, type Transfer, type TransferResult, payableOf, problemsOf, readChoose, transferSearch, withAction,
} from './transfersModel';
import { usePersonName } from './transfersUi';
import { useDoneText, useTransferSteps } from './useTransferSteps';

/** The payment page of a locked run: its salaries in blocks by way of payment (T-0261 S1). */
export function BlocksView({ run }: { run: PayrollRun }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payrollApi.paymentBlocks(client, run.id), [client, run.id]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  // Nobody is called unpaid in a month that nobody followed.
  if (state.data.state === 'NOT_TRACKED') {
    return (
      <InlineMessage tone="info" role="status">
        {t('payments.notTracked')}
      </InlineMessage>
    );
  }
  return (
    <Blocks
      run={run}
      page={state.data}
      onPage={setData}
      onReread={async () => {
        const fresh = await callApi(() => payrollApi.paymentBlocks(client, run.id));
        if (fresh.ok) setData(fresh.data);
      }}
    />
  );
}

type Open =
  | { what: 'pay' | 'prepare' | 'prepareForFile'; way: PaymentWay; ids: readonly string[] }
  | { what: 'cancel' | 'whichFile'; way: PaymentWay };

function Blocks({ run, page, onPage, onReread }: { run: PayrollRun; page: RunPaymentBlocks; onPage: (next: RunPaymentBlocks) => void; onReread: () => Promise<void> }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const may = useRunRights(run);
  const against = useAgainst();
  const doneText = useDoneText();
  const choosing = readChoose(useLocationSearch());
  const [open, setOpen] = useState<Open | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [noExcel, setNoExcel] = useState<ApiFailure | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);

  function say(text: string) {
    setDone(text);
    requestAnimationFrame(() => doneRef.current?.focus());
  }
  function changed(result: TransferResult, text: string) {
    onPage(result.page);
    say(text);
  }
  async function excel(way: PaymentWay) {
    const outcome = await callApi<unknown>(() => payrollApi.paymentBlockXlsx(client, run.id, way));
    if (!outcome.ok) return setNoExcel(outcome.failure);
    saveBlob(`salaries-${run.month}-${way.toLowerCase().replace('_', '-')}.xlsx`, outcome.data as Blob);
    say(t('transfers.excel.done', { way: t(`transfers.way.${way}`) }));
  }
  const steps = useTransferSteps({ onChanged: changed, onReread });

  function saved(kind: 'prepared' | 'paid' | 'cancelled', thenFile = false) {
    return (result: TransferResult) => {
      setOpen(null);
      if (choosing) navigate(PAYROLL_PATHS.payments(run.id), { replace: true });
      changed(result, doneText(kind, result));
      if (thenFile && result.transfer.allowed_actions.includes('EXPORT')) steps.start('file', result.transfer);
    };
  }

  function step(way: PaymentWay, what: BlockStep) {
    const block = page.blocks.find((one) => one.way === way)!;
    setDone(null);
    setNoExcel(null);
    if (what === 'excel') void excel(way);
    else if (what === 'cancel') setOpen({ what, way });
    else if (what === 'bankFile') {
      const files = withAction(block.transfers, 'EXPORT');
      if (files.length === 1) steps.start('file', files[0]!);
      else setOpen(files.length > 1 ? { what: 'whichFile', way } : { what: 'prepareForFile', way, ids: payableOf(block).map((person) => person.payslip_id) });
    } else setOpen({ what, way, ids: payableOf(block).map((person) => person.payslip_id) });
  }

  // The form follows the page behind it: whoever was paid meanwhile is no longer in it.
  const block = open ? page.blocks.find((one) => one.way === open.way) : undefined;
  const people: BlockPerson[] = open && 'ids' in open && block ? payableOf(block).filter((person) => open.ids.includes(person.payslip_id)) : [];
  const props = { onReread, onClose: () => setOpen(null) };
  const chosenBlock = choosing ? page.blocks.find((one) => one.way === choosing) : undefined;

  return (
    <>
      <div ref={doneRef} tabIndex={-1} role="status" className="outline-none">
        {done ? (
          <InlineMessage tone="success" className="mb-4">
            {done}
          </InlineMessage>
        ) : null}
      </div>
      {choosing ? (
        chosenBlock?.may_transfer ? (
          <ChoosePeople
            run={run}
            block={chosenBlock}
            onStep={(what, chosen) => {
              setDone(null);
              setOpen({ what, way: choosing, ids: chosen.map((person) => person.payslip_id) });
            }}
          />
        ) : (
          <InlineMessage tone="info" role="status">
            <p>{t('transfers.choose.none')}</p>
            <Link href={PAYROLL_PATHS.payments(run.id)} className="font-medium underline underline-offset-4">
              {t('transfers.choose.back')}
            </Link>
          </InlineMessage>
        )
      ) : (
        <>
          <div className="mb-4 flex flex-wrap items-center justify-between gap-x-6 gap-y-2 text-sm">
            <p>{t('payments.lead')}</p>
            <Button asChild variant="outline" className="max-md:h-11">
              <Link href={PAYROLL_PATHS.transfers(transferSearch({ run: run.id }))}>
                <ClockIcon aria-hidden="true" />
                {t('transfers.ofRun')}
              </Link>
            </Button>
          </div>
          {noExcel ? (
            <div className="mb-4">
              <p className="mb-1 text-sm font-semibold">{t('transfers.excel.failed')}</p>
              <SaveFailureMessage failure={noExcel} />
            </div>
          ) : null}
          <Denied run={run} page={page} />
          <Problems page={page} />
          <AgainstUnknown against={against} className="mb-4" />
          {page.blocks.length === 0 ? (
            <EmptyState icon={BanknoteIcon} title={t('transfers.noBlocks')} />
          ) : (
            <div className="flex flex-col gap-4">
              {page.blocks.map((one) => (
                <BlockCard key={one.way} runId={run.id} block={one} owing={against.of(one.people.filter((person) => person.status === 'DUE'))} mayPay={may('RECORD_PAYMENTS')} mayExport={may('EXPORT')} onStep={(what) => step(one.way, what)} onTransfer={steps.start} />
              ))}
            </div>
          )}
          <ToNet page={page} />
        </>
      )}
      {open?.what === 'pay' ? <PayPeopleDialog {...props} run={run} way={open.way} people={people} onSaved={saved('paid')} /> : null}
      {open?.what === 'prepare' || open?.what === 'prepareForFile' ? (
        <PrepareDialog {...props} run={run} way={open.way} people={people} forFile={open.what === 'prepareForFile'} onSaved={saved('prepared', open.what === 'prepareForFile')} />
      ) : null}
      {open?.what === 'cancel' && block ? <CancelTransferDialog {...props} transfers={withAction(block.transfers, 'CANCEL')} onSaved={saved('cancelled')} /> : null}
      {open?.what === 'whichFile' && block ? (
        <WhichFile
          transfers={withAction(block.transfers, 'EXPORT')}
          onClose={() => setOpen(null)}
          onPick={(transfer) => {
            setOpen(null);
            steps.start('file', transfer);
          }}
        />
      ) : null}
      {steps.dialog}
    </>
  );
}

/** Each bank file is of one transfer: which one. */
function WhichFile({ transfers, onClose, onPick }: { transfers: readonly Transfer[]; onClose: () => void; onPick: (transfer: Transfer) => void }) {
  const { t } = useTransfersTranslation();
  const [chosen, setChosen] = useState(transfers[0]?.id ?? '');
  return (
    <FormDialog
      title={t('transfers.file')}
      saving={false}
      failure={null}
      hasErrors={false}
      onClose={onClose}
      onSubmit={() => {
        const transfer = transfers.find(({ id }) => id === chosen);
        if (transfer) onPick(transfer);
        return false;
      }}
      submitLabel={t('transfers.fileNext')}
    >
      <TransferChoice transfers={transfers} value={chosen} onChange={setChosen} legend={t('transfers.fileWhich')} />
    </FormDialog>
  );
}

/** Recorded as paid, and the employee says that nothing arrived: HR must act, before anything else. */
function Denied({ run, page }: { run: PayrollRun; page: RunPaymentBlocks }) {
  const { t } = useTransfersTranslation();
  const count = page.blocks.reduce((sum, { not_received: denied }) => sum + denied.people, 0);
  if (count === 0) return null;
  return (
    <InlineMessage tone="danger" role="status" className="mb-4">
      <p className="font-semibold">
        {t('payments.denied.title', { count })} <Sar halalas={page.blocks.reduce((sum, { not_received: denied }) => sum + denied.amount, 0)} unit />
      </p>
      <Button asChild size="sm" variant="outline" className="mt-2 max-md:h-11">
        <Link href={PAYROLL_PATHS.payments(run.id, 'denied')}>{t('payments.denied.open')}</Link>
      </Button>
    </InlineMessage>
  );
}

const fixOf = (kind: PaymentProblem, employeeId: string): string => (kind === 'NO_ID_NUMBER' ? PEOPLE_PATHS.editEmployee(employeeId, 'id_number') : PEOPLE_PATHS.employeePay(employeeId));
/** Names shown before "show all". */
const FEW = 5;

/** What is missing before somebody can be paid, by kind, each name leading to the place where it is put right. */
function Problems({ page }: { page: RunPaymentBlocks }) {
  const { t } = useTransfersTranslation();
  const mayOpen = useMayOpen();
  const nameOf = usePersonName();
  const [whole, setWhole] = useState<ReadonlySet<PaymentProblem>>(new Set());
  const problems = problemsOf(page);
  if (problems.length === 0) return null;
  return (
    <section aria-labelledby="payment-problems" className="mb-4 flex flex-col gap-3 rounded-card border border-warning-border bg-warning-bg p-4 text-sm">
      <h2 id="payment-problems" className="flex items-center gap-2 font-semibold text-warning-fg">
        <TriangleAlertIcon className="size-5 shrink-0" aria-hidden="true" />
        {t('transfers.problem.title')}
      </h2>
      <ul className="flex flex-col gap-3">
        {problems.map(({ kind, people }) => {
          const shown = whole.has(kind) ? people : people.slice(0, FEW);
          return (
            <li key={kind} data-problem={kind}>
              <p>
                <span className="font-medium">{t(`transfers.problem.${kind}.title`)}</span> ({people.length}). {t(`transfers.problem.${kind}.text`)}
              </p>
              <ul className="mt-1 flex flex-wrap gap-x-4 gap-y-1">
                {shown.map((person) => {
                  const href = fixOf(kind, person.employee.employee_id);
                  return (
                    <li key={person.payslip_id}>
                      {mayOpen(href) ? (
                        <Link href={href} className="underline underline-offset-4 max-md:inline-flex max-md:min-h-11 max-md:items-center">
                          {nameOf(person)}
                        </Link>
                      ) : (
                        nameOf(person)
                      )}
                    </li>
                  );
                })}
                {shown.length < people.length ? (
                  <li>
                    <Button type="button" size="sm" variant="ghost" className="max-md:h-11" onClick={() => setWhole((prev) => new Set([...prev, kind]))}>
                      {t('transfers.problem.all', { n: people.length })}
                    </Button>
                  </li>
                ) : null}
              </ul>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** How the blocks lead to the net of the run; without anything between them they are the net, and nothing is said. */
function ToNet({ page }: { page: RunPaymentBlocks }) {
  const { t } = useTransfersTranslation();
  const { blocks, net_total: net, below_zero: below, with_later: later, earlier } = page.totals;
  const between = [
    { key: 'below', sum: below, amount: -below.amount },
    { key: 'later', sum: later, amount: -later.amount },
    { key: 'earlier', sum: earlier, amount: earlier.amount },
  ].filter(({ sum }) => sum.people > 0);
  if (between.length === 0) return null;
  return (
    <section aria-labelledby="blocks-to-net" className="mt-4 rounded-card border border-border bg-card p-4 text-sm">
      <h2 id="blocks-to-net" className="mb-2 font-semibold">
        {t('transfers.net.title')}
      </h2>
      <dl className="flex max-w-xl flex-col gap-1">
        {[
          { key: 'net', text: t('transfers.net.net'), amount: net, strong: false },
          ...between.map(({ key, sum, amount }) => ({ key, text: t(`transfers.net.${key}`, { n: sum.people }), amount, strong: false })),
          { key: 'blocks', text: t('transfers.net.blocks'), amount: blocks.amount, strong: true },
        ].map(({ key, text, amount, strong }) => (
          <div key={key} className={strong ? 'flex justify-between gap-4 border-t border-border pt-1 font-semibold' : 'flex justify-between gap-4'}>
            <dt>{text}</dt>
            <dd>
              <Sar halalas={amount} signed={!strong && key !== 'net'} />
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
