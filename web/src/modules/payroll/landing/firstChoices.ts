import type { ApiClient } from '@datropix/api-client';
import { callApi } from '@/lib/apiResult';
import type { AttendanceSource } from '../payGroups/groupSettingsModel';
import { payGroupsApi } from '../payGroups/payGroupsApi';

/** What a new group chooses in the first step (T-0280 S6). */
export interface FirstChoices {
  /** Null = the calendar month (T-0288). */
  cutoffDay: number | null;
  payDay: number | null;
  /** Attendance goes into its runs; null = not touched, so the group follows the company. */
  attendance: boolean | null;
}

/** The group's own source: only when it wants something else than the company has. */
export function sourceOf(attendance: boolean | null, company: AttendanceSource | null): AttendanceSource | null {
  if (attendance === null || company === null || attendance === (company !== 'NONE')) return null;
  return attendance ? 'CONFIRMED_SHEET' : 'NONE';
}

/** Saves them on the group that was just made, keeping its other settings. False = not saved, or not known. */
export async function saveFirstChoices(client: ApiClient, groupId: string, wanted: { cutoff_day: number | null; pay_day: number | null; attendance_source: AttendanceSource | null }): Promise<boolean> {
  const now = await callApi(() => payGroupsApi.settings(client, groupId));
  if (!now.ok) return false;
  const { enabled, share_after_days, email } = now.data.payslip_sharing;
  const sent = await callApi(() => payGroupsApi.setSettings(client, groupId, { pay_day: wanted.pay_day, attendance_source: wanted.attendance_source, ...(wanted.cutoff_day === null ? {} : { cutoff_day: wanted.cutoff_day }), payslip_sharing: { enabled, share_after_days, email }, expected_version: now.data.version }));
  if (sent.ok) return true;
  // The answer may be lost and the choice saved.
  const after = await callApi(() => payGroupsApi.settings(client, groupId));
  return after.ok && (after.data.cutoff_day ?? null) === wanted.cutoff_day && after.data.pay_day === wanted.pay_day && after.data.attendance_source === wanted.attendance_source;
}
