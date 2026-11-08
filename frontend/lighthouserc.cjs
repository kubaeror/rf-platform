module.exports = {
  ci: {
    collect: {
      startServerCommand: 'npm run preview -- --port 4173',
      startServerReadyPattern: 'Local:',
      url: ['http://127.0.0.1:4173/login'],
      // Three runs suppress single-run noise on shared CI runners. The
      // assertions below aggregate with the median, so one slow or unlucky run
      // does not fail the budget by itself.
      numberOfRuns: 3,
      settings: {
        // The product is a desktop map workstation; use Lighthouse's desktop
        // profile instead of mobile emulation. This keeps the score meaningful
        // on slower ARC runners without hiding real desktop regressions.
        formFactor: 'desktop',
        screenEmulation: {
          mobile: false,
          width: 1350,
          height: 940,
          deviceScaleFactor: 1,
          disabled: false,
        },
        throttling: {
          rttMs: 40,
          throughputKbps: 10240,
          cpuSlowdownMultiplier: 1,
          requestLatencyMs: 0,
          downloadThroughputKbps: 0,
          uploadThroughputKbps: 0,
        },
        // ARC runners do not allow Chrome's sandbox. These flags keep LHCI
        // working there and in the local containerized runner.
        chromeFlags: '--no-sandbox --disable-setuid-sandbox --disable-dev-shm-usage',
      },
    },
    assert: {
      assertions: {
        'categories:performance': [
          'error',
          { minScore: 0.95, aggregationMethod: 'median' },
        ],
        'categories:accessibility': [
          'error',
          { minScore: 0.95, aggregationMethod: 'median' },
        ],
      },
    },
    upload: { target: 'filesystem', outputDir: './lighthouse-report' },
  },
}
