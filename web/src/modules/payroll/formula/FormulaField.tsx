import { type FocusEvent, type KeyboardEvent, type MouseEvent, useId, useRef, useState } from 'react';
import { ChevronDownIcon, InfoIcon, Trash2Icon } from 'lucide-react';
import { Direction } from 'radix-ui';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { FormulaPicker, type PickerChoice } from './FormulaPicker';
import { type Draft, type Frame, type FormulaPart, type FormulaProblem, FUNCTIONS, OFFERED_MORE_SIGNS, OFFERED_SIGNS, type Vocabulary, commit, insert, insertFunction, isLoose, isolated, moveTo, offeredVariables, remove, signText, step, type } from './formulaModel';
import { useFormulaNames } from './useFormulaNames';

/** From this many characters on the sentence starts folded. */
const LONG_SENTENCE = 200;

/** While somebody is still writing, these only say that he is not done. */
const UNFINISHED: ReadonlySet<string> = new Set(['EMPTY', 'ENDS_WITH_OPERATOR', 'OPEN_WITHOUT_CLOSE']);

/**
 * The formula of a pay item (T-0280 S3), the same field on every tab: the parts stand in a row with a cursor between them.
 * Digits and signs are typed, names come from the lists. The field decides nothing: `problems` comes from who holds the value.
 * `whole`: functions, conditions and comparisons too, from a third list or typed by their English names (T-0280 S3n).
 */
