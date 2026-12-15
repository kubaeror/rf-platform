import { MaritimePage } from '@/features/maritime/MaritimePage'

import { OpenDataSectionHeading } from '../OpenDataParts'

export function MaritimeSection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <OpenDataSectionHeading>Morze</OpenDataSectionHeading>
      <MaritimePage />
    </div>
  )
}
