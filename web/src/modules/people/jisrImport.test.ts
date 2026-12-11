import { describe, expect, it } from 'vitest';
import { MOCK_LEGAL_ENTITIES, MOCK_ORG_UNITS, MOCK_POSITIONS } from '@/mocks/peopleData';
import { excelSerial, sampleRows, sampleWorkbook } from '@/mocks/jisrSample';
import {
  autoMap,
  buildImportRows,
  excelSerialToCivilDate,
  findHeaderRow,
  parseDateCell,
  parseGender,
  parseMobile,
  splitFullName,
} from './jisrImport';
import { WorkbookError, readWorkbook } from './readWorkbook';

const CONTEXT = {
  legalEntityId: MOCK_LEGAL_ENTITIES[0]!.id,
  units: MOCK_ORG_UNITS,
  positions: MOCK_POSITIONS,
  today: '2026-12-11',
};

describe('Jisr import — cell parsing', () => {
  it('reads Excel serial days, Gregorian and Hijri text dates without a time zone', () => {
    expect(excelSerialToCivilDate(45000)).toBe('2023-03-15');
    expect(excelSerial('2024-02-01')).toBe(45323);
    expect(parseDateCell(45323)).toEqual({ gregorian: '2024-02-01', hijri: null });
    expect(parseDateCell('2024/2/1')).toEqual({ gregorian: '2024-02-01', hijri: null });
    expect(parseDateCell('01/02/2024')).toEqual({ gregorian: '2024-02-01', hijri: null });
    expect(parseDateCell('١٥/٠٣/١٩٩٢')).toEqual({ gregorian: '1992-03-15', hijri: null });
    const hijri = parseDateCell('1410-05-12 هـ');
    expect(hijri?.hijri).toBe('1410-05-12');
    expect(hijri?.gregorian).toMatch(/^1989-12-/);
    expect(parseDateCell('2024-02-30')).toBeNull();
    expect(parseDateCell('1410-13-01')).toBeNull();
    expect(parseDateCell('')).toBeNull();
  });

  it('reads gender, mobile and splits full names keeping compound names together', () => {
    expect(parseGender('ذكر')).toBe('MALE');
    expect(parseGender('Female')).toBe('FEMALE');
    expect(parseGender('?')).toBeNull();
    expect(parseMobile(501234567)).toBe('0501234567');
    expect(parseMobile('+966 50 123 4567')).toBe('+966501234567');
    expect(splitFullName('سالم عبد الله التجريبي')).toEqual(['سالم', 'عبد الله', '', 'التجريبي']);
    expect(splitFullName('Ahmad Saleh Omar Ali Almithali')).toEqual(['Ahmad', 'Saleh', 'Omar Ali', 'Almithali']);
    expect(splitFullName('Fahad')).toEqual(['Fahad', '', '', '']);
  });
});

describe('Jisr import — mapping and rows', () => {
  it('finds the header row under a title row and maps the columns by header words', () => {
    const rows = sampleRows();
    const header = findHeaderRow(rows);
    expect(header).toBe(1);
    const mapping = autoMap(rows[header]!);
    expect(mapping).toMatchObject({
      employee_code: 0,
      full_name_ar: 1,
      full_name_en: 2,
      gender: 3,
      nationality: 4,
      id_number: 5,
      birth_date: 6,
      hire_date: 7,
      mobile: 8,
      iban: 9,
      org_unit: 10,
      position: 11,
      first_name_ar: null,
    });
  });

  it('builds employee bodies for good rows and lists the problems of the others', () => {
    const rows = sampleRows();
    const result = buildImportRows(rows, 1, autoMap(rows[1]!), CONTEXT);
    expect(result.map((r) => r.line)).toEqual([3, 4, 5, 6]);

    const [salem, mona, fahad, repeat] = result;
    expect(salem!.errors).toEqual({});
    expect(salem!.input).toMatchObject({
      employee_code: 'S-001',
      first_name_ar: 'سالم',
      second_name_ar: 'عبد الله',
      family_name_ar: 'التجريبي',
      first_name_en: 'Salem',
      family_name_en: 'Altajribi',
      gender: 'MALE',
      nationality: 'SAU',
      national_id: '1000000017',
      iqama_number: null,
      hire_date: '2024-02-01',
      mobile: '0501234567',
      legal_entity_id: CONTEXT.legalEntityId,
      org_unit_id: MOCK_ORG_UNITS[2]!.id,
      position_id: MOCK_POSITIONS[1]!.id,
      birth_date: { hijri: '1410-05-12', calendar_source: 'HIJRI' },
    });

    expect(mona!.input).toMatchObject({
      iqama_number: '2000000025',
      national_id: null,
      nationality: 'EGY',
      gender: 'FEMALE',
      birth_date: { gregorian: '1992-03-15', calendar_source: 'GREGORIAN' },
      org_unit_id: MOCK_ORG_UNITS[4]!.id,
      position_id: null,
    });
    expect(mona!.warnings).toEqual(['people:import.warn.position']);

    expect(fahad!.input).toBeNull();
    expect(fahad!.errors).toMatchObject({
      family_name_ar: 'people:form.error.required',
      family_name_en: 'people:form.error.required',
      hire_date: 'people:form.error.required',
      nationality: 'people:form.error.country',
      id_number: 'people:form.error.national_id_prefix',
    });

    expect(repeat!.errors.employee_code).toBe('people:import.error.duplicateInFile');
    expect(repeat!.input).toBeNull();
  });

  it('marks every row when no legal entity is chosen', () => {
    const rows = sampleRows();
    const result = buildImportRows(rows, 1, autoMap(rows[1]!), { ...CONTEXT, legalEntityId: '' });
    expect(result.every((row) => row.errors.legal_entity_id === 'people:form.error.required')).toBe(true);
  });
});

describe('readWorkbook (SheetJS)', () => {
  it('reads the first sheet of a real .xlsx built in memory, dates as serial numbers', async () => {
    const sheet = await readWorkbook(sampleWorkbook());
    expect(sheet.sheetName).toBe('Employees');
    expect(sheet.rows[1]).toEqual(sampleRows()[1]);
    expect(sheet.rows[2]![7]).toBe(excelSerial('2024-02-01'));
    expect(sheet.rows[2]![5]).toBe(1000000017);
  });

  it('refuses a file that is not a workbook and an empty sheet', async () => {
    await expect(readWorkbook(new TextEncoder().encode('\u0000\u0001not a workbook').buffer as ArrayBuffer)).rejects.toBeInstanceOf(
      WorkbookError,
    );
    await expect(readWorkbook(sampleWorkbook([]))).rejects.toMatchObject({ reason: 'empty' });
  });
});
