import type { Schemas } from '@datropix/api-client';

// The first page of a person's file (T-0210): one answer of the server, in parts that stand on their own.

export type EmployeeOverview = Schemas['EmployeeOverview'];
export type OverviewPartState = Schemas['OverviewPartState'];
export type PresenceStatus = Schemas['PresenceStatus'];
export type FileGap = Schemas['FileGap'];
export type EndingItem = Schemas['EndingItem'];

/** Tabs of the file that a missing or an ending thing belongs to; `form` = the page that edits the main data. */
export type GapPlace = 'form' | 'documents' | 'contract' | 'job' | 'personal';

export const GAP_PLACE: Record<FileGap, GapPlace> = {
  NATIONAL_ID: 'form',
  IQAMA_NUMBER: 'form',
  IDENTITY_DOCUMENT: 'documents',
  CONTRACT: 'contract',
  IBAN: 'form',
  MOBILE: 'form',
  BIRTH_DATE: 'form',
  ORG_UNIT: 'job',
  POSITION: 'job',
  MANAGER: 'job',
  MANAGER_INACTIVE: 'job',
  WORK_LOCATION: 'job',
  EMERGENCY_CONTACT: 'personal',
  NATIONAL_ADDRESS: 'personal',
};

/** Whoever stands at the top has no manager: a hint beside the list, never a gap in it. */
export function splitGaps(items: readonly FileGap[]): { gaps: FileGap[]; noManager: boolean } {
  return { gaps: items.filter((item) => item !== 'MANAGER'), noManager: items.includes('MANAGER') };
}

export const ENDING_TAB = {
  IDENTITY_DOCUMENT: 'documents',
  QUALIFICATION: 'qualifications',
  CONTRACT_END: 'contract',
  PROBATION_END: 'contract',
} as const satisfies Record<EndingItem['kind'], string>;

const failures = ({ attendance, leave }: EmployeeOverview['today']) =>
  Number(attendance.state === 'FAILED') + Number(leave.state === 'FAILED');

/**
 * The page after another try: the newest answer, but a part that was there before and failed this time
 * stays as it was. Where he is today follows from attendance and leave together, so those two stay together.
 */
export function mergeOverview(before: EmployeeOverview, after: EmployeeOverview): EmployeeOverview {
  const part = <T extends { state: OverviewPartState }>(was: T, is: T): T => (is.state === 'FAILED' && was.state === 'OPEN' ? was : is);
  return {
    ...after,
    today: failures(after.today) > failures(before.today) ? before.today : after.today,
    missing: part(before.missing, after.missing),
    ending: part(before.ending, after.ending),
    requests: part(before.requests, after.requests),
    tasks: part(before.tasks, after.tasks),
  };
}