export function FormulaField({ label, known, value, problems, checking, shown, disabled = false, frame, sentence: ofServer, whole = false, foldable = false, unfolded = false, notes = true, onDropped, onChange }: { label: string; known: Vocabulary; value: readonly FormulaPart[]; problems: readonly FormulaProblem[]; /** Under the field, e.g. that the server could not be asked. */ checking?: string | null; /** The problems are shown although nobody was in the field yet (after "save"). */ shown: boolean; disabled?: boolean; /** Fixed parts around what is written here: the sentence says the whole. */ frame?: Frame | null; /** The whole formula in words as the server says it, where the fixed part is not known here; null: not known yet. */ sentence?: string | null; whole?: boolean; /** The sentence opens and closes. */ foldable?: boolean; /** It is open at first. */ unfolded?: boolean; /** What its variables mean, under it; false: whoever holds it says that elsewhere. */ notes?: boolean; /** True while the field says that letters were dropped: what he typed is not all in the value. */ onDropped?: (dropped: boolean) => void; onChange: (parts: readonly FormulaPart[]) => void }) {
  const { t } = usePayrollTranslation();
  const forwardKey = Direction.useDirection() === 'rtl' ? 'ArrowLeft' : 'ArrowRight';
  const names = useFormulaNames(known);
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const [place, setPlace] = useState(value.length);
  const [typed, setTyped] = useState('');
  const [wasIn, setWasIn] = useState(false);
  const [inside, setInside] = useState(false);
  const [said, setSaid] = useState('');
  const [refused, setRefused] = useState(false);
  /** Letters that were no name when the cursor left them. */
  const [dropped, setDropped] = useState('');
  const draft: Draft = { parts: value, at: Math.min(place, value.length), typed };

  function apply(next: Draft, say?: string) {
    setPlace(next.at);
    setTyped(next.typed);
    setRefused(false);
    if (next.parts !== value) onChange(next.parts);
    setSaid(say ?? '');
  }
  const where = ({ parts, at }: Draft) => {
    if (parts.length === 0) return t('formula.at.empty');
    if (at === 0) return t('formula.at.start', { name: names.spoken(parts[0]!) });
    return at === parts.length ? t('formula.at.end', { name: names.spoken(parts[at - 1]!) }) : t('formula.at.between', { before: names.spoken(parts[at - 1]!), after: names.spoken(parts[at]!) });
  };
  const move = (next: Draft) => apply(next, where(next));
  /** The cursor leaves what is being typed. Letters that are no name are not kept, and that is said. */
  function leaving() {
    const loose = isLoose(draft);
    setDropped(loose ? typed : '');
    onDropped?.(loose);
  }

  function take(side: 'before' | 'after') {
    const { draft: next, part } = remove(draft, side);
    if (part) apply(next, t('formula.removed', { name: names.spoken(part) }));
  }

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    const { selectionStart, selectionEnd } = event.currentTarget;
    const atStart = selectionStart === 0 && selectionEnd === 0;
    const atEnd = selectionStart === typed.length;
    const { key } = event;
    if (event.nativeEvent.isComposing || event.metaKey || event.ctrlKey || event.altKey) return;
    if (key === 'Enter') {
      // Turns the number into a part; the form is sent with its own button.
      event.preventDefault();
      if (isLoose(draft)) setRefused(true);
      else if (typed) move(commit(draft));
    } else if (key === 'Backspace' && atStart) {
      event.preventDefault();
      take('before');
    } else if (key === 'Delete' && atEnd) {
      event.preventDefault();
      take('after');
    } else if ((key === 'ArrowLeft' && atStart) || (key === 'ArrowRight' && atEnd)) {
      // The digits run from left to right on every page: the left side of them is ahead in Arabic.
      event.preventDefault();
      leaving();
      move(step(draft, key === forwardKey));
    } else if ((key === 'Home' || key === 'End') && !typed) {
      event.preventDefault();
      move(moveTo(draft, key === 'Home' ? 0 : value.length));
    }
  }

  function onText(text: string) {
    const next = type(draft, text, whole);
    setDropped('');
    onDropped?.(false);
    if (!next) {
      setRefused(true);
      return;
    }
    apply(next);
  }

  /** The cursor goes to the side of the part that was pressed, or to the end. */
  function onPress(event: MouseEvent<HTMLDivElement>) {
    if (disabled || event.target === input.current) return;
    // The number that is being typed would become a part first, and every place would be another one.
    event.preventDefault();
    input.current?.focus();
    leaving();
    const chip = (event.target as HTMLElement).closest<HTMLElement>('[data-part]');
    if (!chip) {
      move(moveTo(draft, value.length));
      return;
    }
    const box = chip.getBoundingClientRect();
    const rightHalf = event.clientX > box.x + box.width / 2;
    move(moveTo(draft, Number(chip.dataset.part) + (rightHalf === (forwardKey === 'ArrowRight') ? 1 : 0)));
  }

  function onBlur(event: FocusEvent<HTMLDivElement>) {
    if (typed) {
      leaving();
      apply(commit(draft));
    }
    if (event.currentTarget.contains(event.relatedTarget)) return;
    setInside(false);
    setWasIn(true);
    setRefused(false);
  }

  const wrong = wasIn || shown ? problems.filter(({ code }) => !(inside && !shown && UNFINISHED.has(code)) && !(typed && UNFINISHED.has(code))) : [];
  const badPlaces = new Set(wrong.map(({ at }) => at));
  const chip = (part: FormulaPart, at: number) => {
    const sign = signText(part);
    return (
      <span
        key={at}
        data-part={at}
        className={cn(
          'inline-flex min-h-7 cursor-text items-center rounded-input px-1 text-sm select-none',
          sign || part.type === 'COMMA' ? 'min-w-5 justify-center font-semibold' : 'border border-border bg-muted px-2',
          badPlaces.has(at) && 'bg-danger-bg text-danger-fg ring-1 ring-danger-border',
        )}
      >
        {/* A bracket follows the page, so that it opens towards what comes after it; a name or a number keeps its own direction. */}
        {sign ? <span>{sign}</span> : <bdi className="wrap-anywhere">{names.nameOf(part)}</bdi>}
      </span>
    );
  };
  const sentence = value.length === 0 ? '' : ofServer !== undefined ? (ofServer ?? '') : names.sentence([...(frame?.before ?? []), ...value, ...(frame?.after ?? [])]);
  function circleText({ code, items = [], group }: FormulaProblem): string | null {
    const circle = items.flatMap((one) => known.items.get(one) ?? []).map((item) => `«${isolated(names.pick(item))}»`);
    if (code !== 'CIRCLE' || circle.length === 0) return null;
    const list = circle.join(t('paySettings.items.form.and'));
    return group ? t('formula.circleInGroup', { names: list, group: isolated(group) }) : t('formula.circle', { names: list });
  }
  const errors = wrong.map((problem) => ({
    key: `${problem.at}-${problem.code}`,
    text: circleText(problem) ?? t(`formula.problem.${problem.code}`),
  }));
  const variables: PickerChoice[] = [
    ...offeredVariables(known.words).map((one) => ({ key: `v-${one.key}`, part: { type: 'VARIABLE', key: one.key } as const, name: names.pick(one), about: names.aboutOf(one), also: `${one.name_ar} ${one.name_en}` })),
    ...known.words.items.map((one) => ({ key: `i-${one.code}`, part: { type: 'ITEM', code: one.code } as const, name: names.pick(one), also: `${one.name_ar} ${one.name_en}` })),
  ];
  const functions: PickerChoice[] = [
    ...FUNCTIONS.map((name) => ({ key: name, part: { type: 'FUNCTION', name } as const, name: names.spoken({ type: 'FUNCTION', name }), about: t(`formula.functionAbout.${name}`), also: name })),
    ...([true, false] as const).map((value) => ({ key: String(value), part: { type: 'BOOLEAN', value } as const, name: names.spoken({ type: 'BOOLEAN', value }), also: String(value) })),
  ];
  const signs: PickerChoice[] = [...OFFERED_SIGNS, ...(whole ? OFFERED_MORE_SIGNS : [])].map(({ key, part }) => ({ key, part, name: names.spoken(part), sign: signText(part) ?? t('formula.comma'), also: key }));
  function choose({ part }: PickerChoice) {
    setDropped('');
    onDropped?.(false);
    apply(part.type === 'FUNCTION' ? insertFunction(draft, part) : insert(draft, part), t('formula.added', { name: names.spoken(part) }));
  }
  const focus = () => input.current?.focus();
  const warning = refused ? t(whole ? 'formula.onlyWhole' : 'formula.onlySigns') : dropped ? t('formula.dropped', { word: isolated(dropped) }) : null;
  const blank = value.length === 0 && !typed;
  const full = value.length >= known.words.max_parts;

  return (
    <div className="flex flex-col gap-2" onFocus={() => setInside(true)} onBlur={onBlur} data-formula="">
      <label htmlFor={id} className="sr-only">
        {label}
      </label>
      <div className={cn('rounded-input border border-input bg-card focus-within:ring-2 focus-within:ring-ring focus-within:ring-offset-2 focus-within:ring-offset-background', errors.length > 0 && 'border-danger-border')}>
        {/* The keyboard works in the box for typing; pressing a part only moves the cursor there. */}
        <div
          onMouseDown={onPress}
          className={cn(
            'flex min-h-20 cursor-text flex-wrap content-start items-center gap-x-1 gap-y-1.5 rounded-t-input p-2 outline-none',
              disabled && 'cursor-not-allowed opacity-60',
          )}
        >
          {value.slice(0, draft.at).map(chip)}
          <input
            ref={input}
            id={id}
            type="text"
            dir={blank ? undefined : 'ltr'}
            inputMode={whole ? 'text' : 'decimal'}
            autoCapitalize={whole ? 'characters' : undefined}
            spellCheck={false}
            autoComplete="off"
            disabled={disabled}
            value={typed}
            size={Math.max(typed.length, 1)}
            placeholder={blank ? t('formula.placeholder') : undefined}
            aria-required="true"
            aria-invalid={errors.length > 0 || undefined}
            aria-describedby={[`${id}-hint`, sentence ? `${id}-sentence` : null, errors.length > 0 ? `${id}-error` : null].filter(Boolean).join(' ')}
            className={cn('h-7 min-w-3 scroll-my-44 bg-transparent px-0.5 text-sm outline-none placeholder:text-muted-foreground', blank ? 'w-full' : 'field-sizing-content max-w-full')}
            onChange={({ target }) => onText(target.value)}
            onKeyDown={onKeyDown}
          />
          {value.slice(draft.at).map((part, index) => chip(part, draft.at + index))}
        </div>
        <div className="flex flex-wrap gap-2 border-t border-border p-2">
          <FormulaPicker label={t('formula.addVariable')} search={t('formula.searchVariable')} empty={t('formula.noVariable')} choices={variables} disabled={disabled || full} onOpen={() => setSaid('')} onChoose={choose} onChosen={focus} />
          <FormulaPicker label={t('formula.addSign')} search={t('formula.searchSign')} empty={t('formula.noSign')} choices={signs} disabled={disabled || full} onOpen={() => setSaid('')} onChoose={choose} onChosen={focus} />
          {whole ? <FormulaPicker label={t('formula.addFunction')} search={t('formula.searchFunction')} empty={t('formula.noFunction')} choices={functions} disabled={disabled || full} onOpen={() => setSaid('')} onChoose={choose} onChosen={focus} /> : null}
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="border-danger-border text-danger-fg hover:bg-danger-bg hover:text-danger-fg max-md:h-11"
            disabled={disabled || (value.length === 0 && !typed)}
            onClick={() => {
              setDropped('');
              onDropped?.(false);
              apply({ parts: [], at: 0, typed: '' }, t('formula.cleared'));
              focus();
            }}
          >
            <Trash2Icon aria-hidden="true" />
            {t('formula.clear')}
          </Button>
        </div>
      </div>
      {/* How to type is shown from the first visit on; gone again when he leaves, it would move the button he is pressing. */}
      <p id={`${id}-hint`} className={cn('text-xs', warning ? 'text-warning-fg' : 'text-muted-foreground', !warning && !inside && !wasIn && 'sr-only')}>
        {warning ?? t(whole ? 'formula.hintWhole' : 'formula.hint')}
      </p>
      <p role="status" aria-live="polite" className="sr-only">
        {warning ?? said}
      </p>
      {errors.length > 0 ? (
        <ul id={`${id}-error`} role="alert" className="flex flex-col gap-0.5 text-xs font-medium text-danger-fg">
          {errors.map(({ key, text }) => (
            <li key={key}>{text}</li>
          ))}
        </ul>
      ) : checking ? (
        <p className="text-xs text-muted-foreground">{checking}</p>
      ) : null}
      {sentence ? <FormulaSentence id={`${id}-sentence`} text={sentence} foldable={foldable} unfolded={unfolded} /> : null}
      {notes ? <FormulaNotes known={known} parts={value} /> : null}
    </div>
  );
}

