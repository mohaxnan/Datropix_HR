import { ArrowLeftRightIcon, BanIcon, CheckCheckIcon, DownloadIcon, EllipsisVerticalIcon, FileSpreadsheetIcon, HourglassIcon, type LucideIcon, UsersIcon } from 'lucide-react';
import { Fragment, type ReactNode, useId, useRef } from 'react';
import { Link, navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CASH_EXEMPTION_PATH } from '../../bankFile/bankFileModel';
import { PAYROLL_PATHS } from '../../paths';
import { Sar } from '../../payrollUi';
import { useTransfersTranslation } from './useTransfersTranslation';
import { BLOCK_MENU, type BlockEntry, FILE_WAYS, LINE_BEFORE, WAY_ICON, showsRing } from './blockLayout';
import { type Owing, type RunPaymentBlock, type Transfer, canDo, inRest, ownInFile, paidPercent, payableOf, transferSearch, withAction } from './transfersModel';
import { AgainstList } from './Against';
import { BlockBadge } from './transfersUi';
import type { TransferStepKind } from './useTransferSteps';

const ENTRY_ICON: Record<BlockEntry, LucideIcon> = { choose: UsersIcon, prepare: HourglassIcon, bankFile: DownloadIcon, excel: FileSpreadsheetIcon, track: ArrowLeftRightIcon, cancel: BanIcon };

/** What a block asks of the page around it; everything else of the menu is a link. */
export type BlockStep = 'pay' | 'prepare' | 'bankFile' | 'excel' | 'cancel';

/**
 * The salaries of a run that are paid one way: how many, how much, what is left, and what can be done now. `mayPay`: the
 * reader may record payments of this run; whoever may not sees the same numbers without a button.
 */
export function BlockCard({
  runId,
  block,
  owing,
  mayPay,
  mayExport,
  onStep,
  onTransfer,
}: {
  runId: string;
  block: RunPaymentBlock;
  /** Open corrections against those of the block who are not paid yet. */
  owing: readonly Owing[];
  mayPay: boolean;
  mayExport: boolean;
  onStep: (step: BlockStep) => void;
  onTransfer: (kind: TransferStepKind, transfer: Transfer) => void;
}) {
  const { t } = useTransfersTranslation();
  const heading = useId();
  const Icon = WAY_ICON[block.way] ?? WAY_ICON.DIRECT;
  const percent = paidPercent(block);
  const payable = payableOf(block);
  const prepared = block.transfers.filter(({ state }) => state === 'PREPARED');
  const track = PAYROLL_PATHS.transfers(transferSearch({ run: runId, way: block.way }));
  const hasLog = block.transfers.length > 0;
  const shown: Record<BlockEntry, boolean> = {
    choose: block.may_transfer,
    prepare: block.may_transfer,
    bankFile: withAction(block.transfers, 'EXPORT').length > 0 || (block.may_transfer && mayExport && FILE_WAYS.has(block.way)),
    excel: mayExport && block.to_pay.people > 0,
    track: hasLog,
    cancel: withAction(block.transfers, 'CANCEL').length > 0,
  };
  const everybody = payable.length === block.to_pay.people;
  return (
    <section aria-labelledby={heading} data-way={block.way} className="rounded-card border border-border bg-card p-5 text-sm">
      <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-4">
        <div className="flex min-w-0 items-center gap-3">
          <span className="flex size-11 shrink-0 items-center justify-center rounded-input bg-muted text-muted-foreground">
            <Icon className="size-5" aria-hidden="true" />
          </span>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
              <h2 id={heading} className="text-base font-semibold">
                {t(`transfers.way.${block.way}`)}
              </h2>
              <BlockBadge state={block.state} />
            </div>
            <p className="text-muted-foreground">
              {t('hs.count', { count: block.to_pay.people })} · {t(`transfers.wayAbout.${block.way}`)}
            </p>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-3 max-sm:w-full">
          <p className="me-2 max-sm:me-0 max-sm:w-full">
            <span className="block text-muted-foreground">{t('transfers.total')}</span>
            <span className="block text-lg font-bold">
              <Sar halalas={block.to_pay.amount} unit />
            </span>
          </p>
          {block.may_transfer ? (
            <Button type="button" className="max-md:h-11 max-sm:flex-1" onClick={() => onStep('pay')}>
              <CheckCheckIcon aria-hidden="true" />
              {everybody ? t('transfers.pay.open') : t('transfers.pay.openRest', { n: payable.length })}
            </Button>
          ) : block.state === 'PAID' && hasLog ? (
            <Button asChild variant="outline" className="max-md:h-11 max-sm:flex-1">
              <Link href={track}>
                <ArrowLeftRightIcon aria-hidden="true" />
                {t('transfers.entry.track')}
              </Link>
            </Button>
          ) : null}
          <BlockMenu
            label={t('transfers.blockMenu', { way: t(`transfers.way.${block.way}`) })}
            entries={BLOCK_MENU.filter((entry) => shown[entry])}
            onChoose={(entry) => {
              if (entry === 'choose') navigate(PAYROLL_PATHS.choosePeople(runId, block.way));
              else if (entry === 'track') navigate(track);
              else onStep(entry);
            }}
          />
        </div>
      </div>
      {block.state === 'NOT_PAID' ? null : <LeftToPay block={block} percent={percent} />}
      <AgainstList items={owing} links className="mt-4" />
      {mayPay ? <WhyNoButton block={block} others={payable.length} /> : null}
      {prepared.length > 0 ? (
        <ul aria-label={t('transfers.preparedList')} className="mt-4 flex flex-col divide-y divide-border border-t border-border">
          {prepared.map((transfer) => (
            <PreparedRow key={transfer.id} transfer={transfer} onStep={(kind) => onTransfer(kind, transfer)} />
          ))}
        </ul>
      ) : null}
    </section>
  );
}

