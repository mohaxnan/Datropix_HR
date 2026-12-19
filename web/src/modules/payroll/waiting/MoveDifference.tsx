import { useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { currentMembership, useOptionalSession } from '@/modules/auth/session';
import { sheetApi } from '@/modules/time/sheet/sheetApi';
import type { SheetDifference } from '@/modules/time/sheet/sheetTypes';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isOpenRun } from '../entryMonth';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type MoveRefusal, type OpenDifference, READ_AGAIN, mayMove, moveRefusal } from './waitingModel';

export type MoveMode = 'move' | 'outside';

/** What a successful move says on the page; `stale` = the run of the new month was calculated before, without it (q560-2). */
export interface Moved {
  text: string;
  stale: { runId: string; month: string } | null;
}

const REASON_MIN = 3;
const REASON_MAX = 300;

/**
 * Slice 2 on a row of the open differences: "move to another salary" and "settled outside". Only with `time.sheet.manage`
 * (the server checks the reach); never on a row a run holds or that is not decided yet.
 */
export function MoveActions({ item, onMoved }: { item: OpenDifference; onMoved: (moved: Moved) => void }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const { can } = usePermissions();
  const [open, setOpen] = useState<MoveMode | null>(null);
  if (!mayMove(item) || !can(PERMISSION.timeSheetManage)) return null;
  const name = pick(item.employee.full_name_ar, item.employee.full_name_en);
  return (
    <>
      {(['move', 'outside'] as const).map((mode) => (
        <Button key={mode} type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => setOpen(mode)}>
          {t(`moveDiff.open.${mode}`)} <span className="sr-only">({name})</span>
        </Button>
      ))}
      {open ? (
        <MoveDialog
          item={item}
          mode={open}
          onClose={() => setOpen(null)}
          onMoved={(moved) => {
            setOpen(null);
            onMoved(moved);
          }}
        />
      ) : null}
    </>
  );
}

function useIsAccountOwner(): boolean {
  const session = useOptionalSession();
  return session?.state.status === 'signed-in' && (currentMembership(session.state.session)?.role_codes.includes('owner') ?? false);
}

type Loaded = { status: 'loading' } | { status: 'failed'; failure: ApiFailure } | { status: 'ready'; difference: SheetDifference };

