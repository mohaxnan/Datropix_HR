import { ArrowLeftRightIcon, CalendarClockIcon, CircleAlertIcon, CircleMinusIcon, FileSignatureIcon, PencilIcon, UndoIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { CancelHandoverDialog, CorrectDialog, ExpectedReturnDialog, ReturnDialog, TransferDialog } from './MovementDialogs';
import { custodyApi } from './custodyApi';
import { isOpenStage, refusalOf, returnedText, stageOf } from './custodyModel';
import type { Assignment } from './custodyTypes';
import { AssignmentPapers, RowButton } from './custodyUi';
import { AcceptedWordingButton } from './UndertakingDialogs';
import { CaseLink, useOpenCase } from './damageUi';
import { useCustodyTranslation } from './useCustodyTranslation';

type Step = 'return' | 'transfer' | 'correct' | 'cancel' | 'expected';

/**
 * What HR can do with an assignment, wherever a list shows it (the employee's tab, the open assignments, the page
 * of one item): the buttons of a row, the dialogs behind them, and what was done. `reload` reads the list again.
 */
export function useAssignmentSteps(reload: () => void): {
  actions: (assignment: Assignment) => ReactNode;
  dialogs: ReactNode;
  notice: ReactNode;
  say: (text: string) => void;
  mayManage: boolean;
  /** Nobody closes or changes his own custody (the server refuses OWN_CUSTODY); null while it is not known yet. */
  isMe: (employeeId: string) => boolean | null;
} {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const directory = useEmployeeDirectory();
  const me = useMyEmployee();
  const [dialog, setDialog] = useState<{ kind: Step; assignment: Assignment } | null>(null);
  const [text, setText] = useState<string | null>(null);
  const [signing, setSigning] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const mayManage = can(PERMISSION.custodyAssignmentManage);
  const isMe = (employeeId: string) => (me.state.status === 'loading' ? null : me.state.status === 'ready' && me.state.data.employee_id === employeeId);
  const damage = useOpenCase(isMe);
  const readsCase = (employeeId: string) => can(PERMISSION.custodyDamageManage) || isMe(employeeId) === true;

  const done = (said: string, returned: Assignment | null = null) => {
    setDialog(null);
    damage.offer(returned);
    setText(said);
    reload();
  };
  const close = (stale?: boolean) => {
    setDialog(null);
    if (stale) reload();
  };
  async function recordSignedForm(assignment: Assignment) {
    setSigning(assignment.id);
    setFailure(null);
    const outcome = await callApi(() => custodyApi.acknowledge(client, assignment.id));
    setSigning(null);
    if (outcome.ok) done(t('done.signedForm', { name: assignment.asset_name }));
    else setFailure(outcome.failure);
  }

  const actions = (assignment: Assignment) => {
    const stage = stageOf(assignment);
    const open = isOpenStage(stage);
    const own = isMe(assignment.employee_id);
    const act = (kind: Step) => () => setDialog({ kind, assignment });
    return (
      <>
        {mayManage && open && own ? <p className="max-w-60 text-xs text-muted-foreground">{t('own.note')}</p> : null}
        {mayManage && own === false && stage === 'DISPUTED' ? (
          <>
            <RowButton icon={PencilIcon} label={t('correct.open')} onClick={act('correct')} />
            <RowButton icon={CircleMinusIcon} label={t('cancelHandover.open')} onClick={act('cancel')} />
          </>
        ) : null}
        {mayManage && own === false && open && stage !== 'DISPUTED' ? (
          <>
            <RowButton icon={UndoIcon} label={t('assets.return')} onClick={act('return')} />
            <RowButton icon={ArrowLeftRightIcon} label={t('assets.transfer')} onClick={act('transfer')} />
            <RowButton icon={CalendarClockIcon} label={t('expected.open')} onClick={act('expected')} />
          </>
        ) : null}
        {mayManage && own === false && stage === 'AWAITING_RECEIPT' ? (
          <RowButton icon={FileSignatureIcon} label={t('tab.recordSignedForm')} disabled={signing === assignment.id} onClick={() => void recordSignedForm(assignment)} />
        ) : null}
        {damage.may(assignment) ? <RowButton icon={CircleAlertIcon} label={t('damage.create.open')} of={assignment.asset_name} onClick={() => damage.open(assignment)} /> : null}
        {assignment.damage_case && readsCase(assignment.employee_id) ? <CaseLink id={assignment.damage_case.id} of={assignment.asset_name} /> : null}
        <AssignmentPapers assignment={assignment} />
        <AcceptedWordingButton assignment={assignment} />
      </>
    );
  };

  const refused = failure ? refusalOf(failure.details) : null;
  const name = (id: string) => directory.name(id) || t('common.unknownEmployee');
  const item = dialog?.assignment;
  return {
    actions,
    mayManage,
    isMe,
    say: setText,
    notice: (
      <>
        <Notice text={text} />
        {damage.offerNote}
        {refused ? (
          <InlineMessage tone="warning" role="alert">
            {t(`refused.${refused}`)}
          </InlineMessage>
        ) : failure ? (
          <SaveFailureMessage failure={failure} />
        ) : null}
      </>
    ),
    dialogs: !item ? damage.dialog : dialog.kind === 'return' ? (
      <ReturnDialog assignment={item} onClose={close} onSaved={(saved) => done(t(returnedText(saved), { name: saved.asset_name }), saved)} />
    ) : dialog.kind === 'transfer' ? (
      <TransferDialog assignment={item} onClose={close} onSaved={(opened) => done(t('done.transferred', { name: opened.asset_name, employee: name(opened.employee_id) }))} />
    ) : dialog.kind === 'correct' ? (
      <CorrectDialog assignment={item} onClose={close} onSaved={(saved) => done(t('done.corrected', { name: saved.asset_name }))} />
    ) : dialog.kind === 'cancel' ? (
      <CancelHandoverDialog assignment={item} onClose={close} onSaved={(saved) => done(t('done.handoverCancelled', { name: saved.asset_name }))} />
    ) : (
      <ExpectedReturnDialog
        assignment={item}
        onClose={close}
        onSaved={(saved) => done(t(saved.expected_return_on ? 'done.expected' : 'done.expectedCleared', { name: saved.asset_name }))}
      />
    ),
  };
}
