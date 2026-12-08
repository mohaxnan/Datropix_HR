import { RuleTester } from 'eslint';
import tseslint from 'typescript-eslint';
import { afterAll, describe, it } from 'vitest';
import logicalPropertiesOnly from './logical-properties-only.js';
import noHardcodedDesignValues from './no-hardcoded-design-values.js';

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;
RuleTester.itOnly = it.only;

const ruleTester = new RuleTester({
  languageOptions: {
    parser: tseslint.parser,
    parserOptions: { ecmaFeatures: { jsx: true } },
  },
});

ruleTester.run('logical-properties-only', logicalPropertiesOnly, {
  valid: [
    '<div className="ms-2 me-4 ps-8 pe-2 start-2 end-0 border-s border-e rounded-s-md text-start" />',
    '<div className="md:ms-auto focus:start-4 inset-x-0 top-4 mx-auto px-4" />',
    '<div style={{ marginInlineStart: 8, insetInlineEnd: 0 }} />',
    'const label = "Leftover balance";',
    'const cls = `ps-${size} text-end`;',
    // Horizontal translation is fine when both directions are stated explicitly.
    '<div className="ltr:translate-x-2 rtl:-translate-x-2" />',
    '<div className="translate-x-2 rtl:-translate-x-2" />',
    '<div className="translate-y-2 -translate-y-1" />',
    // T-0027: vertical gradients are direction-neutral; horizontal ones need both directions stated.
    '<div className="bg-linear-to-b from-primary to-card" />',
    '<div className="bg-linear-180 bg-linear-0 bg-linear-to-t" />',
    '<div className="ltr:bg-linear-to-r rtl:bg-linear-to-l from-primary" />',
    '<div className="bg-linear-45 rtl:-bg-linear-45" />',
    'const g = "linear-gradient(to bottom, var(--a), var(--b))";',
    'const g = "linear-gradient(180deg, var(--a), var(--b))";',
  ],
  invalid: [
    { code: '<div className="ml-2" />', errors: [{ messageId: 'utility' }] },
    { code: '<div className="md:pr-4" />', errors: [{ messageId: 'utility' }] },
    { code: '<div className="-left-2 right-0" />', errors: [{ messageId: 'utility' }, { messageId: 'utility' }] },
    { code: '<div className="border-l-4 rounded-tr-md" />', errors: [{ messageId: 'utility' }, { messageId: 'utility' }] },
    { code: '<p className="text-left" />', errors: [{ messageId: 'utility' }] },
    { code: 'const c = cn("float-right");', errors: [{ messageId: 'utility' }] },
    { code: '<Sheet side="left" />', errors: [{ messageId: 'utility' }] },
    { code: 'const c = `mr-${n}`;', errors: [{ messageId: 'utility' }] },
    { code: 'const c = `px-2 ${a} pl-4`;', errors: [{ messageId: 'utility' }] },
    { code: '<div style={{ marginLeft: 8 }} />', errors: [{ messageId: 'styleKey' }] },
    { code: '<div style={{ left: 0 }} />', errors: [{ messageId: 'styleKey' }] },
    { code: 'const s = { borderTopRightRadius: 4 };', errors: [{ messageId: 'styleKey' }] },
    // QA #4: horizontal translation does not flip in RTL.
    { code: '<div className="translate-x-2" />', errors: [{ messageId: 'translate' }] },
    { code: '<div className="hover:-translate-x-1/2" />', errors: [{ messageId: 'translate' }] },
    { code: 'const t = "translateX(4px)";', errors: [{ messageId: 'translateFunction' }] },
    { code: 'const t = `translate(${x}px, 0)`;', errors: [{ messageId: 'translateFunction' }] },
    // T-0027 (4): one-sided rtl:/ltr: translation states only one direction.
    { code: '<div className="rtl:-translate-x-2" />', errors: [{ messageId: 'translate' }] },
    { code: '<div className="ltr:translate-x-2" />', errors: [{ messageId: 'translate' }] },
    {
      code: '<div className="ltr:translate-x-2 hover:ltr:translate-x-4" />',
      errors: [{ messageId: 'translate' }, { messageId: 'translate' }],
    },
    // T-0027 (3): physical gradient directions.
    { code: '<div className="bg-linear-to-r from-primary" />', errors: [{ messageId: 'gradient' }] },
    { code: '<div className="bg-gradient-to-l" />', errors: [{ messageId: 'gradient' }] },
    { code: '<div className="md:bg-linear-to-tr" />', errors: [{ messageId: 'gradient' }] },
    { code: '<div className="bg-linear-45" />', errors: [{ messageId: 'gradient' }] },
    { code: '<div className="rtl:bg-linear-to-l" />', errors: [{ messageId: 'gradient' }] },
    { code: 'const g = "linear-gradient(to right, var(--a), var(--b))";', errors: [{ messageId: 'gradientFunction' }] },
    { code: 'const g = "linear-gradient(to top left, var(--a), var(--b))";', errors: [{ messageId: 'gradientFunction' }] },
    { code: 'const g = `linear-gradient(90deg, ${a}, ${b})`;', errors: [{ messageId: 'gradientFunction' }] },
  ],
});

