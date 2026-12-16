import { AmateurPage } from '@/features/amateur/AmateurPage'

import { OpenDataSectionHeading } from '../OpenDataParts'

export function AmateurSection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <OpenDataSectionHeading>Sieci amatorskie</OpenDataSectionHeading>
      <AmateurPage />
    </div>
  )
}
