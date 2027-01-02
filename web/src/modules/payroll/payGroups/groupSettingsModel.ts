import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { payGroupsApi } from './payGroupsApi';
import type { SavedPart } from './useSavedPart';

/**
 * What a pay group chooses for itself (T-0280 S1, `/v1/payroll/pay-groups/{id}/settings`). The page saves the pay day, the
 * cut-off day, the attendance source and the sharing of payslips apart; the server takes all of them at once, against one `version`, so the
 * other parts are sent as the server has them.
 */

export type GroupSettings = Schemas['PayGroupSettings'];
export type AttendanceSource = Schemas['SheetAttendanceSource'];
export type Sharing = Schemas['PayslipSharing'];

export const SOURCES: readonly AttendanceSource[] = ['CONFIRMED_SHEET', 'LIVE', 'NONE'];
export const PAY_DAYS: readonly number[] = Array.from({ length: 31 }, (_, index) => index + 1);
/** Days after the pay day; the server takes 0-31. */
export const SHARE_DAYS: readonly number[] = Array.from({ length: 32 }, (_, index) => index);

const partOf = <D>(read: (now: GroupSettings) => D, write: (draft: D) => Partial<GroupSettings>): SavedPart<GroupSettings, D> => ({
  read,
  same: (a, b) => JSON.stringify(a) === JSON.stringify(b),
  load: (client, now) => payGroupsApi.settings(client, now.pay_group_id),
  send: (client, now, draft) => {
    const changed = write(draft);
    const { pay_day, attendance_source, payslip_sharing } = { ...now, ...changed };
    // Left out the cut-off day stays: a server of the release before does not know it.
    return payGroupsApi.setSettings(client, now.pay_group_id, { pay_day, attendance_source, payslip_sharing, ...('cutoff_day' in changed ? { cutoff_day: changed.cutoff_day } : {}), expected_version: now.version });
  },
});

export const PAY_DAY = partOf<number | null>((now) => now.pay_day, (pay_day) => ({ pay_day }));
export const CUTOFF = partOf<number | null>((now) => now.cutoff_day ?? null, (cutoff_day) => ({ cutoff_day }));
export const SOURCE = partOf<AttendanceSource | null>((now) => now.attendance_source, (attendance_source) => ({ attendance_source }));
export const SHARING = partOf<Sharing>(
  ({ payslip_sharing: { enabled, share_after_days, email } }) => ({ enabled, share_after_days, email }),
  (payslip_sharing) => ({ payslip_sharing }),
);

/** 400 OUT_OF_RANGE on the pay day or on the days of sharing. */
export const outOfRange = (failure: ApiFailure | null, field: 'pay_day' | 'payslip_sharing.share_after_days'): boolean =>
  !!failure && failure.details.some((one) => one.field === field && one.code === 'OUT_OF_RANGE');
