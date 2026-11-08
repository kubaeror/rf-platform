module.exports = {
  ci: {
    collect: {
      startServerCommand: 'npm run preview -- --port 4173',
      startServerReadyPattern: 'Local:',
      url: ['http://127.0.0.1:4173/login'],
      numberOfRuns: 1,
      settings: {
        // GitHub-hosted runners do not allow Chrome's sandbox. These flags
        // keep LHCI working there and in the local containerized runner.
        chromeFlags: '--no-sandbox --disable-setuid-sandbox --disable-dev-shm-usage',
      },
    },
    assert: {
      assertions: {
        'categories:performance': ['error', { minScore: 0.95 }],
        'categories:accessibility': ['error', { minScore: 0.95 }],
      },
    },
    upload: { target: 'filesystem', outputDir: './lighthouse-report' },
  },
}