ruleTester.run('no-hardcoded-design-values', noHardcodedDesignValues, {
  valid: [
    '<div className="bg-primary text-primary-foreground rounded-card font-sans shadow-md" />',
    '<div className="w-(--sidebar-width) h-(--control-height)" />',
    '<div className="data-[state=open]:bg-accent [&_svg]:size-4 [&_svg:not([class*=size-])]:size-4" />',
    '<div className="bg-danger-bg text-danger-fg border-danger-border ring-ring ring-offset-background" />',
    '<a href="#main-content" />',
    'const anchor = "#main-content";',
    // Inline style: only token variables, or custom properties consumed by a utility.
    '<div style={{ color: "var(--primary)" }} />',
    '<div style={{ "--progress": `${percent}%` }} className="w-(--progress)" />',
    // T-0027: SVG colors that carry no literal color.
    '<svg fill="none" stroke="currentColor"><path fill="currentColor" /></svg>',
    '<svg><path fill="url(#fade)" /><stop stopColor="var(--primary)" /></svg>',
    '<path fill={color} stroke={props.stroke} />',
  ],
  invalid: [
    { code: '<div className="bg-[#0F5E66]" />', errors: [{ messageId: 'color' }, { messageId: 'arbitrary' }] },
    {
      code: '<div className="bg-[#f00] rounded-[3px]" />',
      errors: [{ messageId: 'color' }, { messageId: 'arbitrary' }, { messageId: 'arbitrary' }],
    },
    { code: '<div className="rounded-[3px]" />', errors: [{ messageId: 'arbitrary' }] },
    { code: '<div className="md:w-[317px]" />', errors: [{ messageId: 'arbitrary' }] },
    { code: '<div className="font-[Tahoma]" />', errors: [{ messageId: 'arbitrary' }] },
    { code: '<div className="[color:red]" />', errors: [{ messageId: 'arbitrary' }] },
    { code: 'const c = "rgb(0, 0, 0)";', errors: [{ messageId: 'color' }] },
    { code: 'const c = `oklch(0.5 0.1 200)`;', errors: [{ messageId: 'color' }] },
    // QA #1: hard-coded values in inline style objects (colors, fonts, radius, spacing).
    { code: '<div style={{ color: "red" }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    { code: '<div style={{ fontFamily: "Tahoma" }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    { code: '<div style={{ borderRadius: 3 }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    { code: '<div style={{ borderRadius: "3px" }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    { code: '<div style={{ padding: 12 }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    { code: '<div style={{ color: "#fff" }} />', errors: [{ messageId: 'inlineStyleValue' }, { messageId: 'color' }] },
    { code: '<div style={{ width: `${w}px` }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    { code: '<div style={styles} />', errors: [{ messageId: 'inlineStyle' }] },
    { code: '<div style={{ ...base }} />', errors: [{ messageId: 'inlineStyle' }] },
    // QA #2: arbitrary values assembled in template literals.
    { code: '<div className={`bg-[${v}]`} />', errors: [{ messageId: 'arbitrary' }] },
    { code: '<div className={`p-2 rounded-[${r}px]`} />', errors: [{ messageId: 'arbitrary' }] },
    // QA #5: Tailwind default palette (reset here) must fail loudly, not render unstyled.
    { code: '<p className="text-red-500" />', errors: [{ messageId: 'palette' }] },
    { code: '<div className="hover:bg-slate-100/50" />', errors: [{ messageId: 'palette' }] },
    { code: '<div className="border-s-blue-600 text-white" />', errors: [{ messageId: 'palette' }, { messageId: 'palette' }] },
    // T-0027 (1): a token variable mixed with a literal is still a literal.
    { code: '<div style={{ fontFamily: "var(--font-sans), Tahoma" }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    { code: '<div style={{ borderRadius: "var(--radius-card) 3px" }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    { code: '<div style={{ color: `var(--primary)` }} />', errors: [{ messageId: 'inlineStyleValue' }] },
    // T-0027 (2): named or literal colors in SVG attributes.
    { code: '<path fill="red" />', errors: [{ messageId: 'svgColor' }] },
    { code: '<circle stroke="black" />', errors: [{ messageId: 'svgColor' }] },
    { code: '<stop stopColor="white" />', errors: [{ messageId: 'svgColor' }] },
    { code: '<stop stop-color="teal" />', errors: [{ messageId: 'svgColor' }] },
    { code: '<path fill={"blue"} />', errors: [{ messageId: 'svgColor' }] },
    { code: '<svg color="rebeccapurple" />', errors: [{ messageId: 'svgColor' }] },
    { code: '<path fill="#000" />', errors: [{ messageId: 'svgColor' }, { messageId: 'color' }] },
    { code: '<path fill="url(#fade) #abc" />', errors: [{ messageId: 'svgColor' }, { messageId: 'color' }] },
  ],
});
