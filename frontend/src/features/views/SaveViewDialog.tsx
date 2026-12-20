import { useEffect, useRef, useState, type FormEvent } from 'react'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import type { SavedMapView } from '@/types/api'

import {
  SAVED_VIEW_NAME_MAX,
  useCreateMapView,
  useUpdateMapView,
} from './useSavedViews'

export const SAVE_VIEW_VALIDATION_MESSAGES = {
  nameRequired: 'Podaj nazwę widoku.',
  nameTooLong: `Nazwa widoku może mieć najwyżej ${SAVED_VIEW_NAME_MAX} znaków.`,
  nameTaken: 'Widok o tej nazwie już istnieje.',
} as const

export interface SaveViewDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** Canonical map query saved on create (without a leading `?`). */
  query?: string
  /** When set, the dialog renames this saved view instead of creating one. */
  view?: SavedMapView | null
  onCloseAutoFocus?: (event: Event) => void
}

function charLength(value: string): number {
  return [...value].length
}

/**
 * Create a saved map view or rename an existing one. Name validation mirrors
 * the backend (trimmed 1..80 characters); a duplicate name returned by the API
 * is shown as a field error.
 */
export function SaveViewDialog({
  open,
  onOpenChange,
  query = '',
  view = null,
  onCloseAutoFocus,
}: SaveViewDialogProps) {
  const createView = useCreateMapView()
  const updateView = useUpdateMapView()
  const [name, setName] = useState(view?.name ?? '')
  const [fieldError, setFieldError] = useState<string | null>(null)
  const [formError, setFormError] = useState<string | null>(null)
  const inputRef = useRef<HTMLInputElement>(null)
  const formErrorRef = useRef<HTMLParagraphElement>(null)

  const pending = createView.isPending || updateView.isPending
  const isRename = view !== null

  const [previousSync, setPreviousSync] = useState<{
    open: boolean
    viewId: string | null
    query: string
  } | null>(null)

  if (
    !previousSync ||
    previousSync.open !== open ||
    previousSync.viewId !== (view?.id ?? null) ||
    previousSync.query !== query
  ) {
    setPreviousSync({ open, viewId: view?.id ?? null, query })
    setFieldError(null)
    setFormError(null)

    if (open) {
      setName(view?.name ?? '')
    }
  }

  // Opening from the dropdown menu can race Radix's focus restoration to the
  // trigger; focus the input on the next tick so the dialog owns focus.
  useEffect(() => {
    if (!open) {
      return
    }

    const handle = window.setTimeout(() => {
      inputRef.current?.focus()
    }, 0)

    return () => window.clearTimeout(handle)
  }, [open])

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setFieldError(null)
    setFormError(null)

    const trimmed = name.trim()
    if (!trimmed) {
      setFieldError(SAVE_VIEW_VALIDATION_MESSAGES.nameRequired)
      inputRef.current?.focus()
      return
    }
    if (charLength(trimmed) > SAVED_VIEW_NAME_MAX) {
      setFieldError(SAVE_VIEW_VALIDATION_MESSAGES.nameTooLong)
      inputRef.current?.focus()
      return
    }

    try {
      if (view) {
        await updateView.mutateAsync({ id: view.id, input: { name: trimmed } })
      } else {
        await createView.mutateAsync({ name: trimmed, query })
      }
      onOpenChange(false)
    } catch (error) {
      if (error instanceof ApiError && error.code === 'map_view_name_taken') {
        setFieldError(SAVE_VIEW_VALIDATION_MESSAGES.nameTaken)
        inputRef.current?.focus()
        return
      }

      setFormError(
        apiErrorMessage(
          error,
          view
            ? 'Nie udało się zmienić nazwy widoku.'
            : 'Nie udało się zapisać widoku.',
        ),
      )
      queueMicrotask(() => formErrorRef.current?.focus())
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="sm" onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>
            {isRename ? 'Zmień nazwę widoku' : 'Zapisz bieżący widok'}
          </DialogTitle>
          <DialogDescription>
            {isRename
              ? 'Podaj nową nazwę zapisanego widoku.'
              : 'Zapisz bieżący widok mapy, aby szybko do niego wracać.'}
          </DialogDescription>
        </DialogHeader>

        {formError ? (
          <p
            ref={formErrorRef}
            tabIndex={-1}
            role="alert"
            className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive outline-none focus:ring-3 focus:ring-ring/50"
          >
            {formError}
          </p>
        ) : null}

        <form className="flex min-w-0 flex-col gap-4" onSubmit={submit} noValidate>
          <Field
            id="saved-view-name"
            label="Nazwa"
            required
            error={fieldError}
          >
            {({ id, ...controlProps }) => (
              <Input
                ref={inputRef}
                {...controlProps}
                id={id}
                value={name}
                onChange={(event) => {
                  setName(event.target.value)
                  setFieldError(null)
                }}
                placeholder="np. Warszawa — stacje"
                autoComplete="off"
              />
            )}
          </Field>

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={pending}
              onClick={() => onOpenChange(false)}
            >
              Anuluj
            </Button>
            <Button type="submit" disabled={pending}>
              {pending ? 'Zapisywanie…' : 'Zapisz'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
