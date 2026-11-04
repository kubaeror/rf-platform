import { useState } from 'react'
import type { FormEvent } from 'react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { ApiError } from '@/lib/api'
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

function errorMessage(error: unknown, fallback: string): string {
  return error instanceof ApiError ? error.message : fallback
}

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

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)

    const trimmedName = name.trim()
    if (!trimmedName) {
      setError('Nazwa odbiornika jest wymagana.')
      return
    }

    const urlError = validateWebSdrUrl(url)
    if (urlError) {
      setError(urlError)
      return
    }

    const latValue = parseCoordinate(lat, 'Szerokość geograficzna', -90, 90)
    if (typeof latValue === 'string') {
      setError(latValue)
      return
    }

    const lonValue = parseCoordinate(lon, 'Długość geograficzna', -180, 180)
    if (typeof lonValue === 'string') {
      setError(lonValue)
      return
    }

    if ((latValue === null) !== (lonValue === null)) {
      setError('Podaj szerokość i długość geograficzną razem.')
      return
    }

    try {
      if (receiver) {
        await updateReceiver.mutateAsync({
          id: receiver.id,
          input: {
            name: trimmedName,
            url: url.trim(),
            lat: latValue,
            lon: lonValue,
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
          ...(latValue !== null && lonValue !== null
            ? { lat: latValue, lon: lonValue }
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
        errorMessage(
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
            role="alert"
            className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
          >
            {error}
          </p>
        ) : null}

        <form className="flex flex-col gap-3" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="web-sdr-name">Nazwa</Label>
            <Input
              id="web-sdr-name"
              value={name}
              onChange={(event) => setName(event.target.value)}
              autoComplete="off"
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="web-sdr-url">URL</Label>
            <Input
              id="web-sdr-url"
              type="url"
              value={url}
              onChange={(event) => setUrl(event.target.value)}
              placeholder="https://sdr.example.com/"
              autoComplete="off"
            />
          </div>

          <div className="grid gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="web-sdr-lat">Szerokość geograficzna</Label>
              <Input
                id="web-sdr-lat"
                inputMode="decimal"
                value={lat}
                onChange={(event) => setLat(event.target.value)}
                autoComplete="off"
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="web-sdr-lon">Długość geograficzna</Label>
              <Input
                id="web-sdr-lon"
                inputMode="decimal"
                value={lon}
                onChange={(event) => setLon(event.target.value)}
                autoComplete="off"
              />
            </div>
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="web-sdr-location">Nazwa lokalizacji</Label>
            <Input
              id="web-sdr-location"
              value={locationName}
              onChange={(event) => setLocationName(event.target.value)}
              autoComplete="off"
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="web-sdr-bands">Pasma</Label>
            <Input
              id="web-sdr-bands"
              value={bands}
              onChange={(event) => setBands(event.target.value)}
              placeholder="80m, 40m, 20m"
              autoComplete="off"
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="web-sdr-notes">Notatki</Label>
            <Input
              id="web-sdr-notes"
              value={notes}
              onChange={(event) => setNotes(event.target.value)}
              autoComplete="off"
            />
          </div>

          {isEdit ? (
            <div className="flex items-center gap-2">
              <input
                id="web-sdr-active"
                type="checkbox"
                className="size-4 rounded border-input accent-primary"
                checked={active}
                onChange={(event) => setActive(event.target.checked)}
              />
              <Label htmlFor="web-sdr-active">Odbiornik aktywny</Label>
            </div>
          ) : null}

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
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
