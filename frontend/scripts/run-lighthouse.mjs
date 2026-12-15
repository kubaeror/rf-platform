#!/usr/bin/env node
/**
 * Run Lighthouse CI for both desktop and mobile fixture profiles.
 * `lighthouserc.cjs` reads LHCI_FORM_FACTOR to select emulation/assertions.
 */
import { spawnSync } from 'node:child_process'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const CLI = resolve(ROOT, 'node_modules/@lhci/cli/src/cli.js')

for (const formFactor of ['desktop', 'mobile']) {
  console.log(`\nRunning Lighthouse CI (${formFactor})...\n`)
  const result = spawnSync(process.execPath, [CLI, 'autorun'], {
    cwd: ROOT,
    stdio: 'inherit',
    env: {
      ...process.env,
      LHCI_FORM_FACTOR: formFactor,
      VITE_FIXTURE_MODE: 'true',
    },
  })

  if (result.error) {
    console.error(result.error)
    process.exit(1)
  }
  if (result.status !== 0) {
    process.exit(result.status ?? 1)
  }
}
