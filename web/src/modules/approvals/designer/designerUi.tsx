import { CircleCheckIcon, CircleMinusIcon, PencilLineIcon } from 'lucide-react';
import { useSyncExternalStore } from 'react';
import type { Audience, RequestType } from '../approvalsTypes';
import { Badge } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';

export type TypeStatus = 'DRAFT' | 'PUBLISHED' | 'STOPPED';

/** Draft (never published) → published → stopped (`enabled = false`), spec 10 D1. */
export function typeStatus(type: Pick<RequestType, 'lifecycle' | 'enabled'>): TypeStatus {
  if (!type.enabled) return 'STOPPED';
  return type.lifecycle === 'DRAFT' ? 'DRAFT' : 'PUBLISHED';
}

/** Built-in (owned by a module) or company-defined. */
export const isBuiltIn = (type: Pick<RequestType, 'module'>) => !!type.module;

/** A never-published company draft may be deleted (`DELETE …/request-types/{id}`). */
export const isDeletableDraft = (type: RequestType) =>
  !type.module && type.lifecycle === 'DRAFT' && (type.published_form_version ?? null) === null;

export function TypeStatusBadge({ status }: { status: TypeStatus }) {
  const { t } = useApprovalsTranslation();
  if (status === 'PUBLISHED') {
    return (
      <Badge tone="success" icon={CircleCheckIcon}>
        {t('rd.status.published')}
      </Badge>
    );
  }
  if (status === 'DRAFT') {
    return (
      <Badge tone="info" icon={PencilLineIcon}>
        {t('rd.status.draft')}
      </Badge>
    );
  }
  return (
    <Badge tone="muted" icon={CircleMinusIcon}>
      {t('rd.status.stopped')}
    </Badge>
  );
}

/** «مدمج (الإجازات)» / «خاص بالشركة». */
export function useSourceLabel() {
  const { t } = useApprovalsTranslation();
  return (type: Pick<RequestType, 'module'>) =>
    type.module
      ? t('rd.source.builtin', { module: t(`rd.module.${type.module}`, { defaultValue: type.module }) })
      : t('rd.source.custom');
}

/** True when the audience has no rules and no lists (= every active employee). */
export function isAllEmployees(audience: Audience | null | undefined): boolean {
  if (!audience) return true;
  return (
    !(audience.legal_entity_ids?.length ?? 0) &&
    !(audience.org_unit_ids?.length ?? 0) &&
    !(audience.role_codes?.length ?? 0) &&
    !(audience.group_ids?.length ?? 0) &&
    !audience.min_service_months &&
    !(audience.include?.length ?? 0) &&
    !(audience.exclude?.length ?? 0)
  );
}

/** One line for the list: «كل الموظفين النشطين» / «حسب شروط (2)». */
export function useAudienceSummary() {
  const { t } = useApprovalsTranslation();
  return (audience: Audience | null | undefined) => {
    if (isAllEmployees(audience)) return t('rd.audience.all');
    const rules =
      (audience?.legal_entity_ids?.length ? 1 : 0) +
      (audience?.org_unit_ids?.length ? 1 : 0) +
      (audience?.role_codes?.length ? 1 : 0) +
      (audience?.group_ids?.length ? 1 : 0) +
      (audience?.min_service_months ? 1 : 0);
    return t('rd.audience.summary', { rules, include: audience?.include?.length ?? 0, exclude: audience?.exclude?.length ?? 0 });
  };
}

const NARROW_QUERY = '(max-width: 639px)';

function subscribeNarrow(onChange: () => void) {
  const query = window.matchMedia(NARROW_QUERY);
  query.addEventListener?.('change', onChange);
  return () => query.removeEventListener?.('change', onChange);
}

/** True below the `sm` breakpoint (390 px phones): lists become cards, the preview a full-screen sheet. */
export function useNarrow(): boolean {
  return useSyncExternalStore(
    subscribeNarrow,
    () => window.matchMedia(NARROW_QUERY).matches,
    () => false,
  );
}
