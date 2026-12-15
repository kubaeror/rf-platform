import js from '@eslint/js'
import { defineConfig, globalIgnores } from 'eslint/config'
import jsxA11y from 'eslint-plugin-jsx-a11y'
import reactHooks from 'eslint-plugin-react-hooks'
import tseslint from 'typescript-eslint'

/**
 * Hardcoded Tailwind palette utilities bypass the semantic design tokens in
 * `src/index.css` and break dark-mode/theme parity. Use token utilities
 * (`bg-background`, `text-muted-foreground`, `bg-success`, ...) instead.
 */
const PALETTE_CLASS_PATTERN =
  /\b(?:bg|text|border|ring|fill|stroke|from|to|via)-(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose|black|white)(?:-\d{1,3})?(?:\/\d+)?\b/

/** Raw colour literals belong in approved token/palette/domain modules only. */
const RAW_HEX_PATTERN = /#[0-9a-fA-F]{3,8}\b/

const colorRestrictions = [
  {
    selector: `Literal[value=/${PALETTE_CLASS_PATTERN.source}/]`,
    message:
      'Use semantic design-token utilities instead of hardcoded Tailwind palette classes.',
  },
  {
    selector: `TemplateElement[value.raw=/${PALETTE_CLASS_PATTERN.source}/]`,
    message:
      'Use semantic design-token utilities instead of hardcoded Tailwind palette classes.',
  },
  {
    selector: `Literal[value=/${RAW_HEX_PATTERN.source}/]`,
    message:
      'Move raw hex colours into an approved palette/domain module (theme, mapPalette, chartPalette, or feature colour module).',
  },
  {
    selector: `TemplateElement[value.raw=/${RAW_HEX_PATTERN.source}/]`,
    message:
      'Move raw hex colours into an approved palette/domain module (theme, mapPalette, chartPalette, or feature colour module).',
  },
]

export default defineConfig([
  globalIgnores([
    'dist',
    'coverage',
    'playwright-report',
    'test-results',
    'lighthouse-report',
    '.lighthouseci',
  ]),
  {
    files: ['**/*.{ts,tsx}'],
    extends: [
      js.configs.recommended,
      ...tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
    ],
    languageOptions: {
      ecmaVersion: 2022,
      sourceType: 'module',
      parserOptions: {
        ecmaFeatures: { jsx: true },
      },
    },
  },
  {
    files: ['**/*.{ts,tsx}'],
    ...jsxA11y.flatConfigs.recommended,
    rules: {
      ...jsxA11y.flatConfigs.recommended.rules,
      // Scrollable data-table wrappers are labelled role="region" elements
      // with tabIndex=0 so keyboard users can scroll them (WCAG/axe
      // scrollable-region-focusable). Allow that specific ARIA role.
      'jsx-a11y/no-noninteractive-tabindex': [
        'error',
        { roles: ['region'] },
      ],
      // The shared UI primitives forward props and render semantic elements;
      // the recommended rules are enforced everywhere else without overrides.
      'no-restricted-syntax': ['error', ...colorRestrictions],
    },
  },
  {
    // Approved palette/domain colour modules and the specific tests that
    // assert their exact values are the only places allowed to carry raw
    // colour literals. Keep test exclusions explicit so new tests cannot
    // silently bypass the design-token rules.
    files: [
      'src/theme/chartPalette.ts',
      'src/features/map/mapPalette.ts',
      'src/features/amateur/amateur.ts',
      'src/features/atlas/atlas.ts',
      'src/features/broadcast/dab.ts',
      'src/features/broadcast/dvb.ts',
      'src/features/cells/cells.ts',
      'src/features/environment/airQuality.ts',
      'src/features/maritime/maritime.ts',
      'src/features/propagation/drapLayer.ts',
      'src/theme/chartPalette.test.tsx',
      'src/features/map/map.test.tsx',
      'src/features/propagation/propagation.test.tsx',
      'src/features/environment/airQuality.test.ts',
      'src/features/broadcast/dab.test.ts',
      'src/features/broadcast/dvb.test.ts',
      'src/features/los/los.test.tsx',
    ],
    rules: {
      'no-restricted-syntax': 'off',
    },
  },
])
