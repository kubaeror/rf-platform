import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { labelOf } from '@/lib/labels'

/** Station-kind codes exposed by the UKE registry. */
export const STATION_KINDS = [
  'FB',
  'FS',
  'ML',
  'MO',
  'FC',
  'MS',
  'FW',
  'LINK',
  'SITE',
  'AIRPORT',
  'REPEATER',
  'BROADCAST',
] as const

export const STATION_STATUSES = [
  { value: 'ACTIVE', label: 'Aktywna' },
  { value: 'EXPIRED', label: 'Wygasła' },
  { value: 'CONFIRMED_DEAD', label: 'Potwierdzona likwidacja' },
] as const

export const SOURCE_TYPES = [
  'RRL',
  'RADIOLINK',
  'BROADCAST_RADIO',
  'BROADCAST_TV',
  'AMATEUR',
  'AIRPORT',
  'PWP',
  'GSM',
  'PKP',
  'REGISTRY',
  'COMMUNITY',
  'MANUAL',
] as const

const ALL_VALUE = '__all__'

export interface StationFilterValues {
  kind: string
  status: string
  sourceType: string
}

export interface StationFiltersProps {
  value: StationFilterValues
  onChange: (next: Partial<StationFilterValues>) => void
}

export function StationFilters({ value, onChange }: StationFiltersProps) {
  return (
    <div className="flex min-w-0 flex-wrap gap-2">
      <Field
        id="station-kind"
        label="Rodzaj stacji"
        className="min-w-0 flex-1 basis-56"
      >
        {({ id, ...controlProps }) => (
          <Select
            value={value.kind || ALL_VALUE}
            onValueChange={(next) =>
              onChange({ kind: next === ALL_VALUE ? '' : next })
            }
          >
            <SelectTrigger
              id={id}
              {...controlProps}
              aria-label="Rodzaj stacji"
              className="w-full min-w-0"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL_VALUE}>Wszystkie rodzaje</SelectItem>
              {STATION_KINDS.map((kind) => (
                <SelectItem key={kind} value={kind}>
                  {labelOf('stationKind', kind)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
      </Field>

      <Field
        id="station-status"
        label="Status"
        className="min-w-0 flex-1 basis-56"
      >
        {({ id, ...controlProps }) => (
          <Select
            value={value.status || ALL_VALUE}
            onValueChange={(next) =>
              onChange({ status: next === ALL_VALUE ? '' : next })
            }
          >
            <SelectTrigger
              id={id}
              {...controlProps}
              aria-label="Status"
              className="w-full min-w-0"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL_VALUE}>Wszystkie statusy</SelectItem>
              {STATION_STATUSES.map((status) => (
                <SelectItem key={status.value} value={status.value}>
                  {status.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
      </Field>

      <Field
        id="station-source"
        label="Źródło"
        className="min-w-0 flex-1 basis-56"
      >
        {({ id, ...controlProps }) => (
          <Select
            value={value.sourceType || ALL_VALUE}
            onValueChange={(next) =>
              onChange({ sourceType: next === ALL_VALUE ? '' : next })
            }
          >
            <SelectTrigger
              id={id}
              {...controlProps}
              aria-label="Źródło"
              className="w-full min-w-0"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL_VALUE}>Wszystkie źródła</SelectItem>
              {SOURCE_TYPES.map((sourceType) => (
                <SelectItem key={sourceType} value={sourceType}>
                  {labelOf('sourceType', sourceType)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
      </Field>
    </div>
  )
}
