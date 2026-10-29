import type { ChangeEvent, ReactNode } from 'react'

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

export interface StationFilterValues {
  kind: string
  status: string
  sourceType: string
}

export interface StationFiltersProps {
  value: StationFilterValues
  onChange: (next: Partial<StationFilterValues>) => void
}

const SELECT_CLASS =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11'

function FilterSelect({
  id,
  label,
  value,
  onChange,
  children,
}: {
  id: string
  label: string
  value: string
  onChange: (event: ChangeEvent<HTMLSelectElement>) => void
  children: ReactNode
}) {
  return (
    <select
      id={id}
      aria-label={label}
      value={value}
      onChange={onChange}
      className={SELECT_CLASS}
    >
      {children}
    </select>
  )
}

export function StationFilters({ value, onChange }: StationFiltersProps) {
  return (
    <div className="grid grid-cols-3 gap-2">
      <FilterSelect
        id="station-kind"
        label="Rodzaj stacji"
        value={value.kind}
        onChange={(event) => onChange({ kind: event.target.value })}
      >
        <option value="">Rodzaj: wszystkie</option>
        {STATION_KINDS.map((kind) => (
          <option key={kind} value={kind}>
            {kind}
          </option>
        ))}
      </FilterSelect>

      <FilterSelect
        id="station-status"
        label="Status"
        value={value.status}
        onChange={(event) => onChange({ status: event.target.value })}
      >
        <option value="">Status: wszystkie</option>
        {STATION_STATUSES.map((status) => (
          <option key={status.value} value={status.value}>
            {status.label}
          </option>
        ))}
      </FilterSelect>

      <FilterSelect
        id="station-source"
        label="Źródło"
        value={value.sourceType}
        onChange={(event) => onChange({ sourceType: event.target.value })}
      >
        <option value="">Źródło: wszystkie</option>
        {SOURCE_TYPES.map((sourceType) => (
          <option key={sourceType} value={sourceType}>
            {sourceType}
          </option>
        ))}
      </FilterSelect>
    </div>
  )
}
