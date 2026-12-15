#!/usr/bin/env node
/**
 * Run Lighthouse CI for both desktop and mobile fixture profiles.
 * Builds the fixture bundle once with VITE_FIXTURE_MODE=true, then each
 * profile starts the fixture server against that prebuilt `dist/` without
 * rebuilding. `lighthouserc.cjs` reads LHCI_FORM_FACTOR to select
 * emulation/assertions.
 */
import { spawnSync } from 'node:child_process'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const CLI = resolve(ROOT, 'node_modules/@lhci/cli/src/cli.js')

function runStep(args, env) {
  const result = spawnSync(process.execPath, args, {
    cwd: ROOT,
    stdio: 'inherit',
    env,
  })

  if (result.error) {
    console.error(result.error)
    process.exit(1)
  }
  if (result.status !== 0) {
    process.exit(result.status ?? 1)
  }
}

// Build once for both profiles. Fixture builds opt into the runtime MapLibre
// style overrides injected by fixture-server.mjs; production/Docker builds
// leave VITE_FIXTURE_MODE unset.
console.log('\nBuilding fixture bundle once...\n')
const buildWithFixtureMode = {
  ...process.env,
  VITE_FIXTURE_MODE: 'true',
}
const npmExecPath = process.env.npm_execpath
if (npmExecPath) {
  runStep([npmExecPath, 'run', 'build'], buildWithFixtureMode)
} else {
  const result = spawnSync('npm', ['run', 'build'], {
    cwd: ROOT,
    stdio: 'inherit',
    env: buildWithFixtureMode,
  })
  if (result.error) {
    console.error(result.error)
    process.exit(1)
  }
  if (result.status !== 0) {
    process.exit(result.status ?? 1)
  }
}

for (const formFactor of ['desktop', 'mobile']) {
  console.log(`\nRunning Lighthouse CI (${formFactor})...\n`)
  runStep([CLI, 'autorun'], {
    ...process.env,
    LHCI_FORM_FACTOR: formFactor,
  })
}
