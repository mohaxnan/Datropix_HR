import { CircleCheckIcon, CirclePauseIcon, type LucideIcon, PencilIcon, PowerIcon, PowerOffIcon, Trash2Icon } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, NETWORK_FAILURE, callApi, failureFromResponse } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '../FormDialog';
import type { EmploymentChange } from '../job/jobApi';
import { PEOPLE_PATHS } from '../paths';
import { Badge, Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { cataloguesApi } from './cataloguesApi';
import { type CatalogueKind, isInUse, waitingNaming } from './cataloguesModel';

// What the catalogue pages share (T-0249 S1 business units and grades, S2 areas): rights, the switch, the
// delete, the reach note.

/** Pages of waiting changes read before saying "at least" (200 each). */
const WAITING_PAGES = 5;

/** One value of either catalogue, as the shared parts need it. */
export interface CatalogueItem {
  id: string;
  name_ar: string;
  name_en: string;
  code: string | null;
  active: boolean;
  active_employee_count: number;
}

/**
 * Writes need `people.employee.write` for the whole company: offered only to a writer whose list answer
 * says he reads the whole company (`limited: false`). The server decides in the end.
 */
export function useCatalogueWrite(limited: boolean | null): boolean {
  const { can } = usePermissions();
  return can(PERMISSION.employeeWrite) && limited === false;
}

/** A reader of only some employees sees only their counts and managers. */
export function LimitedNote() {
  const { t } = usePeopleTranslation();
  return (
    <InlineMessage tone="info" className="mb-4">
      {t('catalogue.limited')}
    </InlineMessage>
  );
}

export function CatalogueStatus({ active }: { active: boolean }) {
  const { t } = usePeopleTranslation();
  return (
    <Badge tone={active ? 'success' : 'muted'} icon={active ? CircleCheckIcon : CirclePauseIcon}>
      {t(active ? 'catalogue.status.on' : 'catalogue.status.off')}
    </Badge>
  );
}

/** The card of one value: names, switch state, code, people, what the page adds, and the actions. */
export function CatalogueCard({
  item,
  details,
  mayWrite,
  onEdit,
  onSwitch,
  onDelete,
}: {
  item: CatalogueItem;
  details?: ReactNode;
  mayWrite: boolean;
  onEdit: () => void;
  onSwitch: () => void;
  onDelete: () => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick, other, otherLang } = useBilingual();
  const name = pick(item.name_ar, item.name_en);
  const action = (icon: LucideIcon, label: string, onClick: () => void) => {
    const Icon = icon;
    return (
      <Button variant="ghost" size="sm" onClick={onClick}>
        <Icon aria-hidden="true" />
        {label} <span className="sr-only">{name}</span>
      </Button>
    );
  };
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h2 className="text-base font-semibold">{name}</h2>
          <bdi lang={otherLang} className="self-start text-xs text-muted-foreground">
            {other(item.name_ar, item.name_en)}
          </bdi>
        </div>
        <CatalogueStatus active={item.active} />
      </div>
      <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
        <span>{t('catalogue.people', { n: item.active_employee_count })}</span>
        {item.code ? (
          <span className="text-muted-foreground">
            {t('catalogue.code')} <Ltr>{item.code}</Ltr>
          </span>
        ) : null}
        {details}
      </p>
      {mayWrite ? (
        <div className="flex flex-wrap gap-1">
          {action(PencilIcon, t('common.edit'), onEdit)}
          {action(item.active ? PowerOffIcon : PowerIcon, t(item.active ? 'catalogue.switchOff.action' : 'catalogue.switchOn.action'), onSwitch)}
          {action(Trash2Icon, t('catalogue.delete.action'), onDelete)}
        </div>
      ) : null}
    </li>
  );
}

type Waiting = { status: 'checking' } | { status: 'known'; count: number; more: boolean } | { status: 'unknown' };

/** q689-6: how many waiting dated changes would give this value (read page by page, at most `WAITING_PAGES`). */
function useWaitingNaming(kind: CatalogueKind | undefined, id: string, asked: boolean): Waiting {
  const client = useApiClient();
  const [waiting, setWaiting] = useState<Waiting>({ status: 'checking' });
  useEffect(() => {
    if (!asked || !kind) return;
    let live = true;
    void (async () => {
      const seen: EmploymentChange[] = [];
      let cursor: string | undefined;
      for (let read = 0; read < WAITING_PAGES; read += 1) {
        const outcome = await callApi(() => cataloguesApi.waitingChanges(client, cursor));
        if (!live) return;
        if (!outcome.ok) {
          setWaiting({ status: 'unknown' });
          return;
        }
        seen.push(...outcome.data.items);
        cursor = outcome.data.page.has_more ? (outcome.data.page.next_cursor ?? undefined) : undefined;
        if (!cursor) break;
      }
      setWaiting({ status: 'known', count: waitingNaming(seen, kind, id), more: cursor !== undefined });
    })();
    return () => {
      live = false;
    };
  }, [client, kind, id, asked]);
  return waiting;
}

