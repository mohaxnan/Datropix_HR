import { ChevronDownIcon, CircleAlertIcon, NetworkIcon, PencilIcon, PlusIcon, UsersIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { OrgUnitDialog } from './OrgDialogs';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import type { OrgUnit } from './peopleTypes';
import { Badge, Ltr, useBilingual } from './peopleUi';
import { UnitsWithoutHead } from './UnitsWithoutHead';

export interface OrgNode {
  unit: OrgUnit;
  children: OrgNode[];
}

/**
 * Flat units (each with `parent_id`) → a tree. A unit whose parent is missing (not visible to the
 * user, or a data error) becomes a root, so nothing silently disappears.
 */
export function buildOrgTree(units: readonly OrgUnit[]): OrgNode[] {
  const nodes = new Map(units.map((unit) => [unit.id, { unit, children: [] as OrgNode[] }]));
  const roots: OrgNode[] = [];
  for (const node of nodes.values()) {
    const parent = node.unit.parent_id ? nodes.get(node.unit.parent_id) : undefined;
    if (parent && parent !== node) parent.children.push(node);
    else roots.push(node);
  }
  return roots;
}

/** What the unit dialog is doing: add (optionally under a parent) or edit. */
type UnitEdit = { unit: OrgUnit | null; parentId?: string };

/** `/people/org` — departments as an expandable tree (a native `<ul>` tree with disclosure buttons), with their heads. */
export function OrgChartPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { state, reload, setData } = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const headless = useApiLoad(() => peopleApi.listOrgUnitsWithoutHead(client), [client]);
  const noticeRef = useRef<HTMLDivElement>(null);
  const [editing, setEditing] = useState<UnitEdit | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayWrite = can(PERMISSION.employeeWrite);
  const units = state.status === 'ready' ? state.data.items : [];

  /** Re-reads after a save without a loading flash, so the button that opened the dialog keeps the focus. */
  async function refresh() {
    const [units, without] = await Promise.all([
      callApi(() => peopleApi.listOrgUnits(client)),
      callApi(() => peopleApi.listOrgUnitsWithoutHead(client)),
    ]);
    if (units.ok) setData(units.data);
    else reload();
    if (without.ok) headless.setData(without.data);
    else headless.reload();
    // The button is gone when its unit left the list: the confirmation takes the focus.
    requestAnimationFrame(() => {
      if (document.activeElement === document.body) noticeRef.current?.focus();
    });
  }

  const addButton = mayWrite ? (
    <Button onClick={() => setEditing({ unit: null })}>
      <PlusIcon aria-hidden="true" />
      {t('orgForm.addUnit')}
    </Button>
  ) : null;

  return (
    <>
      <PageHeader title={t('org.title')} subtitle={t('org.subtitle')} actions={state.status === 'ready' ? addButton : null} />
      <div ref={noticeRef} tabIndex={-1} role="status" aria-live="polite" className="outline-none">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={NetworkIcon} title={t('org.emptyTitle')} description={t('org.empty')} />
      ) : (
        <>
          <UnitsWithoutHead
            state={headless.state}
            onRetry={headless.reload}
            units={units}
            onSetHead={mayWrite ? (unit) => setEditing({ unit }) : null}
          />
          <ul aria-label={t('org.tree')} className="flex flex-col gap-2">
            {buildOrgTree(state.data.items).map((node) => (
              <OrgBranch key={node.unit.id} node={node} depth={0} onEdit={mayWrite ? setEditing : null} />
            ))}
          </ul>
        </>
      )}
      {editing ? (
        <OrgUnitDialog
          unit={editing.unit}
          parentId={editing.parentId}
          units={units}
          onClose={(changed) => {
            setEditing(null);
            if (changed) void refresh();
          }}
          onSaved={() => {
            setNotice(t(editing.unit ? 'orgForm.unitUpdated' : 'orgForm.unitCreated'));
            setEditing(null);
            void refresh();
          }}
        />
      ) : null}
    </>
  );
}

