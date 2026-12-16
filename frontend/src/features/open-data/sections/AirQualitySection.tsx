import { AirQualityList } from '@/features/environment/AirQualityList'

import { OpenDataSectionHeading } from '../OpenDataParts'

export function AirQualitySection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <OpenDataSectionHeading>Jakość powietrza</OpenDataSectionHeading>
      <AirQualityList />
    </div>
  )
}
