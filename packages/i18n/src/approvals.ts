import arApprovals from '../locales/ar/approvals.json' with { type: 'json' };
import enApprovals from '../locales/en/approvals.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `approvals` namespace (my requests, inbox, delegations, request types + chains — T-0113b). Lazy: see LAZY_NAMESPACES. */
export const approvalsResources = { ar: arApprovals, en: enApprovals } as const satisfies Record<Locale, unknown>;
