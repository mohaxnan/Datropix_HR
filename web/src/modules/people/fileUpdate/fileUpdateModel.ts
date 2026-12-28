import type { Schemas } from '@datropix/api-client';

// Many employee files from one Excel file (T-0151 S2): what the screen needs to offer the columns and word the answers.

export type FileUpdateColumn = Schemas['FileUpdateColumn'];
export type FileUpdateResult = Schemas['FileUpdateResult'];
export type FileUpdateRow = Schemas['FileUpdateRow'];
export type FileUpdateChange = Schemas['FileUpdateChange'];

export const COLUMN_GROUPS = ['work', 'personal', 'address', 'emergency', 'pay'] as const;
export type ColumnGroup = (typeof COLUMN_GROUPS)[number];

interface ColumnRule {
  group: ColumnGroup;
  /** The field its problems are reported under. */
  field: string;
  /** Beside the list: `people.personal.read`, or `people.employee.read` for the whole company. */
  read: 'list' | 'personal' | 'company';
  /** The right that changes it: `people.employee.write` or `people.personal.write`. */
  write: 'employee' | 'personal';
}

const work = (field: string): ColumnRule => ({ group: 'work', field, read: 'list', write: 'employee' });
const home = (group: ColumnGroup, field: string): ColumnRule => ({ group, field, read: 'personal', write: 'personal' });
const pay = (field: string): ColumnRule => ({ group: 'pay', field, read: 'company', write: 'employee' });

/** Every column, in the order of the file, with the rights the contract names. */
const COLUMNS: Record<FileUpdateColumn, ColumnRule> = {
  WORK_EMAIL: work('work_email'),
  WORK_PHONE: work('work_phone'),
  WORK_PHONE_EXTENSION: work('work_phone_extension'),
  MOBILE: { group: 'personal', field: 'mobile', read: 'personal', write: 'employee' },
  PERSONAL_EMAIL: home('personal', 'personal_email'),
  ADDRESS_BUILDING_NO: home('address', 'national_address.building_no'),
  ADDRESS_STREET: home('address', 'national_address.street'),
  ADDRESS_DISTRICT: home('address', 'national_address.district'),
  ADDRESS_CITY: home('address', 'national_address.city'),
  ADDRESS_POSTAL_CODE: home('address', 'national_address.postal_code'),
  ADDRESS_ADDITIONAL_NO: home('address', 'national_address.additional_no'),
  ADDRESS_SHORT: home('address', 'national_address.short_address'),
  EMERGENCY_NAME: home('emergency', 'emergency_contact.name'),
  EMERGENCY_RELATIONSHIP: home('emergency', 'emergency_contact.relationship'),
  EMERGENCY_PHONE: home('emergency', 'emergency_contact.phone'),
  IBAN: pay('iban'),
  SALARY_DESTINATION: pay('salary_destination'),
  PAYROLL_CARD_NUMBER: pay('payroll_card_number'),
  FOREIGN_ACCOUNT: pay('foreign_account'),
  FOREIGN_BANK_BIC: pay('foreign_bank_bic'),
  FOREIGN_BANK_NAME: pay('foreign_bank_name'),
};
export const ALL_COLUMNS = Object.keys(COLUMNS) as FileUpdateColumn[];

export interface Rights {
  personalRead: boolean;
  personalWrite: boolean;
  employeeWrite: boolean;
  /** He reads every employee of the company (`limited: false` of the list's counts). */
  companyWide: boolean;
}

/** The columns he may both see and change; the server checks again. */
export function offeredColumns(rights: Rights): FileUpdateColumn[] {
  return ALL_COLUMNS.filter((code) => {
    const { read, write } = COLUMNS[code];
    const seen = read === 'list' || (read === 'personal' ? rights.personalRead : rights.companyWide);
    return seen && (write === 'employee' ? rights.employeeWrite : rights.personalWrite);
  });
}

export const groupOf = (code: FileUpdateColumn): ColumnGroup => COLUMNS[code].group;
export const fieldOf = (code: FileUpdateColumn): string => COLUMNS[code].field;

/** The column a problem is about, or null (another part of the employee's file). */
export const columnOfField = (field: string): FileUpdateColumn | null => ALL_COLUMNS.find((code) => fieldOf(code) === field) ?? null;

export interface ChangedRow {
  row: FileUpdateRow;
  changes: FileUpdateChange[];
}

/** The changed rows in two lists: where the salary goes, and the rest. A row with both is in each with its own part. */
export function changesApart(result: FileUpdateResult): { pay: ChangedRow[]; other: ChangedRow[] } {
  const part = (sensitive: boolean) =>
    result.rows
      .filter((row) => row.status === 'CHANGED')
      .map((row) => ({ row, changes: row.changes.filter((change) => change.sensitive === sensitive) }))
      .filter(({ changes }) => changes.length > 0);
  return { pay: part(true), other: part(false) };
}

/** How many values the rows clear. */
export const clearedValues = (rows: readonly ChangedRow[]) => rows.reduce((sum, { changes }) => sum + changes.filter((change) => change.new_value === null).length, 0);

export const rejectedRows = (result: FileUpdateResult) => result.rows.filter((row) => row.status === 'REJECTED');

/** Its stamp is of no use any more: only a new export helps. */
export const isOutdated = (row: FileUpdateRow) => row.problems.some(({ field, code }) => (field === 'row' && code === 'OUTDATED') || field === 'stamp');

/** The columns a refusal of the export names (`columns.<CODE>` NOT_ALLOWED). */
export function refusedExportColumns(details: ReadonlyArray<{ field: string; code: string }>): FileUpdateColumn[] {
  return ALL_COLUMNS.filter((code) => details.some((detail) => detail.field === `columns.${code}`));
}