function MoveDialog({ item, mode, onClose, onMoved }: { item: OpenDifference; mode: MoveMode; onClose: () => void; onMoved: (moved: Moved) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const owner = useIsAccountOwner();
  const [loaded, setLoaded] = useState<Loaded>({ status: 'loading' });
  const [asked, setAsked] = useState(0);
  const [month, setMonth] = useState('');
  const [reason, setReason] = useState('');
  const [fieldError, setFieldError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<MoveRefusal | null>(null);

  // Read now, never from the list: the months it may go to and the month it has, as the server knows them.
  useEffect(() => {
    let alive = true;
    void callApi(() => sheetApi.difference(client, item.difference_id)).then((outcome) => {
      if (!alive) return;
      setLoaded(outcome.ok ? { status: 'ready', difference: outcome.data } : { status: 'failed', failure: outcome.failure });
      if (outcome.ok) setMonth((chosen) => (outcome.data.open_months?.includes(chosen) ? chosen : ''));
    });
    return () => {
      alive = false;
    };
  }, [client, item.difference_id, asked]);

  const difference = loaded.status === 'ready' ? loaded.difference : null;
  const shownMonth = difference?.added_to_month ?? null;
  const months = (difference?.open_months ?? []).filter((one) => one !== shownMonth);
  const own = difference !== null && difference.own_record && !owner;
  const notAdded = difference !== null && difference.status !== 'ADDED';
  const blocked = !difference || own || notAdded || shownMonth === null || (mode === 'move' && months.length === 0);
  const name = pick(item.employee.full_name_ar, item.employee.full_name_en);

  /** After a move into a month whose run was calculated without it, that run must be calculated again (q560-2). */
  async function staleRun(target: string): Promise<Moved['stale']> {
    const runs = await callApi(() => payrollApi.listRuns(client, { legal_entity_id: item.legal_entity_id }));
    const run = runs.ok ? runs.data.items.find((one) => one.month === target) : undefined;
    return run && isOpenRun(run) && run.calculated_at !== null ? { runId: run.id, month: target } : null;
  }

  async function submit(): Promise<boolean> {
    if (!difference || shownMonth === null) return false;
    setFailure(null);
    setRefusal(null);
    if (mode === 'move' && !months.includes(month)) {
      setFieldError(t('moveDiff.pickMonthError'));
      return true;
    }
    const text = reason.trim();
    if (mode === 'outside' && (text.length < REASON_MIN || text.length > REASON_MAX)) {
      setFieldError(t('moveDiff.reasonLength', { min: REASON_MIN, max: REASON_MAX }));
      return true;
    }
    setSaving(true);
    const outcome = await callApi(() =>
      sheetApi.moveDifference(
        client,
        difference.id,
        mode === 'move' ? { expected_month: shownMonth, salary_month: month } : { expected_month: shownMonth, settled_outside: true, reason: text },
      ),
    );
    if (outcome.ok) {
      const stale = mode === 'move' ? await staleRun(month) : null;
      setSaving(false);
      onMoved({
        text: mode === 'move' ? t('moveDiff.done.move', { name, month: monthLabel(month) }) : t('moveDiff.done.outside', { name }),
        stale,
      });
      return false;
    }
    setSaving(false);
    const code = moveRefusal(outcome.failure.details);
    if (!code) {
      setFailure(outcome.failure);
      return false;
    }
    setRefusal(code);
    // It changed meanwhile: what is shown must be what is sent next time.
    if (READ_AGAIN.has(code) || code === 'NOT_ADDED') setAsked((n) => n + 1);
    return false;
  }

  const title = t(`moveDiff.title.${mode}`, { name });
  return (
    <FormDialog
      title={title}
      description={shownMonth ? t(`moveDiff.about.${mode}`, { month: monthLabel(shownMonth) }) : undefined}
      saving={saving}
      failure={failure}
      hasErrors={fieldError !== null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`moveDiff.submit.${mode}`)}
      hideSubmit={blocked}
    >
      {refusal ? (
        <InlineMessage tone={refusal === 'PAYROLL_BUSY' ? 'info' : 'warning'} role="alert">
          {t(`moveDiff.refused.${refusal}`, { runMonth: item.run_month ? monthLabel(item.run_month) : '' })}
        </InlineMessage>
      ) : null}
      {loaded.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : loaded.status === 'failed' ? (
        <ApiFailureState failure={loaded.failure} onRetry={() => setAsked((n) => n + 1)} headingLevel={3} />
      ) : notAdded ? (
        <InlineMessage tone="info">{t('moveDiff.notAdded')}</InlineMessage>
      ) : own ? (
        <InlineMessage tone="info">{t('moveDiff.own')}</InlineMessage>
      ) : mode === 'move' ? (
        months.length === 0 ? (
          <InlineMessage tone="info">{t('moveDiff.noMonth')}</InlineMessage>
        ) : (
          <Field label={t('moveDiff.month')} required hint={t('moveDiff.monthHint')} error={fieldError ?? undefined}>
            {(control) => (
              <Select
                {...control}
                name="salary_month"
                value={month}
                onChange={(event) => {
                  setMonth(event.target.value);
                  setFieldError(null);
                }}
              >
                <option value="">{t('moveDiff.pickMonth')}</option>
                {months.map((one) => (
                  <option key={one} value={one}>
                    {monthLabel(one)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        )
      ) : (
        <Field label={t('moveDiff.reason')} required hint={t('moveDiff.reasonHint')} error={fieldError ?? undefined}>
          {(control) => (
            <Input
              {...control}
              name="reason"
              autoComplete="off"
              maxLength={REASON_MAX}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
                setFieldError(null);
              }}
            />
          )}
        </Field>
      )}
    </FormDialog>
  );
}

/** The message after a move; with a link to calculate the run again when it was calculated without the difference. */
export function MovedNotice({ moved }: { moved: Moved | null }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (!moved) return null;
  return (
    <InlineMessage tone={moved.stale ? 'warning' : 'success'} role="status" className="mb-4">
      <p>{moved.text}</p>
      {moved.stale ? (
        <p className="mt-1">
          {t('moveDiff.stale', { month: monthLabel(moved.stale.month) })}{' '}
          <Link href={PAYROLL_PATHS.run(moved.stale.runId)} className="font-medium underline underline-offset-4">
            {t('moveDiff.openRun', { month: monthLabel(moved.stale.month) })}
          </Link>
        </p>
      ) : null}
    </InlineMessage>
  );
}