/** What the variables of a formula mean where their names could mislead. */
export function FormulaNotes({ known, parts }: { known: Vocabulary; parts: readonly FormulaPart[] }) {
  const notes = useFormulaNames(known).notes(parts);
  if (notes.length === 0) return null;
  return (
    <dl className="flex flex-col gap-1.5 text-xs text-muted-foreground" data-formula-notes="">
      {notes.map(({ key, name, about }) => (
        <div key={key}>
          <dt className="font-medium text-foreground">{name}</dt>
          <dd>{about}</dd>
        </div>
      ))}
    </dl>
  );
}

/** The formula in words; a long one is folded first. `foldable`: behind its title, closed at first unless `unfolded`. */
export function FormulaSentence({ id, text, title, foldable = false, unfolded = false }: { id?: string; text: string; title?: string; foldable?: boolean; unfolded?: boolean }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(unfolded);
  const long = text.length >= LONG_SENTENCE;
  if (foldable) {
    return (
      <div className="rounded-input border border-border bg-card px-3 text-sm" data-formula-sentence="">
        <button type="button" aria-expanded={open} className="flex min-h-11 w-full items-center gap-2 text-start font-semibold" onClick={() => setOpen(!open)}>
          <ChevronDownIcon aria-hidden="true" className={cn('size-4 shrink-0 transition-transform motion-reduce:transition-none', open && 'rotate-180')} />
          {title ?? t('formula.sentence')}
        </button>
        <p id={id} hidden={!open} className="pb-2 wrap-anywhere">
          {text}
        </p>
      </div>
    );
  }
  return (
    <div className="flex gap-2 rounded-input border border-s-4 border-border border-s-muted-foreground bg-card px-3 py-2 text-sm" data-formula-sentence="">
      <InfoIcon aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
      <div className="min-w-0">
        {/* The formula speaks for itself; a title says whose it is when it is not the one written here. */}
        <p className={title ? 'font-medium' : 'sr-only'}>{title ?? t('formula.sentence')}</p>
        <p id={id} className={cn('wrap-anywhere', long && !open && 'line-clamp-2')}>
          {text}
        </p>
        {long ? (
          <button type="button" aria-expanded={open} className="inline-flex min-h-9 items-center font-medium underline underline-offset-4 max-md:min-h-11" onClick={() => setOpen(!open)}>
            {t(open ? 'formula.fold' : 'formula.unfold')}
          </button>
        ) : null}
      </div>
    </div>
  );
}
