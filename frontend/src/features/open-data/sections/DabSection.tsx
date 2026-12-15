import { DabList } from '@/features/broadcast/DabList'

import { OpenDataSectionHeading } from '../OpenDataParts'

export function DabSection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <OpenDataSectionHeading>Radiofonia DAB+</OpenDataSectionHeading>
      <DabList />
    </div>
  )
}
