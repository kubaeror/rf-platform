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
        // GitHub-hosted runners do not allow Chrome's sandbox. These flags
        // keep LHCI working there and in the local containerized runner.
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
