import { ArchiveIcon, ArrowLeftRightIcon, PencilIcon, UndoIcon, UserPlusIcon, WrenchIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { AssetDialog, MaintenanceDialog, RetireDialog } from './CustodyDialogs';
import { AssignDialog, ReturnDialog, TransferDialog } from './MovementDialogs';
import { custodyApi } from './custodyApi';
import { maintenanceOf, returnedText, stateOf } from './custodyModel';
import type { Asset, Assignment } from './custodyTypes';
import { RowButton } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

type AssetDialogState =
  | { kind: 'add' }
  | { kind: 'edit' | 'assign' | 'retire' | 'maintenance'; asset: Asset }
  | { kind: 'return' | 'transfer'; assignment: Assignment };

/** What HR can do with an item, by where it is now: in the catalogue and on its own page. `reload` reads it again. */
export function useAssetSteps(reload: () => void): {
  /** `movements: false`: taking back and passing on stand somewhere else on the page. */
  actions: (asset: Asset, options?: { movements?: boolean }) => ReactNode;
  dialogs: ReactNode;
  notice: ReactNode;
  add: (() => void) | null;
} {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const directory = useEmployeeDirectory();
  const [dialog, setDialog] = useState<AssetDialogState | null>(null);
  const [text, setText] = useState<string | null>(null);
  const [opening, setOpening] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  // His own item: another officer takes it back (the server refuses OWN_CUSTODY).
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const mayKeep = can(PERMISSION.custodyAssetManage);
  const mayAssign = can(PERMISSION.custodyAssignmentManage);

  const done = (said: string) => {
    setDialog(null);
    setText(said);
    reload();
  };
  /** A refused action means the list is out of date. */
  const close = (stale?: boolean) => {
    setDialog(null);
    if (stale) reload();
  };
  async function openMovement(kind: 'return' | 'transfer', asset: Asset) {
    if (!asset.current_assignment_id) return;
    setOpening(`${kind}-${asset.id}`);
    setFailure(null);
    const outcome = await callApi(() => custodyApi.getAssignment(client, asset.current_assignment_id!));
    setOpening(null);
    if (outcome.ok) setDialog({ kind, assignment: outcome.data });
    else setFailure(outcome.failure);
  }

  const actions = (asset: Asset, { movements = true } = {}) => {
    const state = stateOf(asset);
    const maintenance = maintenanceOf(state);
    const act = (kind: 'edit' | 'assign' | 'retire' | 'maintenance') => () => setDialog({ kind, asset });
    return (
      <>
        {mayAssign && state === 'AVAILABLE' ? <RowButton icon={UserPlusIcon} label={t('assets.assign')} onClick={act('assign')} /> : null}
        {mayAssign && movements && state === 'ASSIGNED' && me.state.status !== 'loading' ? (
          asset.current_employee_id === myId ? (
            <p className="max-w-60 text-xs text-muted-foreground">{t('own.note')}</p>
          ) : (
            (['return', 'transfer'] as const).map((kind) => (
              <RowButton
                key={kind}
                icon={kind === 'return' ? UndoIcon : ArrowLeftRightIcon}
                label={opening === `${kind}-${asset.id}` ? t('common.loading') : t(`assets.${kind}`)}
                disabled={opening !== null}
                onClick={() => void openMovement(kind, asset)}
              />
            ))
          )
        ) : null}
        {mayKeep && state !== 'RETIRED' ? <RowButton icon={PencilIcon} label={t('assets.edit')} onClick={act('edit')} /> : null}
        {mayKeep && maintenance ? <RowButton icon={WrenchIcon} label={t(`maintenance.${maintenance}.open`)} onClick={act('maintenance')} /> : null}
        {mayKeep && state !== 'ASSIGNED' && state !== 'RETIRED' ? <RowButton icon={ArchiveIcon} label={t('assets.retire')} onClick={act('retire')} /> : null}
      </>
    );
  };

  const name = (id: string) => directory.name(id) || t('common.unknownEmployee');
  let open: ReactNode = null;
  switch (dialog?.kind) {
    case 'add':
    case 'edit':
      open = (
        <AssetDialog
          asset={dialog.kind === 'edit' ? dialog.asset : null}
          onClose={close}
          onSaved={(asset) => done(t(dialog.kind === 'edit' ? 'done.edited' : 'done.added', { name: asset.name }))}
        />
      );
      break;
    case 'assign':
      open = <AssignDialog asset={dialog.asset} onClose={close} onSaved={(saved) => done(t('done.assigned', { name: saved.asset_name, employee: name(saved.employee_id) }))} />;
      break;
    case 'return':
      open = <ReturnDialog assignment={dialog.assignment} onClose={close} onSaved={(saved) => done(t(returnedText(saved), { name: saved.asset_name }))} />;
      break;
    case 'transfer':
      open = (
        <TransferDialog
          assignment={dialog.assignment}
          onClose={close}
          onSaved={(saved) => done(t('done.transferred', { name: saved.asset_name, employee: name(saved.employee_id) }))}
        />
      );
      break;
    case 'maintenance':
      open = (
        <MaintenanceDialog
          asset={dialog.asset}
          onClose={close}
          onSaved={(asset) => done(t(stateOf(asset) === 'AVAILABLE' ? 'done.inStock' : 'done.maintenance', { name: asset.name }))}
        />
      );
      break;
    case 'retire':
      open = <RetireDialog asset={dialog.asset} onClose={close} onSaved={(asset) => done(t('done.retired', { name: asset.name }))} />;
  }
  return {
    actions,
    dialogs: open,
    add: mayKeep ? () => setDialog({ kind: 'add' }) : null,
    notice: (
      <>
        <Notice text={text} />
        {failure ? <SaveFailureMessage failure={failure} /> : null}
      </>
    ),
  };
}
