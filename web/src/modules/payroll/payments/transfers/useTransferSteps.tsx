import { BanIcon, CalendarIcon, CircleCheckIcon, DownloadIcon, EllipsisVerticalIcon, EyeIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { navigate } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { BankFileDialog } from '../../bankFile/BankFileDialog';
import { PAYROLL_PATHS } from '../../paths';
import { payrollApi } from '../../payrollApi';
import { formatSar } from '../../payrollModel';
import { useTransfersTranslation } from './useTransfersTranslation';
import { CancelTransferDialog, PayTransferDialog, TransferDayDialog } from './TransferDialogs';
import { type Transfer, type TransferResult, canDo } from './transfersModel';
import { usePersonName } from './transfersUi';

export type TransferStepKind = 'pay' | 'file' | 'day' | 'cancel';

/** The bank file of one transfer. Its run says the pay day, and is read for it. */
function TransferFile({ transfer: opened, onClose, onMade }: { transfer: Transfer; onClose: () => void; onMade: () => void }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [transfer, setTransfer] = useState(opened);
  /** Somebody may have made a file since the form was opened: the question names the day of that one. */
  async function readAgain() {
    const fresh = await callApi(() => payrollApi.transfer(client, opened.id));
    if (fresh.ok) setTransfer(fresh.data.transfer);
  }
  const { state, reload } = useApiLoad(() => payrollApi.getRun(client, transfer.run_id), [client, transfer.run_id]);
  if (state.status === 'ready')
    return (
      <BankFileDialog
        run={state.data}
        transfer={transfer}
        title={t('transfers.fileTitle', { number: transfer.number })}
        words={{
          leftOut: t('transfers.fileLeftOut'),
          nobody: t('transfers.fileNobody'),
          repeated: t('transfers.fileRepeated'),
          same: transfer.file_exported_at && transfer.file_value_date ? t('transfers.fileAgain.same', { at: dates.instant(transfer.file_exported_at), day: dates.civil(transfer.file_value_date) }) : null,
          sameKind: t('transfers.fileAgain.sameKind'),
          ask: transfer.file_value_date ? t('transfers.fileAgain.askDay', { day: dates.civil(transfer.file_value_date) }) : t('transfers.fileAgain.ask'),
          acknowledge: t('transfers.cancel.acknowledge'),
          tick: t('transfers.cancel.tick'),
        }}
        onClose={onClose}
        onMade={onMade}
        onAsked={() => void readAgain()}
      />
    );
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent closeLabel={t('bankFile.close')}>
        <DialogTitle>{t('transfers.file')}</DialogTitle>
        {state.status === 'loading' ? <LoadingState lines={3} /> : <ApiFailureState failure={state.failure} onRetry={reload} />}
      </DialogContent>
    </Dialog>
  );
}

/** What was done, as one sentence; who was left out is named. */
export function useDoneText() {
  const { t } = useTransfersTranslation();
  const nameOf = usePersonName();
  return (kind: 'prepared' | 'paid' | 'day' | 'cancelled', { transfer, left_out: leftOut }: TransferResult): string =>
    [
      t(`transfers.done.${kind}`, { number: transfer.number, n: transfer.people, amount: formatSar(transfer.amount) }),
      ...leftOut.map((person) => t('transfers.done.leftOut', { name: nameOf({ employee: person }) })),
    ].join(' ');
}

/**
 * The steps of a transfer that is there: the same menu and the same forms in the log, on its own page and in its block.
 * `onChanged` gets the answer and the sentence to show.
 */
export function useTransferSteps({ onChanged, onReread }: { onChanged: (result: TransferResult, done: string) => void; onReread: () => Promise<unknown> }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const doneText = useDoneText();
  const [open, setOpen] = useState<{ kind: TransferStepKind; transfer: Transfer } | null>(null);
  const close = () => setOpen(null);
  const saved = (kind: 'paid' | 'day' | 'cancelled') => (result: TransferResult) => {
    close();
    onChanged(result, doneText(kind, result));
  };
  // The form goes on with the transfer as it is now: saved again with the old version it would be refused every time.
  const reread = async () => {
    await onReread();
    const id = open?.transfer.id;
    if (!id) return;
    const fresh = await callApi(() => payrollApi.transfer(client, id));
    if (fresh.ok) setOpen((prev) => (prev?.transfer.id === id ? { ...prev, transfer: fresh.data.transfer } : prev));
  };
  const props = { onReread: reread, onClose: close };
  let dialog: ReactNode = null;
  if (open?.kind === 'pay') dialog = <PayTransferDialog {...props} transfer={open.transfer} onSaved={saved('paid')} />;
  if (open?.kind === 'day') dialog = <TransferDayDialog {...props} transfer={open.transfer} onSaved={saved('day')} />;
  if (open?.kind === 'cancel') dialog = <CancelTransferDialog {...props} transfers={[open.transfer]} onSaved={saved('cancelled')} />;
  if (open?.kind === 'file') dialog = <TransferFile transfer={open.transfer} onClose={close} onMade={() => void onReread()} />;
  return {
    start: (kind: TransferStepKind, transfer: Transfer) => setOpen({ kind, transfer }),
    dialog,
    /** The ⋮ of a transfer. `page`: with the way to its own page. */
    menu: (transfer: Transfer, { page = true }: { page?: boolean } = {}) => (
      <TransferMenu transfer={transfer} page={page} label={t('transfers.menu', { number: transfer.number })} onStep={(kind) => setOpen({ kind, transfer })} />
    ),
  };
}

const STEPS = [
  { kind: 'pay', action: 'PAY', icon: CircleCheckIcon },
  { kind: 'file', action: 'EXPORT', icon: DownloadIcon },
  { kind: 'day', action: 'CHANGE_DAY', icon: CalendarIcon },
] as const;

function TransferMenu({ transfer, page, label, onStep }: { transfer: Transfer; page: boolean; label: string; onStep: (kind: TransferStepKind) => void }) {
  const { t } = useTransfersTranslation();
  const trigger = useRef<HTMLButtonElement>(null);
  const chosen = useRef<TransferStepKind | null>(null);
  const steps = STEPS.filter(({ action }) => canDo(transfer, action));
  const mayCancel = canDo(transfer, 'CANCEL');
  if (!page && steps.length === 0 && !mayCancel) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button ref={trigger} type="button" variant="ghost" size="icon" className="size-8 shrink-0 max-md:size-11" aria-label={label}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        // A form opens once the menu is gone: the focus returns to the button later, not to an entry that is no more.
        onCloseAutoFocus={(event) => {
          const kind = chosen.current;
          if (!kind) return;
          chosen.current = null;
          event.preventDefault();
          trigger.current?.focus();
          onStep(kind);
        }}
      >
        {page ? (
          <DropdownMenuItem onSelect={() => navigate(PAYROLL_PATHS.transfer(transfer.id))}>
            <EyeIcon aria-hidden="true" />
            {t('transfers.open')}
          </DropdownMenuItem>
        ) : null}
        {steps.map(({ kind, icon: Icon }) => (
          <DropdownMenuItem key={kind} onSelect={() => (chosen.current = kind)}>
            <Icon aria-hidden="true" />
            {t(`transfers.step.${kind}`)}
          </DropdownMenuItem>
        ))}
        {mayCancel ? (
          <>
            {page || steps.length > 0 ? <DropdownMenuSeparator /> : null}
            <DropdownMenuItem className="text-danger-fg" onSelect={() => (chosen.current = 'cancel')}>
              <BanIcon aria-hidden="true" />
              {t('transfers.step.cancel')}
            </DropdownMenuItem>
          </>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
