/**
 * Whether the new hire's form holds entries he has not saved (T-0264 S3, u800-6): the space page sets it, the pre-hire
 * frame reads it before signing out. One page per pre-hire session, so one flag is enough.
 */
let unsaved = false;

export function setUnsavedEntries(value: boolean): void {
  unsaved = value;
}

export function hasUnsavedEntries(): boolean {
  return unsaved;
}
