import { LorawanList } from '../LorawanList'
import { OpenDataSectionHeading } from '../OpenDataParts'

export function LorawanSection() {
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <OpenDataSectionHeading>LoRaWAN</OpenDataSectionHeading>
      <LorawanList />
    </div>
  )
}