/** What is left of a block that is partly paid, and who says that nothing arrived. */
function LeftToPay({ block, percent }: { block: RunPaymentBlock; percent: number }) {
  const { t } = useTransfersTranslation();
  const people = block.rest.people + block.prepared.people;
  return (
    <div className="mt-4 flex flex-wrap items-center gap-x-8 gap-y-3 empty:hidden">
      {people > 0 ? (
        <dl className="flex flex-wrap gap-x-8 gap-y-3">
          <div>
            <dt className="text-muted-foreground">{t('transfers.leftPeople')}</dt>
            <dd className="text-base font-semibold">{t('hs.count', { count: people })}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t('transfers.leftAmount')}</dt>
            <dd className="text-base font-semibold">
              <Sar halalas={block.rest.amount + block.prepared.amount} unit />
            </dd>
          </div>
        </dl>
      ) : null}
      {showsRing(percent) ? <Ring percent={percent} /> : null}
      {block.not_received.people > 0 ? (
        <p className="text-danger-fg">
          {t('payments.deniedLeft', { n: block.not_received.people })} · <Sar halalas={block.not_received.amount} unit />
        </p>
      ) : null}
    </div>
  );
}

const RADIUS = 20;
const ROUND = 2 * Math.PI * RADIUS;

/** The paid part as a ring, with its number inside. */
function Ring({ percent }: { percent: number }) {
  const { t } = useTransfersTranslation();
  return (
    <svg viewBox="0 0 48 48" className="size-14" role="img" aria-label={t('transfers.ring', { percent })}>
      <circle cx="24" cy="24" r={RADIUS} fill="none" strokeWidth="5" className="stroke-muted" />
      <circle cx="24" cy="24" r={RADIUS} fill="none" strokeWidth="5" strokeLinecap="round" strokeDasharray={`${(percent / 100) * ROUND} ${ROUND}`} transform="rotate(-90 24 24)" className="stroke-success-fg" />
      <text x="24" y="28" textAnchor="middle" className="fill-foreground text-xs font-semibold" aria-hidden="true">
        {percent}%
      </text>
    </svg>
  );
}

