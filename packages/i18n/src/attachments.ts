import arAttachments from '../locales/ar/attachments.json' with { type: 'json' };
import enAttachments from '../locales/en/attachments.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `attachments` namespace (the one attachment control of all screens — T-0111 F2). Lazy: see LAZY_NAMESPACES. */
export const attachmentsResources = { ar: arAttachments, en: enAttachments } as const satisfies Record<Locale, unknown>;
