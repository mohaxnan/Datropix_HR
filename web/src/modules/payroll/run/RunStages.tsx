import { CircleAlertIcon, CircleCheckBigIcon, CircleIcon, InfoIcon, type LucideIcon } from 'lucide-react';
import { Popover } from 'radix-ui';
import { type RefObject, useRef, useState } from 'react';
import { type BadgeTone, badgeVariants } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import type { PayrollRun } from '../payrollTypes';
import { AttendanceState } from '../RunAttendanceBlock';
import type { LoadedRunAttendance } from '../runAttendance';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type SheetLook, sheetLookOf, stagesOf } from './runPageModel';

/** Across the page under its head: the stages of the run, and what its attendance sheet is waiting for. */
export function RunStages({ run, attendance, onDetails }: { run: PayrollRun; attendance: LoadedRunAttendance; onDetails: (returnTo: RefObject<HTMLElement | null>) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <div className="-mx-4 mb-6 flex min-h-14 flex-wrap items-center justify-between gap-x-8 gap-y-2 border-y border-border bg-muted px-4 py-2 md:-mx-8 md:px-8">
      <ol aria-label={t('run.steps')} className="flex flex-wrap items-center gap-x-8 gap-y-2 text-sm">
        {stagesOf(run).map(({ stage, state }) => {
          const Icon = state === 'done' ? CircleCheckBigIcon : CircleIcon;
          return (
            <li
              key={stage}
              aria-current={state === 'current' ? 'step' : undefined}
              className={cn('inline-flex items-center gap-2', state === 'current' ? 'font-semibold' : state === 'done' ? 'text-success-fg' : 'text-muted-foreground')}
            >
              {state === 'todo' ? null : <Icon className="size-5" aria-hidden="true" />}
              {t(`runPage.stage.${stage}`)}
              {state === 'done' ? <span className="sr-only"> {t('run.stepDone')}</span> : null}
              {stage === 'pay' && run.payment?.state === 'PARTLY' ? <span className="font-normal text-muted-foreground">{t('payments.state.PARTLY')}</span> : null}
            </li>
          );
        })}
      </ol>
      <SheetChip run={run} attendance={attendance} onDetails={onDetails} />
    </div>
  );
}

const LOOK: Record<SheetLook, { tone: BadgeTone; icon: LucideIcon }> = {
  OPEN: { tone: 'warning', icon: InfoIcon },
  CONFIRMED: { tone: 'success', icon: CircleCheckBigIcon },
  CHANGED: { tone: 'warning', icon: CircleAlertIcon },
  LIVE: { tone: 'muted', icon: InfoIcon },
  NONE: { tone: 'muted', icon: InfoIcon },
};

/** The state of the sheet in a word; pressed, it says what that means and leads to the sheet. */
function SheetChip({ run, attendance, onDetails }: { run: PayrollRun; attendance: LoadedRunAttendance; onDetails: (returnTo: RefObject<HTMLElement | null>) => void }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  const chip = useRef<HTMLButtonElement>(null);
  const { state } = attendance;
  const look = state.status === 'ready' ? sheetLookOf(state.data.state) : null;
  const { tone, icon: Icon } = look ? LOOK[look] : { tone: state.status === 'failed' ? ('warning' as const) : ('muted' as const), icon: InfoIcon };
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <span aria-hidden="true">{t('runPage.sheet.label')}</span>
      <Popover.Root open={open} onOpenChange={setOpen}>
        <Popover.Trigger asChild>
          <button ref={chip} type="button" className={cn('group inline-flex cursor-pointer items-center rounded-badge max-md:min-h-11', focusRingClasses)}>
            <span className="sr-only">{t('runPage.sheet.label')}: </span>
            <span className={badgeVariants({ tone })}>
              <Icon className="size-3.5" aria-hidden="true" />
              {t(`runPage.sheet.${look ?? (state.status === 'failed' ? 'failed' : 'loading')}`)}
            </span>
          </button>
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content
            align="end"
            sideOffset={8}
            collisionPadding={16}
            aria-label={t('runPage.sheet.label')}
            className="z-40 flex w-80 max-w-(--radix-popover-content-available-width) flex-col gap-3 rounded-card border border-border bg-popover p-4 text-sm text-popover-foreground shadow-lg outline-none"
          >
            <AttendanceState run={run} attendance={attendance} />
            <Button
              type="button"
              variant="outline"
              className="w-full max-md:h-11"
              onClick={() => {
                setOpen(false);
                onDetails(chip);
              }}
            >
              {t('runPage.sheet.details')}
            </Button>
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    </div>
  );
}