/** Somebody is left and there is no button: why. */
function WhyNoButton({ block, others }: { block: RunPaymentBlock; others: number }) {
  const { t } = useTransfersTranslation();
  const maySettings = usePermissions().can(PERMISSION.settingsRead);
  if (block.may_transfer) return null;
  let text: ReactNode = null;
  if (block.way === 'NO_WAY' && block.rest.people > 0) text = t('transfers.why.NO_WAY');
  else if (others === 0 && block.people.some((person) => inRest(person) && person.is_own)) text = t('transfers.why.own');
  else if (block.way === 'CASH' && others > 0) {
    text = (
      <>
        {t('transfers.refused.CASH_NOT_EXEMPT')}{' '}
        {maySettings ? (
          <Link href={CASH_EXEMPTION_PATH} className="font-medium underline underline-offset-4">
            {t('payments.toExemption')}
          </Link>
        ) : null}
      </>
    );
  }
  return text ? <p className="mt-4 text-muted-foreground">{text}</p> : null;
}

/** A transfer that waits: its number leads to its page, its steps stand beside it. */
function PreparedRow({ transfer, onStep }: { transfer: Transfer; onStep: (kind: TransferStepKind) => void }) {
  const { t } = useTransfersTranslation();
  const dates = useDateFormatters();
  const number = t('transfers.number', { number: transfer.number });
  return (
    <li className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 py-3 last:pb-0">
      <p className="min-w-0">
        <Link href={PAYROLL_PATHS.transfer(transfer.id)} className="font-medium text-primary underline-offset-4 hover:underline">
          {number}
        </Link>{' '}
        · {t('transfers.state.PREPARED')} · {t('hs.count', { count: transfer.people })} · <Sar halalas={transfer.amount} unit />
        <span className="block text-xs text-muted-foreground empty:hidden">
          {[
            transfer.planned_on ? t('transfers.plannedFor', { date: dates.civil(transfer.planned_on) }) : null,
            transfer.file_exported_at ? t('transfers.fileMade', { at: dates.instant(transfer.file_exported_at) }) : null,
          ]
            .filter(Boolean)
            .join(' · ')}
        </span>
        {ownInFile(transfer) ? <span className="block text-xs text-muted-foreground">{t('transfers.refused.OWN_SALARY_IN_FILE')}</span> : null}
      </p>
      <div className="flex flex-wrap gap-2 empty:hidden">
        {canDo(transfer, 'EXPORT') ? (
          <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => onStep('file')}>
            <DownloadIcon aria-hidden="true" />
            {t('transfers.file')} <span className="sr-only">{number}</span>
          </Button>
        ) : null}
        {canDo(transfer, 'PAY') ? (
          <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => onStep('pay')}>
            <CheckCheckIcon aria-hidden="true" />
            {t('transfers.pay.open')} <span className="sr-only">{number}</span>
          </Button>
        ) : null}
      </div>
    </li>
  );
}

function BlockMenu({ label, entries, onChoose }: { label: string; entries: readonly BlockEntry[]; onChoose: (entry: BlockEntry) => void }) {
  const { t } = useTransfersTranslation();
  const trigger = useRef<HTMLButtonElement>(null);
  const chosen = useRef<BlockEntry | null>(null);
  if (entries.length === 0) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button ref={trigger} type="button" variant="outline" size="icon" className="shrink-0 max-md:size-11" aria-label={label}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        // A form opens once the menu is gone: the focus returns to the button later, not to an entry that is no more.
        onCloseAutoFocus={(event) => {
          const entry = chosen.current;
          if (!entry) return;
          chosen.current = null;
          event.preventDefault();
          trigger.current?.focus();
          onChoose(entry);
        }}
      >
        {entries.map((entry, index) => {
          const Icon = ENTRY_ICON[entry];
          return (
            <Fragment key={entry}>
              {index > 0 && LINE_BEFORE.has(entry) ? <DropdownMenuSeparator /> : null}
              <DropdownMenuItem className={entry === 'cancel' ? 'text-danger-fg' : undefined} onSelect={() => (chosen.current = entry)}>
                <Icon aria-hidden="true" />
                {t(`transfers.entry.${entry}`)}
              </DropdownMenuItem>
            </Fragment>
          );
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