/** The head of a unit: name, number and start date; a badge when nobody, or nobody who can approve, heads it. */
function HeadLine({ unit }: { unit: OrgUnit }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const dates = useDateFormatters();
  const { head } = unit;
  if (head === undefined) return null;
  const issue = head ? head.issue : 'NO_HEAD';
  return (
    <span className="flex flex-wrap items-center gap-2 text-xs">
      {head ? (
        <span>
          {t('org.head')}: <bdi className="font-medium">{pick(head.employee.full_name_ar, head.employee.full_name_en)}</bdi>
          {' · '}
          <Ltr>{head.employee.employee_code}</Ltr>
          {' · '}
          {t('org.headSince', { date: dates.civil(head.since) })}
        </span>
      ) : null}
      {issue ? (
        <Badge tone="warning" icon={CircleAlertIcon}>
          {t(`org.headIssue.${issue}`)}
        </Badge>
      ) : null}
    </span>
  );
}

function OrgBranch({ node, depth, onEdit }: { node: OrgNode; depth: number; onEdit: ((edit: UnitEdit) => void) | null }) {
  const { t } = usePeopleTranslation();
  const { pick, other, otherLang } = useBilingual();
  const [open, setOpen] = useState(depth < 2);
  const name = pick(node.unit.name_ar, node.unit.name_en);
  const childrenId = `org-children-${node.unit.id}`;
  const hasChildren = node.children.length > 0;
  return (
    <li className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-3 rounded-card border border-border bg-card px-4 py-3">
        {hasChildren ? (
          <button
            type="button"
            aria-expanded={open}
            aria-controls={childrenId}
            onClick={() => setOpen((value) => !value)}
            className="inline-flex size-(--control-height-sm) items-center justify-center rounded-input outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
          >
            <ChevronDownIcon className={cn('size-4 transition-transform', !open && 'ltr:-rotate-90 rtl:rotate-90')} aria-hidden="true" />
            <span className="sr-only">{name}</span>
          </button>
        ) : (
          <span className="inline-block size-(--control-height-sm)" aria-hidden="true" />
        )}
        <div className="flex min-w-0 grow basis-48 flex-col gap-1">
          <span className="font-medium">{name}</span>
          <bdi lang={otherLang} className="text-xs text-muted-foreground">
            {other(node.unit.name_ar, node.unit.name_en)}
          </bdi>
          <HeadLine unit={node.unit} />
        </div>
        <Link
          href={`${PEOPLE_PATHS.employees}?org_unit_id=${encodeURIComponent(node.unit.id)}`}
          className="inline-flex items-center gap-1.5 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
        >
          <UsersIcon className="size-4" aria-hidden="true" />
          <span aria-hidden="true">{t('org.employees', { n: node.unit.active_employee_count })}</span>
          <span className="sr-only">{t('org.showEmployees', { name })}</span>
        </Link>
        {onEdit ? (
          <div className="flex gap-1">
            <Button variant="ghost" size="sm" onClick={() => onEdit({ unit: null, parentId: node.unit.id })}>
              <PlusIcon aria-hidden="true" />
              <span aria-hidden="true">{t('orgForm.addChild')}</span>
              <span className="sr-only">{t('orgForm.addChildOf', { name })}</span>
            </Button>
            <Button variant="ghost" size="sm" onClick={() => onEdit({ unit: node.unit })}>
              <PencilIcon aria-hidden="true" />
              <span aria-hidden="true">{t('common.edit')}</span>
              <span className="sr-only">{t('orgForm.editNamed', { name })}</span>
            </Button>
          </div>
        ) : null}
      </div>
      {hasChildren && open ? (
        <ul id={childrenId} className="flex flex-col gap-2 border-s-2 border-border ps-6">
          {node.children.map((child) => (
            <OrgBranch key={child.unit.id} node={child} depth={depth + 1} onEdit={onEdit} />
          ))}
        </ul>
      ) : null}
    </li>
  );
}
