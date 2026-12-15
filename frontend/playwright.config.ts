import { defineConfig, devices } from '@playwright/test'

const BASE_URL = process.env.PLAYWRIGHT_BASE_URL ?? 'http://127.0.0.1:4173'
const CLI_ARGS = process.argv.slice(2)

// Default `npx playwright test` runs the deterministic fixture app suite.
// Real-backend smoke/live/watchdogs specs run when explicitly requested via
// `--project=real-chromium` or `PW_REAL_BACKEND=1` (as make frontend-e2e does).
const realBackendRequested =
  process.env.PW_REAL_BACKEND === '1' ||
  CLI_ARGS.some(
    (arg) =>
      arg === 'real-chromium' ||
      arg.includes('real-chromium') ||
      /(?:^|\/)e2e\/(?:smoke|live|watchdogs)\.spec\.ts$/.test(arg),
  )

const fixtureProjects = [
  {
    name: 'app-desktop',
    testMatch: 'app/**/*.spec.ts',
    testIgnore: 'app/overflow.spec.ts',
    use: {
      browserName: 'chromium' as const,
      viewport: { width: 1440, height: 900 },
      deviceScaleFactor: 1,
      isMobile: false,
      hasTouch: false,
    },
  },
  {
    name: 'app-tablet',
    testMatch: 'app/**/*.spec.ts',
    testIgnore: 'app/overflow.spec.ts',
    use: {
      browserName: 'chromium' as const,
      viewport: { width: 768, height: 1024 },
      deviceScaleFactor: 1,
      isMobile: true,
      hasTouch: true,
    },
  },
  {
    name: 'app-mobile',
    testMatch: 'app/**/*.spec.ts',
    testIgnore: 'app/overflow.spec.ts',
    use: {
      browserName: 'chromium' as const,
      viewport: { width: 390, height: 844 },
      deviceScaleFactor: 1,
      isMobile: true,
      hasTouch: true,
    },
  },
  {
    name: 'app-mobile-360',
    testMatch: 'app/overflow.spec.ts',
    use: {
      browserName: 'chromium' as const,
      viewport: { width: 360, height: 800 },
      deviceScaleFactor: 1,
      isMobile: true,
      hasTouch: true,
    },
  },
  {
    name: 'app-desktop-1024',
    testMatch: 'app/overflow.spec.ts',
    use: {
      browserName: 'chromium' as const,
      viewport: { width: 1024, height: 768 },
      deviceScaleFactor: 1,
      isMobile: false,
      hasTouch: false,
    },
  },
]

const realBackendProject = {
  name: 'real-chromium',
  testMatch: /e2e\/(?:smoke|live|watchdogs)\.spec\.ts$/,
  use: {
    ...devices['Desktop Chrome'],
    viewport: { width: 1440, height: 900 },
  },
}

export default defineConfig({
  testDir: './e2e',
  fullyParallel: false,
  forbidOnly: Boolean(process.env.CI),
  retries: process.env.CI ? 2 : 0,
  workers: 1,
  // Keep the CI log readable and always write the HTML report so the e2e job's
  // `frontend/playwright-report` diagnostic upload contains something on
  // failure (the upload is best-effort and ignores a missing directory).
  reporter: [['list'], ['html', { open: 'never' }]],
  expect: {
    toHaveScreenshot: {
      animations: 'disabled',
      caret: 'hide',
      maxDiffPixelRatio: 0.01,
      scale: 'css',
    },
  },
  use: {
    baseURL: BASE_URL,
    trace: 'on-first-retry',
    locale: 'pl-PL',
    timezoneId: 'Europe/Warsaw',
    colorScheme: 'light',
    reducedMotion: 'reduce',
  },
  projects: realBackendRequested ? [realBackendProject] : fixtureProjects,
  webServer: realBackendRequested
    ? {
        command: 'npm run build && npm run preview -- --port 4173',
        port: 4173,
        reuseExistingServer: !process.env.CI,
        timeout: 120_000,
      }
    : {
        // The fixture server injects local MapLibre style URLs; the client
        // honors those runtime overrides only in explicit fixture builds.
        command:
          'VITE_FIXTURE_MODE=true npm run build && node scripts/fixtures/fixture-server.mjs --port 4173',
        port: 4173,
        reuseExistingServer: !process.env.CI,
        timeout: 120_000,
      },
})
