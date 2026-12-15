import { useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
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
import { apiErrorMessage } from '@/lib/apiErrors'
import type { AdminWebSdrSummary } from '@/types/api'

import {
  useCreateWebSdr,
  useUpdateWebSdr,
  validateWebSdrUrl,
} from './useWebSdrs'

export interface WebSdrDialogProps {
  open: boolean
  receiver?: AdminWebSdrSummary | null
  onOpenChange: (open: boolean) => void
}

type WebSdrField = 'name' | 'url' | 'lat' | 'lon'
type WebSdrFieldErrors = Partial<Record<WebSdrField, string>>

export const WEB_SDR_VALIDATION_MESSAGES = {
  nameRequired: 'Nazwa odbiornika jest wymagana.',
  coordinatesPaired: 'Podaj szerokość i długość geograficzną razem.',
} as const

function parseCoordinate(
  raw: string,
  label: string,
  min: number,
  max: number,
): number | null | string {
  const value = raw.trim()
  if (!value) {
    return null
  }

  const parsed = Number(value.replace(',', '.'))
  if (!Number.isFinite(parsed) || parsed < min || parsed > max) {
    return `${label} musi być liczbą między ${min} a ${max}.`
  }

  return parsed
}

export function WebSdrDialog({
  open,
  receiver,
  onOpenChange,
}: WebSdrDialogProps) {
  const createReceiver = useCreateWebSdr()
  const updateReceiver = useUpdateWebSdr()

  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [lat, setLat] = useState('')
  const [lon, setLon] = useState('')
  const [locationName, setLocationName] = useState('')
  const [bands, setBands] = useState('')
  const [notes, setNotes] = useState('')
  const [active, setActive] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [fieldErrors, setFieldErrors] = useState<WebSdrFieldErrors>({})

  const nameRef = useRef<HTMLInputElement>(null)
  const urlRef = useRef<HTMLInputElement>(null)
  const latRef = useRef<HTMLInputElement>(null)
  const lonRef = useRef<HTMLInputElement>(null)
  const errorRef = useRef<HTMLParagraphElement>(null)

  const isEdit = receiver !== null && receiver !== undefined
  const pending = createReceiver.isPending || updateReceiver.isPending

  const [previousSync, setPreviousSync] = useState<{
    open: boolean
    receiver: typeof receiver
  } | null>(null)

  // Populate the form when the dialog opens, during render so the first paint
  // already shows the receiver being edited.
  if (
    !previousSync ||
    previousSync.open !== open ||
    previousSync.receiver !== receiver
  ) {
    setPreviousSync({ open, receiver })
    setError(null)
    setFieldErrors({})

    if (open) {
      if (receiver) {
        setName(receiver.name)
        setUrl(receiver.url)
        setLat(receiver.location ? String(receiver.location.lat) : '')
        setLon(receiver.location ? String(receiver.location.lon) : '')
        setLocationName(receiver.location_name ?? '')
        setBands(receiver.bands ?? '')
        setNotes(receiver.notes ?? '')
        setActive(receiver.is_active)
      } else {
        setName('')
        setUrl('')
        setLat('')
        setLon('')
        setLocationName('')
        setBands('')
        setNotes('')
        setActive(true)
      }
    }
  }

  useEffect(() => {
    if (!error) {
      return
    }

    errorRef.current?.focus()
    errorRef.current?.scrollIntoView?.({ block: 'center' })
  }, [error])

  function clearFieldError(field: WebSdrField) {
    setError(null)
    setFieldErrors((previous) => {
      if (!previous[field]) {
        return previous
      }

      const next = { ...previous }
      delete next[field]
      return next
    })
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)

    const errors: WebSdrFieldErrors = {}
    const trimmedName = name.trim()
    if (!trimmedName) {
      errors.name = WEB_SDR_VALIDATION_MESSAGES.nameRequired
    }

    const urlError = validateWebSdrUrl(url)
    if (urlError) {
      errors.url = urlError
    }

    const latValue = parseCoordinate(lat, 'Szerokość geograficzna', -90, 90)
    if (typeof latValue === 'string') {
      errors.lat = latValue
    }

    const lonValue = parseCoordinate(lon, 'Długość geograficzna', -180, 180)
    if (typeof lonValue === 'string') {
      errors.lon = lonValue
    }

    if (
      !errors.lat &&
      !errors.lon &&
      typeof latValue !== 'string' &&
      typeof lonValue !== 'string' &&
      (latValue === null) !== (lonValue === null)
    ) {
      if (latValue === null) {
        errors.lat = WEB_SDR_VALIDATION_MESSAGES.coordinatesPaired
      } else {
        errors.lon = WEB_SDR_VALIDATION_MESSAGES.coordinatesPaired
      }
    }

    if (errors.name || errors.url || errors.lat || errors.lon) {
      setFieldErrors(errors)

      if (errors.name) {
        nameRef.current?.focus()
      } else if (errors.url) {
        urlRef.current?.focus()
      } else if (errors.lat) {
        latRef.current?.focus()
      } else {
        lonRef.current?.focus()
      }
      return
    }

    const latitude =
      typeof latValue === 'number' ? latValue : null
    const longitude =
      typeof lonValue === 'number' ? lonValue : null

    try {
      if (receiver) {
        await updateReceiver.mutateAsync({
          id: receiver.id,
          input: {
            name: trimmedName,
            url: url.trim(),
            lat: latitude,
            lon: longitude,
            location_name: locationName.trim() || null,
            bands: bands.trim() || null,
            notes: notes.trim() || null,
            is_active: active,
          },
        })
        toast.success('Zmiany zostały zapisane.')
      } else {
        await createReceiver.mutateAsync({
          name: trimmedName,
          url: url.trim(),
          ...(latitude !== null && longitude !== null
            ? { lat: latitude, lon: longitude }
            : {}),
          ...(locationName.trim()
            ? { location_name: locationName.trim() }
            : {}),
          ...(bands.trim() ? { bands: bands.trim() } : {}),
          ...(notes.trim() ? { notes: notes.trim() } : {}),
        })
        toast.success('Odbiornik został dodany.')
      }

      onOpenChange(false)
    } catch (submitError) {
      setError(
        apiErrorMessage(
          submitError,
          isEdit
            ? 'Nie udało się zapisać zmian.'
            : 'Nie udało się dodać odbiornika.',
        ),
      )
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            {isEdit ? 'Edytuj odbiornik WebSDR' : 'Nowy odbiornik WebSDR'}
          </DialogTitle>
          <DialogDescription>
            {isEdit
              ? 'Zmień dane odbiornika lub jego widoczność na mapie.'
              : 'Dodaj publiczny odbiornik WebSDR do kuratorowanej listy.'}
          </DialogDescription>
        </DialogHeader>

        {error ? (
          <p
            ref={errorRef}
            tabIndex={-1}
            role="alert"
            className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            {error}
          </p>
        ) : null}

        <form
          className="flex min-w-0 flex-col gap-3"
          noValidate
          onSubmit={submit}
        >
          <Field
            id="web-sdr-name"
            label="Nazwa"
            error={fieldErrors.name}
          >
            {({ id, ...controlProps }) => (
              <Input
                ref={nameRef}
                {...controlProps}
                id={id}
                value={name}
                onChange={(event) => {
                  setName(event.target.value)
                  clearFieldError('name')
                }}
                autoComplete="off"
                disabled={pending}
              />
            )}
          </Field>

          <Field id="web-sdr-url" label="URL" error={fieldErrors.url}>
            {({ id, ...controlProps }) => (
              <Input
                ref={urlRef}
                {...controlProps}
                id={id}
                type="url"
                value={url}
                onChange={(event) => {
                  setUrl(event.target.value)
                  clearFieldError('url')
                }}
                placeholder="https://sdr.example.com/"
                autoComplete="off"
                disabled={pending}
              />
            )}
          </Field>

          <div className="grid min-w-0 gap-3 sm:grid-cols-2">
            <Field
              id="web-sdr-lat"
              label="Szerokość geograficzna"
              error={fieldErrors.lat}
              className="min-w-0"
            >
              {({ id, ...controlProps }) => (
                <Input
                  ref={latRef}
                  {...controlProps}
                  id={id}
                  inputMode="decimal"
                  value={lat}
                  onChange={(event) => {
                    setLat(event.target.value)
                    clearFieldError('lat')
                  }}
                  autoComplete="off"
                  disabled={pending}
                />
              )}
            </Field>
            <Field
              id="web-sdr-lon"
              label="Długość geograficzna"
              error={fieldErrors.lon}
              className="min-w-0"
            >
              {({ id, ...controlProps }) => (
                <Input
                  ref={lonRef}
                  {...controlProps}
                  id={id}
                  inputMode="decimal"
                  value={lon}
                  onChange={(event) => {
                    setLon(event.target.value)
                    clearFieldError('lon')
                  }}
                  autoComplete="off"
                  disabled={pending}
                />
              )}
            </Field>
          </div>

          <Field id="web-sdr-location" label="Nazwa lokalizacji">
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                value={locationName}
                onChange={(event) => setLocationName(event.target.value)}
                autoComplete="off"
                disabled={pending}
              />
            )}
          </Field>

          <Field id="web-sdr-bands" label="Pasma">
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                value={bands}
                onChange={(event) => setBands(event.target.value)}
                placeholder="80m, 40m, 20m"
                autoComplete="off"
                disabled={pending}
              />
            )}
          </Field>

          <Field id="web-sdr-notes" label="Notatki">
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                value={notes}
                onChange={(event) => setNotes(event.target.value)}
                autoComplete="off"
                disabled={pending}
              />
            )}
          </Field>

          {isEdit ? (
            <Checkbox
              id="web-sdr-active"
              label="Odbiornik aktywny"
              checked={active}
              onCheckedChange={setActive}
              disabled={pending}
            />
          ) : null}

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
              {isEdit ? 'Zapisz zmiany' : 'Utwórz odbiornik'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
