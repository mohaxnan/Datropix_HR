import * as XLSX from 'xlsx';
import { syntheticIban } from './synthetic';

/**
 * A SYNTHETIC "employee export" workbook for the Jisr import tests: made-up people, numbers and
 * dates only, built in memory with SheetJS (no file in the repo). Header titles are common HR column
 * words, not a copy of any real export.
 */
export const SAMPLE_HEADERS = [
  'رقم الموظف',
  'الاسم بالعربي',
  'الاسم بالانجليزي',
  'الجنس',
  'الجنسية',
  'رقم الهوية/الإقامة',
  'تاريخ الميلاد',
  'تاريخ التعيين',
  'رقم الجوال',
  'الآيبان',
  'القسم',
  'المسمى الوظيفي',
];

/** Excel serial day of a civil date (1900 date system). */
export function excelSerial(civilDate: string): number {
  return Math.round((Date.parse(`${civilDate}T00:00:00Z`) - Date.parse('1899-12-30T00:00:00Z')) / 86_400_000);
}

export function sampleRows(): unknown[][] {
  return [
    ['تقرير الموظفين'], // a title row above the header, as exports often have
    SAMPLE_HEADERS,
    ['S-001', 'سالم عبد الله التجريبي', 'Salem Abdullah Altajribi', 'ذكر', 'سعودي', 1000000017, '1410-05-12', excelSerial('2024-02-01'), 501234567, syntheticIban('000000000000000001'), 'المالية', 'محاسب'],
    ['S-002', 'منى النموذجي', 'Mona Alnamuthaji', 'أنثى', 'مصرية', '2000000025', '15/03/1992', '2023-09-17', '0559876543', '', 'Riyadh Branch', 'Unknown Title'],
    ['S-003', 'فهد', 'Fahad', 'ذكر', 'Atlantis', '3000000000', '', '', '', '', '', ''], // bad ID, no family name, no start date
    ['S-001', 'تكرار الرقم', 'Repeat Code', 'ذكر', 'SAU', '1000000033', '', '2024-01-01', '', '', '', ''], // duplicate code in file
    [],
  ];
}

/** The sample as .xlsx bytes. */
export function sampleWorkbook(rows: unknown[][] = sampleRows()): ArrayBuffer {
  const sheet = XLSX.utils.aoa_to_sheet(rows);
  const book = XLSX.utils.book_new();
  XLSX.utils.book_append_sheet(book, sheet, 'Employees');
  return XLSX.write(book, { type: 'array', bookType: 'xlsx' }) as ArrayBuffer;
}
