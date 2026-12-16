import { AtlasPage } from '@/features/atlas/AtlasPage'

import { OpenDataSectionHeading } from '../OpenDataParts'

export function AtlasSection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <OpenDataSectionHeading>Infrastruktura sieci</OpenDataSectionHeading>
      <AtlasPage />
    </div>
  )
}
