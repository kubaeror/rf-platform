import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

export interface AdminCredentials {
  username: string
  password: string
}

/**
 * The bootstrap credentials file written by `scripts/seed-admin.sh` and by the
 * `make frontend-e2e` harness. The E2E run reads it so the target can seed a
 * throwaway admin without hard-coding or committing a password.
 */
const SECRETS_PATH = fileURLToPath(
  new URL('../../.secrets/admin-initial.txt', import.meta.url),
)

function parseSecrets(contents: string): Partial<AdminCredentials> {
  const values: Partial<AdminCredentials> = {}

  for (const line of contents.split(/\r?\n/)) {
    const separator = line.indexOf('=')

    if (separator <= 0) {
      continue
    }

    const key = line.slice(0, separator).trim()
    const value = line.slice(separator + 1).trim()

    if (key === 'ADMIN_USERNAME') {
      values.username = value
    } else if (key === 'ADMIN_PASSWORD') {
      values.password = value
    }
  }

  return values
}

function readSecretsFile(): Partial<AdminCredentials> {
  try {
    return parseSecrets(readFileSync(SECRETS_PATH, 'utf8'))
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') {
      return {}
    }

    throw error
  }
}

/**
 * Resolve the E2E admin credentials. Explicit environment variables win, then
 * `.secrets/admin-initial.txt`. A missing credential is a hard failure: the
 * smoke test must never pass by silently skipping the authenticated flow.
 */
export function readAdminCredentials(): AdminCredentials {
  const secrets = readSecretsFile()
  const username = process.env.ADMIN_USERNAME?.trim() || secrets.username
  const password = process.env.ADMIN_PASSWORD || secrets.password

  if (!username || !password) {
    throw new Error(
      'Missing E2E admin credentials. Set ADMIN_USERNAME and ADMIN_PASSWORD, ' +
        `or run "make frontend-e2e" to seed ${SECRETS_PATH}.`,
    )
  }

  return { username, password }
}
