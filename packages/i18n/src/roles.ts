import arRoles from '../locales/ar/roles.json' with { type: 'json' };
import enRoles from '../locales/en/roles.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `roles` namespace (roles and permissions, user access, who-can lookup). Lazy: see LAZY_NAMESPACES. */
export const rolesResources = { ar: arRoles, en: enRoles } as const satisfies Record<Locale, unknown>;
