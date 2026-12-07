// Local ESLint plugin "datropix": design-system rules from architecture/design-system.md + extensibility.md.
import logicalPropertiesOnly from './logical-properties-only.js';
import noHardcodedDesignValues from './no-hardcoded-design-values.js';

export default {
  meta: { name: 'eslint-plugin-datropix' },
  rules: {
    'logical-properties-only': logicalPropertiesOnly,
    'no-hardcoded-design-values': noHardcodedDesignValues,
  },
};
