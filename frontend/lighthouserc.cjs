const fs = require('node:fs')

const formFactor =
  process.env.LHCI_FORM_FACTOR === 'mobile' ? 'mobile' : 'desktop'
const isMobile = formFactor === 'mobile'
const numberOfRuns = Number(process.env.LHCI_NUMBER_OF_RUNS || 3)

/**
 * Prefer the caller's CHROME_PATH (CI points it at Playwright Chromium), then
 * fall back to Playwright's bundled Chromium so `npm run lighthouse` works
 * standalone in a local checkout without a system Chrome install.
 */
function resolveChromePath() {
  if (process.env.CHROME_PATH) {
    return process.env.CHROME_PATH
  }

  try {
    const { chromium } = require('@playwright/test')
    const candidate = chromium.executablePath()
    if (candidate && fs.existsSync(candidate)) {
      return candidate
    }
  } catch {
    // Playwright is optional for LHCI; Lighthouse can still find system Chrome.
  }

  return undefined
}

const screenEmulation = isMobile
  ? {
      mobile: true,
      width: 390,
      height: 844,
      deviceScaleFactor: 2,
      disabled: false,
    }
  : {
      mobile: false,
      width: 1350,
      height: 940,
      deviceScaleFactor: 1,
      disabled: false,
    }

const throttling = isMobile
  ? {
      rttMs: 150,
      throughputKbps: 1638.4,
      cpuSlowdownMultiplier: 4,
      requestLatencyMs: 562.5,
      downloadThroughputKbps: 1474.56,
      uploadThroughputKbps: 675.84,
    }
  : {
      rttMs: 40,
      throughputKbps: 10240,
      cpuSlowdownMultiplier: 1,
      requestLatencyMs: 0,
      downloadThroughputKbps: 0,
      uploadThroughputKbps: 0,
    }

const median = { aggregationMethod: 'median' }
const perfectAudit = ['error', { minScore: 1, ...median }]

module.exports = {
  ci: {
    collect: {
      // run-lighthouse.mjs builds the fixture bundle once with
      // VITE_FIXTURE_MODE=true before running both profiles; each profile
      // only starts the fixture server against the prebuilt dist/ so the
      // desktop and mobile runs do not rebuild.
      startServerCommand:
        'node scripts/fixtures/fixture-server.mjs --port 4173',
      startServerReadyPattern: 'Fixture server ready',
      startServerReadyTimeout: 30_000,
      url: [
        'http://127.0.0.1:4173/login',
        'http://127.0.0.1:4173/map',
        'http://127.0.0.1:4173/bts',
        'http://127.0.0.1:4173/network',
        'http://127.0.0.1:4173/admin/network',
      ],
      numberOfRuns,
      puppeteerScript: './scripts/fixtures/lhci-auth.cjs',
      puppeteerLaunchOptions: {
        args: [
          '--no-sandbox',
          '--disable-setuid-sandbox',
          '--disable-dev-shm-usage',
        ],
      },
      chromePath: resolveChromePath(),
      settings: {
        formFactor,
        screenEmulation,
        throttling,
      },
    },
    assert: {
      assertions: {
        // The map screen loads the MapLibre chunk on first paint; desktop
        // scores ~0.87-0.95 and throttled mobile ~0.70-0.82 on the fixture
        // server. The thresholds leave headroom for CI variance while still
        // catching a real regression in the other routes or a heavy new chunk.
        'categories:performance': [
          'error',
          { minScore: isMobile ? 0.65 : 0.8, ...median },
        ],
        'categories:accessibility': perfectAudit,
        'color-contrast': perfectAudit,
        label: perfectAudit,
        'label-content-name-mismatch': perfectAudit,
        'button-name': perfectAudit,
        'link-name': perfectAudit,
        'heading-order': perfectAudit,
        'landmark-one-main': perfectAudit,
        'target-size': perfectAudit,
      },
    },
    upload: {
      target: 'filesystem',
      outputDir: `./lighthouse-report/${formFactor}`,
    },
  },
}
