/**
 * Reads the first sheet of an .xlsx file in the browser with SheetJS Community Edition (Apache-2.0,
 * official build from cdn.sheetjs.com — the npm-registry copy is outdated). The library is loaded on
 * demand, so only the import page pays for it. The file never leaves the browser.
 */
export interface SheetData {
  sheetName: string;
  /** Rows of cells: text, numbers (dates stay Excel serial numbers), booleans or ''. */
  rows: unknown[][];
}

export class WorkbookError extends Error {
  readonly reason: 'unreadable' | 'empty';
  constructor(reason: 'unreadable' | 'empty') {
    super(reason);
    this.reason = reason;
  }
}

/** An .xlsx file is a ZIP archive: it starts with `PK\x03\x04`. Anything else is refused before parsing. */
function isZip(data: ArrayBuffer): boolean {
  const head = new Uint8Array(data, 0, Math.min(4, data.byteLength));
  return head.length === 4 && head[0] === 0x50 && head[1] === 0x4b && head[2] === 0x03 && head[3] === 0x04;
}

export async function readWorkbook(data: ArrayBuffer): Promise<SheetData> {
  if (!isZip(data)) throw new WorkbookError('unreadable');
  const XLSX = await import('xlsx');
  let workbook: ReturnType<typeof XLSX.read>;
  try {
    // cellDates off: dates arrive as serial numbers and are converted without any time zone.
    workbook = XLSX.read(data, { type: 'array', cellDates: false, cellFormula: false, cellHTML: false, dense: true });
  } catch {
    throw new WorkbookError('unreadable');
  }
  const sheetName = workbook.SheetNames[0];
  const sheet = sheetName ? workbook.Sheets[sheetName] : undefined;
  if (!sheetName || !sheet) throw new WorkbookError('empty');
  const rows = XLSX.utils.sheet_to_json<unknown[]>(sheet, { header: 1, raw: true, defval: '', blankrows: false });
  if (rows.length === 0) throw new WorkbookError('empty');
  return { sheetName, rows };
}
