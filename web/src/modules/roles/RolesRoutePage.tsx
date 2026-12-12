import { usePathname } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { ComparePage } from './ComparePage';
import { LookupPage } from './LookupPage';
import { RolePage } from './RolePage';
import { UserAccessPage } from './UserAccessPage';
import { useRolesTranslation } from './useRolesTranslation';

/** Path → id: `/admin/roles/<code>`, `/admin/roles/compare`, `/admin/roles/lookup`. */
export function rolePathTarget(
  pathname: string,
): { kind: 'compare' } | { kind: 'lookup' } | { kind: 'role'; code: string } | null {
  const rest = pathname.replace(/\/+$/, '').slice('/admin/roles/'.length);
  if (!rest || rest.includes('/')) return null;
  if (rest === 'compare') return { kind: 'compare' };
  if (rest === 'lookup') return { kind: 'lookup' };
  return { kind: 'role', code: decodeURIComponent(rest) };
}

/** `/admin/users/<membership_id>/access` → the membership id. */
export function userAccessTarget(pathname: string): string | null {
  const match = /^\/admin\/users\/([0-9a-f-]{36})\/access\/?$/i.exec(pathname);
  return match ? match[1]!.toLowerCase() : null;
}

/** The pages under `/admin/roles/` (one lazy chunk with the roles list). */
export function RolesRoutePage() {
  const { t } = useRolesTranslation();
  const pathname = usePathname();
  const target = rolePathTarget(pathname);
  if (!target) return <InlineMessage tone="warning">{t('role.notFound')}</InlineMessage>;
  if (target.kind === 'compare') return <ComparePage />;
  if (target.kind === 'lookup') return <LookupPage />;
  return <RolePage key={target.code} code={target.code} />;
}

export function UserAccessRoutePage() {
  const pathname = usePathname();
  const id = userAccessTarget(pathname);
  // An unknown path shape answers like an unknown user (the page shows "not found").
  return <UserAccessPage membershipId={id ?? '00000000-0000-0000-0000-000000000000'} />;
}
