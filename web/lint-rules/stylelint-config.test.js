// Fixture tests for web/stylelint.config.js: every rule must catch its bad case, and token-based CSS must pass.
import stylelint from 'stylelint';
import { describe, expect, it } from 'vitest';
import config from '../stylelint.config.js';

async function ruleViolations(code) {
  const { results } = await stylelint.lint({ code, config });
  return results[0].warnings.map((warning) => warning.rule);
}

const bad = [
  ['hex color', '.x { color: #ff0000; }', 'color-no-hex'],
  ['named color', '.x { color: red; }', 'color-named'],
  ['color function', '.x { color: rgb(0 0 0); }', 'function-disallowed-list'],
  ['physical margin', '.x { margin-left: 4px; }', 'property-disallowed-list'],
  ['physical inset', '.x { right: 0; }', 'property-disallowed-list'],
  ['physical border', '.x { border-left-width: 1px; }', 'property-disallowed-list'],
  ['font shorthand (QA #3)', '.x { font: 12px Tahoma; }', 'property-disallowed-list'],
  ['literal font family', '.x { font-family: Tahoma; }', 'declaration-property-value-allowed-list'],
  ['literal radius', '.x { border-radius: 3px; }', 'declaration-property-value-allowed-list'],
  ['logical radius literal (QA #3)', '.x { border-start-start-radius: 3px; }', 'declaration-property-value-allowed-list'],
  ['physical radius', '.x { border-top-left-radius: var(--radius-card); }', 'property-disallowed-list'],
  ['text-align right', '.x { text-align: right; }', 'declaration-property-value-disallowed-list'],
  ['float left', '.x { float: left; }', 'declaration-property-value-disallowed-list'],
  ['asymmetric 4-value margin (QA #3)', '.x { margin: 0 4px 0 2px; }', 'declaration-property-value-disallowed-list'],
  ['asymmetric 4-value padding', '.x { padding: 1rem 2rem 1rem 0; }', 'declaration-property-value-disallowed-list'],
  ['background with left (QA #3)', '.x { background: url(x.png) left top; }', 'declaration-property-value-disallowed-list'],
  ['background-position right', '.x { background-position: right 1rem; }', 'declaration-property-value-disallowed-list'],
  ['translateX (QA #4)', '.x { transform: translateX(4px); }', 'declaration-property-value-disallowed-list'],
  ['translate property literal', '.x { translate: 4px; }', 'declaration-property-value-allowed-list'],
  // T-0027 (1): token variable mixed with a literal.
  ['font token + literal fallback', '.x { font-family: var(--font-sans), Tahoma; }', 'declaration-property-value-allowed-list'],
  ['radius token + literal', '.x { border-radius: var(--radius-card) 3px; }', 'declaration-property-value-allowed-list'],
  ['translate token + literal', '.x { translate: var(--shift) 4px; }', 'declaration-property-value-allowed-list'],
  // T-0027 (2): named color on an SVG property in CSS.
  ['SVG fill named color', '.x { fill: red; }', 'color-named'],
  ['SVG stroke named color', '.x { stroke: black; }', 'color-named'],
  // T-0027 (3): physical gradient directions.
  ['gradient to right', '.x { background-image: linear-gradient(to right, var(--a), var(--b)); }', 'declaration-property-value-disallowed-list'],
  ['gradient to top left', '.x { background: linear-gradient(to top left, var(--a), var(--b)); }', 'declaration-property-value-disallowed-list'],
  ['gradient at 90deg', '.x { background-image: linear-gradient(90deg, var(--a), var(--b)); }', 'declaration-property-value-disallowed-list'],
  ['mask gradient to left', '.x { mask-image: linear-gradient(to left, var(--a), transparent); }', 'declaration-property-value-disallowed-list'],
];

const good = [
  '.x { color: var(--color-primary); background-color: var(--color-card); }',
  '.x { margin-inline-start: 4px; padding-inline: 1rem; inset-inline-end: 0; }',
  '.x { margin: 0 auto; padding: 1rem 2rem; }',
  '.x { font-family: var(--font-sans); border-radius: var(--radius-card); }',
  '.x { border-start-start-radius: var(--radius-input); text-align: start; }',
  '.x { background-position: center top; transform: translateY(2px); }',
  '.x { border-color: transparent; color: currentColor; }',
  '.x { fill: currentColor; stroke: var(--color-primary); }',
  '.x { background-image: linear-gradient(to bottom, var(--a), var(--b)); }',
  '.x { background-image: linear-gradient(180deg, var(--a), var(--b)); }',
  '.x { translate: var(--shift); }',
];

describe('stylelint config', () => {
  it.each(bad)('catches %s', async (_name, code, rule) => {
    expect(await ruleViolations(code)).toContain(rule);
  });

  it.each(good)('accepts token-based, logical CSS: %s', async (code) => {
    expect(await ruleViolations(code)).toEqual([]);
  });
});
