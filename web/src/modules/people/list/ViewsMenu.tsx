import { BookmarkIcon, ChevronDownIcon, LoaderCircleIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { peopleApi } from '../peopleApi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { DeleteViewDialog, ViewNameDialog } from './ViewDialogs';
import { type EmployeeView, type ListScreen, type ViewProblem, differsFromView, viewInput, viewProblem } from './viewModel';

type Dialog = { kind: 'new' } | { kind: 'rename'; view: EmployeeView } | { kind: 'delete'; view: EmployeeView } | null;
/** A refused change made from the menu itself (save changes, share), with what can be done next. */
type MenuProblem = { problem: ViewProblem | null; failure: ApiFailure };

/**
 * W3: the saved views of the list — apply one, keep the screen as a view, change, share, delete.
 * The page applies a view; this menu only says which and writes through the generated client.
 */
export function ViewsMenu({
  views,
  appliedId,
  screen,
  onApply,
  onDefault,
  onChanged,
  onReload,
  companyWide,
}: {
  views: LoadState<{ items: EmployeeView[] }>;
  appliedId: string | null;
  screen: ListScreen;
  onApply: (view: EmployeeView) => void;
  onDefault: () => void;
  /** A view was saved (`saved` = it, now applied) or deleted (`saved` = null); the list of views reloads. */
  onChanged: (saved: EmployeeView | null, message: 'saved' | 'deleted') => void;
  onReload: () => void;
  /** The last list answer said the reader sees the whole company (`limited: false`). */
  companyWide: boolean;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  // q595-1: sharing needs people.employee.write for the whole company. The web holds the codes, not their scope:
  // a reader limited to part of the company is not company-wide, so the offer waits for `limited: false`.
  // A narrower write scope than the read one is still refused by the server (403 → shareRefused).
  const mayShare = can(PERMISSION.employeeWrite) && companyWide;
  const trigger = useRef<HTMLButtonElement>(null);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [problem, setProblem] = useState<MenuProblem | null>(null);
  const [busy, setBusy] = useState(false);
  // A closed dialog gives the focus back to the menu button (the dialog is gone before Radix could).
  const opened = useRef(false);
  useEffect(() => {
    if (dialog) opened.current = true;
    else if (opened.current) {
      opened.current = false;
      trigger.current?.focus();
    }
  }, [dialog]);

  const items = views.status === 'ready' ? views.data.items : [];
  const applied = items.find((view) => view.id === appliedId) ?? null;
  const modified = applied ? differsFromView(applied, screen) : false;
  const mine = items.filter((view) => view.mine);
  const shared = items.filter((view) => !view.mine);

  /** Save the screen into the applied view, or flip its sharing: a full replace with the version seen. */
  async function change(view: EmployeeView, next: { shared: boolean; fromScreen: boolean }) {
    if (busy) return;
    setBusy(true);
    setProblem(null);
    const body = next.fromScreen ? viewInput(view.name, next.shared, screen) : { name: view.name, shared: next.shared, columns: view.columns, filters: view.filters, sort: view.sort };
    const outcome = await callApi(() => peopleApi.updateEmployeeView(client, view.id, body, view.version));
    setBusy(false);
    if (outcome.ok) onChanged(outcome.data, 'saved');
    else setProblem({ problem: viewProblem(outcome.failure, next.shared && !view.shared, true), failure: outcome.failure });
  }

  const label = applied ? `${t('list.views.current', { name: applied.name })}${modified ? ` ${t('list.views.modified')}` : ''}` : t('list.views.button');
  const loading = views.status === 'loading';
  return (
    <div className="flex flex-col items-start gap-2">
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button ref={trigger} type="button" variant="outline" size="sm" className="max-sm:h-11" disabled={loading} aria-busy={loading || undefined}>
            {loading ? <LoaderCircleIcon className="animate-spin" aria-hidden="true" /> : <BookmarkIcon aria-hidden="true" />}
            {label}
            <ChevronDownIcon aria-hidden="true" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="max-w-sm">
          {views.status === 'failed' ? (
            <>
              <DropdownMenuLabel className="font-normal text-danger-fg">{t('list.views.failed')}</DropdownMenuLabel>
              <DropdownMenuItem onSelect={onReload}>{t('state.error.retry', { ns: 'common' })}</DropdownMenuItem>
            </>
          ) : (
            <DropdownMenuRadioGroup
              value={appliedId ?? ''}
              onValueChange={(id) => {
                setProblem(null);
                const view = items.find((one) => one.id === id);
                if (view) onApply(view);
                else onDefault();
              }}
            >
              <DropdownMenuRadioItem value="">{t('list.views.default')}</DropdownMenuRadioItem>
              {items.length === 0 ? <DropdownMenuLabel className="font-normal text-muted-foreground">{t('list.views.none')}</DropdownMenuLabel> : null}
              {mine.length > 0 ? <DropdownMenuLabel>{t('list.views.mine')}</DropdownMenuLabel> : null}
              {mine.map((view) => (
                <DropdownMenuRadioItem key={view.id} value={view.id}>
                  <bdi>{view.name}</bdi>
                  {view.shared ? <span className="ms-auto text-xs text-muted-foreground">{t('list.views.sharedTag')}</span> : null}
                </DropdownMenuRadioItem>
              ))}
              {shared.length > 0 ? <DropdownMenuLabel>{t('list.views.shared')}</DropdownMenuLabel> : null}
              {shared.map((view) => (
                <DropdownMenuRadioItem key={view.id} value={view.id}>
                  <bdi>{view.name}</bdi>
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          )}
          <DropdownMenuSeparator />
          {applied?.mine && modified ? (
            <DropdownMenuItem onSelect={() => void change(applied, { shared: applied.shared, fromScreen: true })}>
              {t('list.views.saveChanges', { name: applied.name })}
            </DropdownMenuItem>
          ) : null}
          <DropdownMenuItem onSelect={() => setDialog({ kind: 'new' })}>{t('list.views.saveNew')}</DropdownMenuItem>
          {applied?.mine ? (
            <>
              <DropdownMenuItem onSelect={() => setDialog({ kind: 'rename', view: applied })}>{t('list.views.rename', { name: applied.name })}</DropdownMenuItem>
              {mayShare ? (
                <DropdownMenuItem onSelect={() => void change(applied, { shared: !applied.shared, fromScreen: false })}>
                  {t(applied.shared ? 'list.views.unshare' : 'list.views.share')}
                </DropdownMenuItem>
              ) : null}
              <DropdownMenuItem onSelect={() => setDialog({ kind: 'delete', view: applied })}>{t('list.views.delete', { name: applied.name })}</DropdownMenuItem>
            </>
          ) : null}
        </DropdownMenuContent>
      </DropdownMenu>

      {problem ? <ProblemLine problem={problem} onReload={() => { setProblem(null); onReload(); }} onSaveNew={() => { setProblem(null); setDialog({ kind: 'new' }); }} /> : null}

      {dialog?.kind === 'new' || dialog?.kind === 'rename' ? (
        <ViewNameDialog
          mode={dialog.kind}
          view={dialog.kind === 'rename' ? dialog.view : null}
          screen={screen}
          mayShare={mayShare}
          onDone={(saved) => {
            setDialog(null);
            if (saved) onChanged(saved, 'saved');
          }}
          returnFocus={trigger}
        />
      ) : null}
      {dialog?.kind === 'delete' ? (
        <DeleteViewDialog
          view={dialog.view}
          onDone={(deleted, failure) => {
            setDialog(null);
            if (deleted) onChanged(null, 'deleted');
            else if (failure) setProblem({ problem: viewProblem(failure, false, true), failure });
          }}
          returnFocus={trigger}
        />
      ) : null}
    </div>
  );
}

/** What went wrong with a change made from the menu, and the one useful next step. */
function ProblemLine({ problem, onReload, onSaveNew }: { problem: MenuProblem; onReload: () => void; onSaveNew: () => void }) {
  const { t } = usePeopleTranslation();
  const kind = problem.problem;
  if (!kind || kind === 'name' || kind === 'nameTaken' || kind === 'tooMany') return <SaveFailureMessage failure={problem.failure} />;
  return (
    <InlineMessage tone="warning" role="alert" className="flex flex-col items-start gap-2">
      <p>{t(kind === 'gone' ? 'list.views.gone' : `list.views.error.${kind}`)}</p>
      {kind === 'stale' || kind === 'gone' ? (
        <Button type="button" variant="outline" size="sm" onClick={onReload}>
          {t('list.views.reload')}
        </Button>
      ) : kind === 'notYours' ? (
        <Button type="button" variant="outline" size="sm" onClick={onSaveNew}>
          {t('list.views.saveNew')}
        </Button>
      ) : null}
    </InlineMessage>
  );
}
