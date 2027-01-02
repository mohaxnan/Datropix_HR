/**
 * The payroll words are one JSON file per language, and too many for one file of the site. The build serves that file in
 * parts (`payrollWords` in vite.config.ts), and a page loads the parts it shows. The JSON files know nothing of this.
 *
 * A path names a group of words or a part of one; the longest path that fits a word decides. What is not named here is
 * in `base`, which every payroll screen has: a new group of words is never missing, only loaded more often than needed.
 */
export const WORD_PARTS = ['base', 'work', 'run', 'settings'] as const;
export type WordPart = (typeof WORD_PARTS)[number];

const PATHS: Record<WordPart, readonly string[]> = {
  // Small words of the other parts that many screens show.
  base: [
    'groups.badge', 'groups.nobody',
    'paySettings.cards', 'paySettings.currency', 'paySettings.cutoff', 'paySettings.effect', 'paySettings.items.form.and',
    'paySettings.items.pay', 'paySettings.payDay', 'paySettings.people', 'paySettings.sharing', 'paySettings.sheet', 'paySettings.window',
    'runPage.close', 'runPage.figures', 'runPage.line', 'runPage.path', 'runPage.period', 'runPage.stage',
  ],
  // The payroll screens around a run: the list, the month, what waits, corrections, holds.
  work: [
    'amountsRight', 'calc', 'drop', 'fix', 'groups', 'holds', 'landing', 'move', 'moveDiff', 'outsideRun', 'overtime', 'payMonth',
    'payments', 'person', 'runAttendance', 'sickReview', 'skip', 'stops', 'tools', 'view', 'waiting', 'withoutSheet',
  ],
  // One run, with the employee's pay that opens from it.
  run: [
    'addedPeople', 'allowed', 'approvalProgress', 'bar', 'byHand', 'carried', 'cell', 'cellDrawer', 'closed', 'columnRule', 'court',
    'del', 'diff', 'download', 'editSalary', 'excel', 'fact', 'files', 'gosi', 'hist', 'hs', 'lastFile', 'late', 'lateJoiners',
    'legal', 'lock', 'lost', 'many', 'money', 'notes', 'open', 'panel', 'payslipDrawer', 'pick', 'pre', 'print', 'reopen', 'row',
    'runLoans', 'runLog', 'runPage', 'salaryChanges', 'send', 'table', 'twice', 'unpaidRaises', 'unread', 'wide', 'workDays',
  ],
  settings: ['basis', 'join', 'paySettings'],
};

const PART_OF = new Map(WORD_PARTS.flatMap((part) => PATHS[part].map((path) => [path, part] as const)));

/** The paths of the table, for the test that each of them still names words. */
export const TABLE_PATHS = [...PART_OF.keys()];

/** The part that holds a word, by its key. */
export function partOf(key: string): WordPart {
  const steps = key.split('.');
  for (let length = steps.length; length > 0; length -= 1) {
    const part = PART_OF.get(steps.slice(0, length).join('.'));
    if (part) return part;
  }
  return 'base';
}

export type Words = { [key: string]: string | Words };

/** The words of one part, in the shape of the whole file. */
export function wordsOf(words: Words, part: WordPart, at = ''): Words {
  const kept: Words = {};
  for (const [key, value] of Object.entries(words)) {
    const path = at ? `${at}.${key}` : key;
    if (typeof value === 'string') {
      if (partOf(path) === part) kept[key] = value;
      continue;
    }
    const inside = wordsOf(value, part, path);
    if (Object.keys(inside).length > 0) kept[key] = inside;
  }
  return kept;
}
