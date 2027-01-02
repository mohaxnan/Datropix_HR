import type { AfterAction, AfterActionKind } from './approvalsTypes';

/**
 * What a path does once a request on it is approved (T-0236): it tells people, in the app or also by e-mail. The limits
 * are those of the server (`approvals::after_actions`).
 */
export const ACTION_KINDS: readonly AfterActionKind[] = ['NOTICE', 'EMAIL'];
export const MAX_ACTIONS = 10;
export const MAX_ACTION_ROLES = 10;
export const MAX_ACTION_PEOPLE = 20;
export const MAX_ACTION_TEXT = 500;

export interface ActionValues {
  kind: AfterActionKind | '';
  requester: boolean;
  subject: boolean;
  manager: boolean;
  role_codes: string[];
  membership_ids: string[];
  text_ar: string;
  text_en: string;
}
export type ActionErrors = { [K in 'kind' | 'to' | 'text_ar' | 'text_en']?: string };

export function newAction(): ActionValues {
  return { kind: '', requester: false, subject: false, manager: false, role_codes: [], membership_ids: [], text_ar: '', text_en: '' };
}

export function actionValues({ kind, to, text_ar, text_en }: AfterAction): ActionValues {
  return {
    kind,
    requester: !!to.requester,
    subject: !!to.subject,
    manager: !!to.manager,
    role_codes: [...(to.role_codes ?? [])],
    membership_ids: [...(to.membership_ids ?? [])],
    text_ar: text_ar ?? '',
    text_en: text_en ?? '',
  };
}

export const tellsSomebody = (action: ActionValues): boolean =>
  action.requester || action.subject || action.manager || action.role_codes.length > 0 || action.membership_ids.length > 0;

/** Characters as the server counts them: a letter outside the basic plane is one. */
const tooLong = (text: string): boolean => [...text.trim()].length > MAX_ACTION_TEXT;

export function validateAction(action: ActionValues): ActionErrors {
  const errors: ActionErrors = {};
  if (!action.kind) errors.kind = 'approvals:chains.after.needKind';
  if (!tellsSomebody(action)) errors.to = 'approvals:chains.after.needTo';
  if (tooLong(action.text_ar)) errors.text_ar = 'approvals:chains.after.textTooLong';
  if (tooLong(action.text_en)) errors.text_en = 'approvals:chains.after.textTooLong';
  return errors;
}

/** Only for an action that {@link validateAction} finds whole. */
export function toAfterAction({ kind, text_ar, text_en, ...to }: ActionValues): AfterAction {
  return { kind: kind || 'NOTICE', to, text_ar: text_ar.trim() || null, text_en: text_en.trim() || null };
}

/** `after_actions[1].to.membership_ids[0]` → `{ index: 1, field: 'to' }`. */
export function actionErrorPath(path: string): { index: number; field: keyof ActionErrors } | null {
  const match = /^after_actions\[(\d+)\]\.(kind|to|text_ar|text_en)\b/.exec(path);
  return match ? { index: Number(match[1]), field: match[2] as keyof ActionErrors } : null;
}
