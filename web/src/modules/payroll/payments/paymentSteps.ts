import { RecordPaymentDialog, UndoPaymentDialog } from './PaymentDialogs';
import { RecordReceiptDialog, UndoReceiptDialog } from './ReceiptDialogs';

/** The four things HR records or takes back; the same names are the keys of their words (`payments.<step>`). */
export type PaymentStep = 'record' | 'undo' | 'receipt' | 'receiptUndo';

export const DIALOGS = {
  record: RecordPaymentDialog,
  undo: UndoPaymentDialog,
  receipt: RecordReceiptDialog,
  receiptUndo: UndoReceiptDialog,
} as const;