/**
 * Switching a value off or on. Off: those who have it keep it, it is not offered for anything new, and the
 * waiting dated changes that give it are not done on their day (q689-6) — said with their number.
 */
export function SwitchDialog<T>({
  kind,
  item,
  texts,
  send,
  onClose,
  onSaved,
}: {
  /** The dated-change field that gives the value; none (an area) = no waiting changes to count. */
  kind?: CatalogueKind;
  item: CatalogueItem;
  /** What switching off keeps and switching on gives back, where the value is not on employee files. */
  texts?: { keep: string; on: string };
  /** The whole value with the switch turned. */
  send: () => Promise<ClientResult<T>>;
  onClose: () => void;
  onSaved: (saved: T) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const off = item.active;
  const waiting = useWaitingNaming(kind, item.id, off);
  const verb = off ? 'switchOff' : 'switchOn';
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(send);
    setSaving(false);
    if (outcome.ok) onSaved(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t(`catalogue.${verb}.title`, { name: pick(item.name_ar, item.name_en) })}
      description={off ? (texts?.keep ?? t('catalogue.switchOff.keep', { n: item.active_employee_count })) : (texts?.on ?? t('catalogue.switchOn.description'))}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`catalogue.${verb}.action`)}
    >
      {off && kind ? <WaitingLine waiting={waiting} /> : null}
    </FormDialog>
  );
}

function WaitingLine({ waiting }: { waiting: Waiting }) {
  const { t } = usePeopleTranslation();
  if (waiting.status === 'checking') {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {t('catalogue.switchOff.checking')}
      </p>
    );
  }
  if (waiting.status === 'known' && waiting.count === 0 && !waiting.more) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {t('catalogue.switchOff.waitingNone')}
      </p>
    );
  }
  return (
    <InlineMessage tone="warning" role="status">
      <p>
        {waiting.status === 'unknown'
          ? t('catalogue.switchOff.waitingUnknown')
          : t(waiting.more ? 'catalogue.switchOff.waitingMore' : 'catalogue.switchOff.waiting', { n: waiting.count })}
      </p>
      <Link
        href={PEOPLE_PATHS.jobChanges}
        className="mt-1 inline-block rounded-input font-medium underline underline-offset-2 outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        {t('catalogue.switchOff.seeWaiting')}
      </Link>
    </InlineMessage>
  );
}

/** Runs a call that answers 204 No Content: null = done. */
async function callNoContent(run: () => Promise<{ response: Response; error?: unknown }>): Promise<ApiFailure | null> {
  try {
    const result = await run();
    return result.response.ok ? null : failureFromResponse(result.response, result.error);
  } catch {
    return NETWORK_FAILURE;
  }
}

/**
 * Deleting a value nobody has ever had. One in use (on a file or in a dated change, also a past one) is
 * refused with IN_USE: the dialog says so and offers to switch it off instead.
 */
export function DeleteDialog({
  item,
  texts,
  remove,
  onClose,
  onDeleted,
  onSwitchOff,
}: {
  item: CatalogueItem;
  /** What "in use" means, where the value is not on employee files (an area holds work locations). */
  texts?: { description: string; inUse: string; inUseOff: string };
  remove: (id: string) => Promise<{ response: Response; error?: unknown }>;
  onClose: () => void;
  onDeleted: () => void;
  /** Opens the switch dialog instead (offered once the delete was refused as in use). */
  onSwitchOff: () => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const inUse = failure ? isInUse(failure.details) : false;
  async function submit() {
    setSaving(true);
    setFailure(null);
    const refused = await callNoContent(() => remove(item.id));
    setSaving(false);
    if (refused) setFailure(refused);
    else onDeleted();
    return false;
  }
  return (
    <FormDialog
      title={t('catalogue.delete.title', { name: pick(item.name_ar, item.name_en) })}
      description={texts?.description ?? t('catalogue.delete.description')}
      saving={saving}
      failure={inUse ? null : failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('catalogue.delete.confirm')}
      submitVariant="destructive"
      cancelLabel={t('catalogue.delete.keep')}
    >
      {inUse ? (
        <InlineMessage tone="danger" role="alert">
          {/* u699-2: a value already switched off is not told to be switched off. */}
          <p>{item.active ? (texts?.inUse ?? t('catalogue.delete.IN_USE')) : (texts?.inUseOff ?? t('catalogue.delete.IN_USE_OFF'))}</p>
          {item.active ? (
            <Button type="button" variant="outline" size="sm" className="mt-2" onClick={onSwitchOff}>
              {t('catalogue.delete.switchOffInstead')}
            </Button>
          ) : null}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
