import type { ApiFailure } from '@/lib/apiResult';

// Exempting somebody from a penalty (T-0299, contract `ViolationExemptionInput`).

export const EXEMPT_REASON_MIN = 10;
export const EXEMPT_REASON_MAX = 300;

export function exemptReasonError(reason: string): string | null {
  const clean = reason.trim();
  if (!clean) return 'form.required';
  return clean.length < EXEMPT_REASON_MIN || clean.length > EXEMPT_REASON_MAX ? 'exempt.err.reason' : null;
}

/** `final`: nothing in the form can change the answer, so it closes and the page is read again. */
const REFUSALS: Record<string, { key: string; final: boolean }> = {
  OWN_VIOLATION_EXEMPTION: { key: 'exempt.err.own', final: true },
  NOT_APPROVED: { key: 'exempt.err.notApproved', final: true },
  ALREADY_EXEMPTED: { key: 'exempt.err.already', final: true },
  OBJECTION_OPEN: { key: 'exempt.err.objection', final: true },
  IN_RUN: { key: 'exempt.err.inRun', final: false },
  PAYROLL_BUSY: { key: 'exempt.err.busy', final: false },
};

/** What the server's refusal says, in our words; null = a failure without a reason of its own. */
export function exemptRefusal(failure: ApiFailure): { key: string; final: boolean } | null {
  const known = failure.details.map(({ code }) => REFUSALS[code]).find(Boolean);
  if (known) return known;
  return failure.details.some(({ field }) => field === 'reason') ? { key: 'exempt.err.reason', final: false } : null;
}
