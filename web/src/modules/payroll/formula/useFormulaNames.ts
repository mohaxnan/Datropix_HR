import { currentLocale } from '@/app/i18n';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type FormulaPart, type Vocabulary, isolated, partText, sentenceOf } from './formulaModel';

/** How the parts of a formula are called in the language of the page. A code is never shown. */
export function useFormulaNames({ words, own, items }: Vocabulary) {
  const { t, i18n } = usePayrollTranslation();
  const english = currentLocale(i18n) === 'en';
  const pick = ({ name_ar, name_en }: { name_ar: string; name_en: string }) => (english ? name_en || name_ar : name_ar);
  const variable = (key: string) => words.variables.find((one) => one.key === key);

  function named(part: FormulaPart): string {
    if (part.type === 'NUMBER') return part.value;
    if (part.type === 'BOOLEAN') return t(`formula.boolean.${part.value ? 'yes' : 'no'}`);
    if (part.type === 'FUNCTION') return t(`formula.function.${part.name}`);
    const entered = part.type === 'ITEM' && part.code === own ? variable('FIXED_AMOUNT') : undefined;
    const found =
      entered ??
      (part.type === 'VARIABLE'
        ? variable(part.key)
        : part.type === 'ITEM'
          ? (words.items.find(({ code }) => code === part.code) ?? items.get(part.code))
          : part.type === 'TEXT'
            ? words.variables.flatMap(({ texts }) => texts).find(({ value }) => value === part.value)
            : undefined);
    return found ? pick(found) : t('formula.unknown');
  }

  const comma = t('formula.comma');
  return {
    pick,
    nameOf: (part: FormulaPart) => partText(part, comma, named),
    /** What a screen reader says: a sign is called by its name. */
    spoken: (part: FormulaPart) =>
      part.type === 'OPERATOR' ? t(`formula.sign.${part.name}`) : part.type === 'OPEN' || part.type === 'CLOSE' ? t(`formula.sign.${part.type}`) : partText(part, comma, named),
    sentence: (parts: readonly FormulaPart[]) => sentenceOf(parts, (part) => partText(part, comma, (one) => isolated(named(one)))),
  };
}
