import { createContext, useContext } from 'react'

/**
 * True while rendering inside AppShell/MapShell's `<main>` landmark. Top-level
 * route/auth/root error screens use this to render their own `<main>` without
 * ever creating a nested main landmark inside a shell.
 */
export const ShellMainContext = createContext(false)

export function useInsideShellMain(): boolean {
  return useContext(ShellMainContext)
}
