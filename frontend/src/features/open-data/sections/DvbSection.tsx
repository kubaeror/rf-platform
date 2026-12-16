import { DvbList } from '@/features/broadcast/DvbList'

import { OpenDataSectionHeading } from '../OpenDataParts'

export function DvbSection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <OpenDataSectionHeading>Telewizja DVB-T</OpenDataSectionHeading>
      <DvbList />
    </div>
  )
}
