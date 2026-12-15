import { createElement, lazy, type ReactNode } from 'react'

const OperatorsTab = lazy(() =>
  import('./sections/OperatorsTab').then((module) => ({
    default: module.OperatorsTab,
  })),
)
const EquipmentTab = lazy(() =>
  import('./sections/EquipmentTab').then((module) => ({
    default: module.EquipmentTab,
  })),
)
const NumberingTab = lazy(() =>
  import('./sections/NumberingTab').then((module) => ({
    default: module.NumberingTab,
  })),
)
const SatellitesTab = lazy(() =>
  import('./sections/SatellitesTab').then((module) => ({
    default: module.SatellitesTab,
  })),
)
const LorawanSection = lazy(() =>
  import('./sections/LorawanSection').then((module) => ({
    default: module.LorawanSection,
  })),
)
const AirQualitySection = lazy(() =>
  import('./sections/AirQualitySection').then((module) => ({
    default: module.AirQualitySection,
  })),
)
const DabSection = lazy(() =>
  import('./sections/DabSection').then((module) => ({
    default: module.DabSection,
  })),
)
const DvbSection = lazy(() =>
  import('./sections/DvbSection').then((module) => ({
    default: module.DvbSection,
  })),
)
const AmateurSection = lazy(() =>
  import('./sections/AmateurSection').then((module) => ({
    default: module.AmateurSection,
  })),
)
const MaritimeSection = lazy(() =>
  import('./sections/MaritimeSection').then((module) => ({
    default: module.MaritimeSection,
  })),
)
const AtlasSection = lazy(() =>
  import('./sections/AtlasSection').then((module) => ({
    default: module.AtlasSection,
  })),
)
const ExternalSourcesTab = lazy(() =>
  import('./sections/ExternalSourcesTab').then((module) => ({
    default: module.ExternalSourcesTab,
  })),
)

export type OpenDataSectionId =
  | 'operators'
  | 'equipment'
  | 'numbering'
  | 'satellites'
  | 'lorawan'
  | 'air-quality'
  | 'dab'
  | 'dvb'
  | 'amateur'
  | 'maritime'
  | 'atlas'
  | 'external'

export interface OpenDataSection {
  id: OpenDataSectionId
  label: string
  element: ReactNode
}

export const OPEN_DATA_SECTIONS: readonly OpenDataSection[] = [
  {
    id: 'operators',
    label: 'Operatorzy',
    element: createElement(OperatorsTab),
  },
  {
    id: 'equipment',
    label: 'Urządzenia',
    element: createElement(EquipmentTab),
  },
  {
    id: 'numbering',
    label: 'Numeracja',
    element: createElement(NumberingTab),
  },
  {
    id: 'satellites',
    label: 'Satelity',
    element: createElement(SatellitesTab),
  },
  {
    id: 'lorawan',
    label: 'LoRaWAN',
    element: createElement(LorawanSection),
  },
  {
    id: 'air-quality',
    label: 'Jakość powietrza',
    element: createElement(AirQualitySection),
  },
  {
    id: 'dab',
    label: 'Radiofonia DAB+',
    element: createElement(DabSection),
  },
  {
    id: 'dvb',
    label: 'Telewizja DVB-T',
    element: createElement(DvbSection),
  },
  {
    id: 'amateur',
    label: 'Sieci amatorskie',
    element: createElement(AmateurSection),
  },
  {
    id: 'maritime',
    label: 'Morze',
    element: createElement(MaritimeSection),
  },
  {
    id: 'atlas',
    label: 'Infrastruktura sieci',
    element: createElement(AtlasSection),
  },
  {
    id: 'external',
    label: 'Linki zewnętrzne',
    element: createElement(ExternalSourcesTab),
  },
] as const

export const OPEN_DATA_DEFAULT_SECTION_ID: OpenDataSectionId =
  OPEN_DATA_SECTIONS[0].id

export function findOpenDataSection(
  id: string | undefined | null,
): OpenDataSection | undefined {
  if (!id) {
    return undefined
  }

  return OPEN_DATA_SECTIONS.find((section) => section.id === id)
}

export function isOpenDataSectionId(id: string): id is OpenDataSectionId {
  return findOpenDataSection(id) !== undefined
}
