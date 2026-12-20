import { Info } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { useAppConfig } from '@/features/config/useAppConfig'
import { AMATEUR_PZK_ATTRIBUTION } from '@/features/amateur/amateur'
import {
  ATLAS_APPROXIMATE_NOTE,
  ATLAS_ATTRIBUTION,
  ATLAS_NON_COMMERCIAL_NOTE,
  ATLAS_TERMS_URL,
} from '@/features/atlas/atlas'
import {
  DAB_ATTRIBUTION,
  DAB_LICENSE,
  DAB_SOURCE_LINK_LABEL,
  DAB_SOURCE_URL,
} from '@/features/broadcast/dab'
import {
  DVB_ATTRIBUTION,
  DVB_LICENSE,
  DVB_SOURCE_LINK_LABEL,
  DVB_SOURCE_URL,
} from '@/features/broadcast/dvb'
import {
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_UKE_ATTRIBUTION,
  BTS_UKE_LICENSE,
} from '@/features/bts/bts'
import {
  CELLS_ATTRIBUTION,
  CELLS_EXTERNAL_URL,
  CELLS_LICENSE,
} from '@/features/cells/cells'
import {
  AIR_QUALITY_ATTRIBUTION,
  AIR_QUALITY_LICENSE,
  AIR_QUALITY_SOURCE_LINK_LABEL,
  AIR_QUALITY_SOURCE_URL,
} from '@/features/environment/airQuality'
import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_BATHYMETRY_LICENSE,
  MARITIME_BATHYMETRY_SOURCE_URL,
  MARITIME_EMODNET_LICENSE,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HABITATS_MODELLED,
  MARITIME_HABITATS_SOURCE_URL,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
  MARITIME_HUMAN_ACTIVITIES_SOURCE_URL,
  MARITIME_SIPAM_ATTRIBUTION,
  MARITIME_SIPAM_LICENSE,
  MARITIME_SIPAM_SOURCE_URL,
} from '@/features/maritime/maritime'
import { SPACE_WEATHER_ATTRIBUTION } from '@/features/propagation/format'
import {
  CELESTRAK_ATTRIBUTION,
  CELESTRAK_URL,
  SATELLITE_POSITIONS_LAYER_LABEL,
  SATELLITE_POSITIONS_NOTE,
} from '@/features/satellites/satellitePositions'
import { safeExternalUrl } from '@/lib/format'
import { LORAWAN_ATTRIBUTION, LORAWAN_LICENSE } from '@/lib/lorawan'
import { cn } from '@/lib/utils'

import { MAP_POPOVER_OPEN_SHEET_SELECTOR } from './mapPopover'
import { filterExperimentalLayers } from './layerCatalog'
import {
  useMapUiFilters,
  useMapUiSelection,
} from './MapUiProvider'
import { HOTSPOT_LICENSE } from './mapFeatureDetails'
import type { MapFilters } from './mapUiState'
import {
  CLOUDFLARE_RADAR_ATTRIBUTION,
  GLOBAL_SOLAR_WIND_ATLAS_ATTRIBUTION,
  HELCOM_ATTRIBUTION,
  NETWORK_ENRICHMENT_SOURCE_LINKS,
  NETWORK_GEOGRAPHIC_SOURCE_LINKS,
  NETWORK_GHSL_ATTRIBUTION,
  NETWORK_GISCO_ATTRIBUTION,
  NETWORK_GISCO_NONCOMMERCIAL_NOTE,
  NETWORK_GEONAMES_ATTRIBUTION,
  NETWORK_OSM_ATTRIBUTION,
  NETWORK_PEERINGDB_ATTRIBUTION,
  NETWORK_PEERINGDB_AUP_NOTE,
  NETWORK_PEERINGDB_AUP_URL,
  NETWORK_OPERATOR_SOURCE_LINKS,
  NETWORK_WIKIDATA_ATTRIBUTION,
  OONI_ATTRIBUTION,
  PATH_HIGHLIGHT_NOTICE,
  PCH_IXP_DIRECTORY_ATTRIBUTION,
  ROUTEVIEWS_ATTRIBUTION,
  WRI_AQUEDUCT_ATTRIBUTION,
  WRI_POWER_PLANT_ATTRIBUTION,
} from './networkLayers'
import {
  OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
  ROUTE_EMODNET_ATTRIBUTION,
  ROUTE_EMODNET_LICENSE,
  ROUTE_EMODNET_TERMS_URL,
  ROUTE_OSM_ATTRIBUTION,
  ROUTE_OSM_URL,
  ROUTE_WIKIDATA_ATTRIBUTION,
  ROUTE_WIKIDATA_LICENSE,
  ROUTE_WIKIDATA_LICENSE_URL,
} from './routeLayers'
import {
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  COVERAGE_AGGREGATE_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  OONI_ANOMALY_NOTE,
  PATH_ATTRIBUTION,
} from '@/features/network/network'

const UKE_URL = 'https://www.uke.gov.pl/'
const OPENSTREETMAP_COPYRIGHT_URL = 'https://www.openstreetmap.org/copyright'
const OPENFREEMAP_TOS_URL = 'https://openfreemap.org/tos/'
const OURAIRPORTS_URL = 'https://ourairports.com/'
const OPENAIP_URL = 'https://www.openaip.net/'
const CC_BY_SA_URL = 'https://creativecommons.org/licenses/by-sa/4.0/'
const PRZEMIENNIKI_URL = 'https://przemienniki.net/'
const BRANDMEISTER_URL = 'https://brandmeister.network'
const FM_POLAND_URL = 'https://fm-poland.pl'
const SONDEHUB_URL = 'https://sondehub.org'
const APRS_IS_URL = 'https://www.aprs-is.net/'
const NOAA_SWPC_URL = 'https://www.swpc.noaa.gov/'
const MESH_MAP_URL = 'https://meshmap.net/'
const MESH_CORE_MAP_URL = 'https://map.meshcore.io/'

export interface MapAttributionLink {
  label: string
  href: string
}

export interface MapAttributionEntry {
  id: string
  title: string
  text: string
  license?: string
  links?: readonly MapAttributionLink[]
}

function joinLayerParts(parts: readonly string[]): string {
  if (parts.length <= 1) {
    return parts[0] ?? ''
  }
  if (parts.length === 2) {
    return `${parts[0]} i ${parts[1]}`
  }
  return `${parts.slice(0, -1).join(', ')} i ${parts[parts.length - 1]}`
}

/**
 * Build the compact attribution/legal-link entries for the layers currently
 * visible on the map. Detailed legends and colour keys stay in LayerManager.
 */
export function activeMapAttributions(
  filters: MapFilters,
  asOf: string | null,
): MapAttributionEntry[] {
  const entries: MapAttributionEntry[] = []
  const current = asOf === null
  const push = (entry: MapAttributionEntry) => entries.push(entry)

  // The OpenFreeMap basemap (OpenStreetMap data) is always rendered beneath
  // every layer, historical or current, so its attribution must always be
  // present regardless of layer toggles or `asOf`.
  push({
    id: 'basemap',
    title: 'OpenFreeMap / OpenStreetMap',
    text: '© autorzy OpenStreetMap (ODbL) · OpenFreeMap.',
    license: 'ODbL',
    links: [
      {
        label: 'OpenStreetMap — prawa autorskie',
        href: OPENSTREETMAP_COPYRIGHT_URL,
      },
      { label: 'OpenFreeMap — regulamin', href: OPENFREEMAP_TOS_URL },
    ],
  })

  if (
    filters.showStations ||
    filters.showLinks ||
    filters.showNetworkSites
  ) {
    push({
      id: 'uke-registry',
      title: 'UKE — rejestry i pozwolenia',
      text: `${BTS_UKE_ATTRIBUTION} — rejestry stacji i łącza radiowe.`,
      license: BTS_UKE_LICENSE,
      links: [{ label: 'UKE', href: UKE_URL }],
    })
  }

  if (
    current &&
    (filters.showBtsSites || filters.showBtsClusters || filters.showBtsHeatmap)
  ) {
    push({
      id: 'bts',
      title: 'BTS (połączone)',
      text:
        `Źródła: UKE — ${BTS_UKE_ATTRIBUTION} (pozwolenia, ${BTS_UKE_LICENSE}) · ` +
        `OpenCelliD — obserwacje (${BTS_OPENCELLID_LICENSE}). ` +
        BTS_OPENCELLID_ATTRIBUTION,
      license: `${BTS_UKE_LICENSE} / ${BTS_OPENCELLID_LICENSE}`,
      links: [
        { label: 'UKE', href: UKE_URL },
        { label: 'OpenCelliD', href: CELLS_EXTERNAL_URL },
        { label: 'CC BY-SA 4.0', href: CC_BY_SA_URL },
      ],
    })
  }

  if (current && filters.showHotspots) {
    push({
      id: 'hotspots',
      title: 'Hotspoty JST',
      text: `Dane publiczne hotspotów JST (${HOTSPOT_LICENSE}).`,
      license: HOTSPOT_LICENSE,
    })
  }

  if (current && filters.showBroadband) {
    push({
      id: 'broadband',
      title: 'SIIS 2020',
      text: 'SIIS 2020 — dane archiwalne UKE.',
      links: [{ label: 'UKE', href: UKE_URL }],
    })
  }

  if (current && filters.showOsm) {
    push({
      id: 'osm',
      title: 'OpenStreetMap',
      text: '© autorzy OpenStreetMap (ODbL).',
      license: 'ODbL',
      links: [
        {
          label: 'OpenStreetMap',
          href: OPENSTREETMAP_COPYRIGHT_URL,
        },
      ],
    })
  }

  if (
    current &&
    (filters.showAirports || filters.showNavaids || filters.showAirspaces)
  ) {
    push({
      id: 'aviation',
      title: 'Dane lotnicze',
      text: 'Dane referencyjne — nie do nawigacji. Źródła: OurAirports / OpenAIP.',
      links: [
        { label: 'OurAirports', href: OURAIRPORTS_URL },
        { label: 'OpenAIP', href: OPENAIP_URL },
      ],
    })
  }

  if (current && filters.showLorawanGateways) {
    push({
      id: 'lorawan',
      title: 'LoRaWAN',
      text: `${LORAWAN_ATTRIBUTION} ${LORAWAN_LICENSE}`,
      license: LORAWAN_LICENSE,
    })
  }

  if (current && filters.showDrapHaf) {
    push({
      id: 'drap',
      title: 'D-RAP HAF',
      text: SPACE_WEATHER_ATTRIBUTION,
      links: [{ label: 'NOAA SWPC', href: NOAA_SWPC_URL }],
    })
  }

  if (current && filters.showAirQuality) {
    push({
      id: 'air-quality',
      title: 'Jakość powietrza',
      text: AIR_QUALITY_ATTRIBUTION,
      license: AIR_QUALITY_LICENSE,
      links: [
        {
          label: AIR_QUALITY_SOURCE_LINK_LABEL,
          href: AIR_QUALITY_SOURCE_URL,
        },
      ],
    })
  }

  if (current && filters.showBroadcastSites) {
    push({
      id: 'broadcast-dab',
      title: 'Radiofonia DAB+',
      text: DAB_ATTRIBUTION,
      license: DAB_LICENSE,
      links: [{ label: DAB_SOURCE_LINK_LABEL, href: DAB_SOURCE_URL }],
    })
  }

  if (current && filters.showBroadcastDvbSites) {
    push({
      id: 'broadcast-dvb',
      title: 'Telewizja DVB-T',
      text: DVB_ATTRIBUTION,
      license: DVB_LICENSE,
      links: [{ label: DVB_SOURCE_LINK_LABEL, href: DVB_SOURCE_URL }],
    })
  }

  if (current && filters.showAmateurNodes) {
    push({
      id: 'amateur-nodes',
      title: 'Repeatery społecznościowe',
      text: AMATEUR_PZK_ATTRIBUTION,
      links: [{ label: 'przemienniki.net', href: PRZEMIENNIKI_URL }],
    })
  }

  if (current && filters.showAtlasProbes) {
    push({
      id: 'atlas',
      title: 'RIPE Atlas',
      text: `${ATLAS_ATTRIBUTION}. ${ATLAS_NON_COMMERCIAL_NOTE} ${ATLAS_APPROXIMATE_NOTE}`,
      links: [
        { label: 'Warunki RIPE Atlas', href: ATLAS_TERMS_URL },
      ],
    })
  }

  if (current && filters.showCellSites) {
    push({
      id: 'cell-sites',
      title: 'OpenCelliD (surowe)',
      text: CELLS_ATTRIBUTION,
      license: CELLS_LICENSE,
      links: [
        { label: 'OpenCelliD', href: CELLS_EXTERNAL_URL },
        { label: 'CC BY-SA 4.0', href: CC_BY_SA_URL },
      ],
    })
  }

  if (
    current &&
    (filters.showMaritimeZones ||
      filters.showMaritimePorts ||
      filters.showMaritimeFeatures)
  ) {
    push({
      id: 'maritime-sipam',
      title: 'SIPAM',
      text: MARITIME_SIPAM_ATTRIBUTION,
      license: MARITIME_SIPAM_LICENSE,
      links: [{ label: 'SIPAM', href: MARITIME_SIPAM_SOURCE_URL }],
    })
  }

  if (current && filters.showMaritimeBathymetry) {
    push({
      id: 'maritime-bathymetry',
      title: 'EMODnet Batymetria',
      text: MARITIME_BATHYMETRY_ATTRIBUTION,
      license: MARITIME_BATHYMETRY_LICENSE,
      links: [
        {
          label: 'EMODnet Batymetria',
          href: MARITIME_BATHYMETRY_SOURCE_URL,
        },
      ],
    })
  }

  if (current && filters.showSeabedHabitats) {
    push({
      id: 'maritime-habitats',
      title: 'EMODnet Siedliska',
      text: `${MARITIME_HABITATS_ATTRIBUTION} ${MARITIME_HABITATS_MODELLED}`,
      license: MARITIME_EMODNET_LICENSE,
      links: [
        {
          label: 'EMODnet Siedliska',
          href: MARITIME_HABITATS_SOURCE_URL,
        },
      ],
    })
  }

  if (current && filters.showHumanActivities) {
    push({
      id: 'maritime-human-activities',
      title: 'EMODnet Aktywność człowieka',
      text: MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
      license: MARITIME_EMODNET_LICENSE,
      links: [
        {
          label: 'EMODnet',
          href: MARITIME_HUMAN_ACTIVITIES_SOURCE_URL,
        },
      ],
    })
  }

  if (current && filters.showSatellitePositions) {
    push({
      id: 'satellite-positions',
      title: SATELLITE_POSITIONS_LAYER_LABEL,
      text: `${CELESTRAK_ATTRIBUTION}. ${SATELLITE_POSITIONS_NOTE}`,
      links: [{ label: 'CelesTrak', href: CELESTRAK_URL }],
    })
  }

  if (current && filters.showLiveRepeaters) {
    push({
      id: 'live-repeaters',
      title: 'Przemienniki',
      text: 'Dane: BrandMeister / FM Poland / lista lokalna.',
      links: [
        { label: 'BrandMeister', href: BRANDMEISTER_URL },
        { label: 'FM Poland', href: FM_POLAND_URL },
      ],
    })
  }

  if (current && filters.showSondes) {
    push({
      id: 'live-sondes',
      title: 'Sondy',
      text: 'Dane: SondeHub (CC BY-SA 2.0).',
      license: 'CC BY-SA 2.0',
      links: [{ label: 'SondeHub', href: SONDEHUB_URL }],
    })
  }

  if (current && filters.showAprs) {
    push({
      id: 'live-aprs',
      title: 'APRS',
      text: 'Dane: APRS-IS — amatorskie dane społecznościowe (stan bieżący 24 h).',
      links: [{ label: 'APRS-IS', href: APRS_IS_URL }],
    })
  }

  if (current && filters.showWebSdrs) {
    push({
      id: 'live-websdrs',
      title: 'WebSDR',
      text: 'Dane: KiwiSDR / WebSDR / operator odbiornika.',
    })
  }

  if (
    current &&
    filters.showMesh &&
    (filters.showMeshtastic || filters.showMeshcore)
  ) {
    push({
      id: 'mesh',
      title: 'Mesh',
      text:
        'Dane: Meshtastic MQTT via MeshMap.net; MeshCore Map. ' +
        'Niepowiązane z projektami Meshtastic/MeshCore.',
      links: [
        { label: 'MeshMap.net', href: MESH_MAP_URL },
        { label: 'MeshCore Map', href: MESH_CORE_MAP_URL },
      ],
    })
  }

  const networkGeographicActive =
    filters.showNetworkCities || filters.showNetworkCityBoundaries
  const networkInfrastructureActive =
    filters.showNetworkFacilities ||
    filters.showNetworkIxps ||
    filters.showNetworkPerformance ||
    filters.showNetworkAsnPresence

  if (current && networkGeographicActive) {
    push({
      id: 'network-geonames',
      title: 'GeoNames',
      text: NETWORK_GEONAMES_ATTRIBUTION,
      license: 'CC BY 4.0',
      links: [
        { label: 'GeoNames', href: NETWORK_GEOGRAPHIC_SOURCE_LINKS.geonames },
      ],
    })
    push({
      id: 'network-ghsl',
      title: 'GHSL UCDB',
      text: NETWORK_GHSL_ATTRIBUTION,
      license: 'CC BY 4.0',
      links: [
        { label: 'GHSL UCDB', href: NETWORK_GEOGRAPHIC_SOURCE_LINKS.ghsl },
      ],
    })
    push({
      id: 'network-gisco',
      title: 'Eurostat/GISCO',
      text: `${NETWORK_GISCO_ATTRIBUTION}. ${NETWORK_GISCO_NONCOMMERCIAL_NOTE}`,
      links: [
        {
          label: 'Eurostat/GISCO',
          href: NETWORK_GEOGRAPHIC_SOURCE_LINKS.gisco,
        },
      ],
    })
  }

  if (current && networkInfrastructureActive) {
    push({
      id: 'network-peeringdb',
      title: NETWORK_PEERINGDB_ATTRIBUTION,
      text: `${NETWORK_PEERINGDB_ATTRIBUTION}. ${NETWORK_PEERINGDB_AUP_NOTE}.`,
      links: [
        { label: 'PeeringDB — AUP', href: NETWORK_PEERINGDB_AUP_URL },
      ],
    })
    push({
      id: 'network-wikidata',
      title: 'Wikidata',
      text: `${NETWORK_WIKIDATA_ATTRIBUTION}.`,
      license: 'CC0',
      links: [
        { label: 'Wikidata', href: NETWORK_OPERATOR_SOURCE_LINKS.wikidata },
      ],
    })
  }

  if (current && (networkGeographicActive || networkInfrastructureActive)) {
    push({
      id: 'network-osm',
      title: 'OpenStreetMap',
      text: NETWORK_OSM_ATTRIBUTION,
      license: 'ODbL',
      links: [
        {
          label: 'OpenStreetMap — prawa autorskie',
          href: NETWORK_GEOGRAPHIC_SOURCE_LINKS.osm,
        },
      ],
    })
  }

  const fiberRoutesActive = filters.showFiberRoutes
  const submarineCablesActive = filters.showSubmarineCables
  const submarineLandingsActive = filters.showSubmarineLandings
  const routeLayersActive =
    fiberRoutesActive || submarineCablesActive || submarineLandingsActive

  if (current && routeLayersActive) {
    const osmLayerParts: string[] = []
    if (fiberRoutesActive) {
      osmLayerParts.push('trasy światłowodowe')
    }
    if (submarineCablesActive) {
      osmLayerParts.push('kable podmorskie')
    }
    if (submarineLandingsActive) {
      osmLayerParts.push('punkty lądowania')
    }
    push({
      id: 'network-routes-osm',
      title: 'OpenStreetMap',
      text: `${ROUTE_OSM_ATTRIBUTION} — ${joinLayerParts(osmLayerParts)}.`,
      license: 'ODbL',
      links: [
        {
          label: 'OpenStreetMap — prawa autorskie',
          href: ROUTE_OSM_URL,
        },
      ],
    })
  }

  // EMODnet Human Activities imports submarine cable routes only.
  if (current && submarineCablesActive) {
    push({
      id: 'network-routes-emodnet',
      title: 'EMODnet Human Activities',
      text: ROUTE_EMODNET_ATTRIBUTION,
      license: ROUTE_EMODNET_LICENSE,
      links: [
        {
          label: 'EMODnet — warunki korzystania',
          href: ROUTE_EMODNET_TERMS_URL,
        },
      ],
    })
  }

  // Wikidata supplies optional metadata for both route kinds and landings.
  if (current && routeLayersActive) {
    push({
      id: 'network-routes-wikidata',
      title: 'Wikidata',
      text: `${ROUTE_WIKIDATA_ATTRIBUTION}.`,
      license: ROUTE_WIKIDATA_LICENSE,
      links: [
        {
          label: 'Wikidata — licencja',
          href: ROUTE_WIKIDATA_LICENSE_URL,
        },
      ],
    })
  }

  // OPEN_FIBRE_DATA is a pending fibre-route source; show its note for that layer.
  if (current && fiberRoutesActive) {
    push({
      id: 'network-routes-open-fibre-data',
      title: 'Open Fibre Data Standard',
      text: OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
    })
  }

  // HELCOM HOLAS 3 contributes Baltic submarine cables only.
  if (current && submarineCablesActive) {
    push({
      id: 'network-routes-helcom',
      title: 'HELCOM HOLAS 3',
      text: `${HELCOM_ATTRIBUTION} — kable podmorskie Obszaru Morza Bałtyckiego (HELCOM HOLAS 3 Dataset 2023).`,
      license: 'CC-BY',
      links: [{ label: 'HELCOM', href: NETWORK_ENRICHMENT_SOURCE_LINKS.helcom }],
    })
  }

  if (current && filters.showNetworkPerformance) {
    push({
      id: 'network-performance',
      title: 'Wydajność i pojemność IXP',
      text:
        `PeeringDB (AUP, użycie badawcze/niekomercyjne) i PCH IXP Directory (CC BY-NC-SA 3.0) — dane deklarowane; ` +
        `M-Lab NDT (CC0 1.0) i Speedtest by Ookla (CC BY-NC-SA 4.0) — dane zmierzone. ` +
        `${DECLARED_IXP_METRIC_NOTE} ${MEASURED_PERF_METRIC_NOTE}`,
      license: 'CC0 1.0 / CC BY-NC-SA 4.0 / CC BY-NC-SA 3.0 / PeeringDB AUP',
      links: [
        {
          label: 'PeeringDB — AUP',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.peeringdb,
        },
        {
          label: 'PCH IXP Directory',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.pch,
        },
        {
          label: 'M-Lab NDT',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.mlaB,
        },
        {
          label: 'Speedtest by Ookla',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.ookla,
        },
      ],
    })
  }

  if (current && filters.showNetworkCoverage) {
    push({
      id: 'network-coverage',
      title: 'Pokrycie krajowe',
      text:
        `ARCEP (Licence Ouverte) · Ofcom — Connected Nations (OGL v3.0) · ` +
        `RTR Breitbandatlas (CC BY 3.0 AT) · ANACOM — GEO.ANACOM (CC BY 4.0). ` +
        `${COVERAGE_AGGREGATE_NOTE}`,
      license: 'Licence Ouverte / OGL v3.0 / CC BY 3.0 AT / CC BY 4.0',
      links: [
        { label: 'ARCEP', href: NETWORK_ENRICHMENT_SOURCE_LINKS.arcep },
        { label: 'Ofcom', href: NETWORK_ENRICHMENT_SOURCE_LINKS.ofcom },
        { label: 'RTR Breitbandatlas', href: NETWORK_ENRICHMENT_SOURCE_LINKS.rtr },
        { label: 'ANACOM', href: NETWORK_ENRICHMENT_SOURCE_LINKS.anacom },
      ],
    })
  }

  if (current && filters.showNetworkAsnPresence) {
    push({
      id: 'network-asn-presence',
      title: 'Obecność ASN (logiczna)',
      text:
        `${ROUTEVIEWS_ATTRIBUTION}; PeeringDB (AUP, użycie badawcze/niekomercyjne). ` +
        `Obecność logiczna ASN — nie fizyczna trasa; bez krawędzi BGP.`,
      license: 'CC BY 4.0 / PeeringDB AUP',
      links: [
        {
          label: 'RouteViews',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.routeviews,
        },
        {
          label: 'PeeringDB — AUP',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.peeringdb,
        },
      ],
    })
  }

  if (current && filters.showNetworkOutageEvents) {
    push({
      id: 'network-outage-events',
      title: 'Awarie/ruch',
      text:
        `${CLOUDFLARE_RADAR_ATTRIBUTION}; ${OONI_ATTRIBUTION}; ` +
        `${PCH_IXP_DIRECTORY_ATTRIBUTION}. ${CLOUDFLARE_RADAR_SAMPLE_NOTE} ` +
        `${OONI_ANOMALY_NOTE}`,
      license: 'CC BY-NC 4.0 / CC BY-NC-SA 4.0 / CC BY-NC-SA 3.0',
      links: [
        {
          label: 'Cloudflare Radar',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.cloudflareRadar,
        },
        { label: 'OONI', href: NETWORK_ENRICHMENT_SOURCE_LINKS.ooni },
        { label: 'PCH IXP Directory', href: NETWORK_ENRICHMENT_SOURCE_LINKS.pch },
      ],
    })
  }

  if (current && filters.showPathHighlight) {
    push({
      id: 'network-path-highlight',
      title: 'Podświetlenie ścieżki',
      text: `${PATH_ATTRIBUTION}. ${PATH_HIGHLIGHT_NOTICE}.`,
      license: 'ODbL / CC BY 4.0 / CC0',
      links: [
        {
          label: 'OpenStreetMap — prawa autorskie',
          href: ROUTE_OSM_URL,
        },
        {
          label: 'EMODnet — warunki korzystania',
          href: ROUTE_EMODNET_TERMS_URL,
        },
        {
          label: 'Wikidata — licencja',
          href: ROUTE_WIKIDATA_LICENSE_URL,
        },
      ],
    })
  }

  if (current && filters.showNetworkFacilities) {
    push({
      id: 'network-facilities-environment',
      title: 'Kontekst środowiskowy obiektów',
      text:
        `${HELCOM_ATTRIBUTION}; ${WRI_AQUEDUCT_ATTRIBUTION}; ` +
        `${WRI_POWER_PLANT_ATTRIBUTION}; ${GLOBAL_SOLAR_WIND_ATLAS_ATTRIBUTION}.`,
      license: 'CC-BY / CC BY 4.0',
      links: [
        { label: 'HELCOM', href: NETWORK_ENRICHMENT_SOURCE_LINKS.helcom },
        {
          label: 'WRI Aqueduct',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.wriAqueduct,
        },
        {
          label: 'WRI Global Power Plant Database',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.wriPowerPlants,
        },
        {
          label: 'Global Solar Atlas',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.globalSolarAtlas,
        },
        {
          label: 'Global Wind Atlas',
          href: NETWORK_ENRICHMENT_SOURCE_LINKS.globalWindAtlas,
        },
      ],
    })
  }

  return entries
}

/**
 * Flatten the active attributions into strings for exports such as the PNG
 * snapshot footer, preserving title, licence and full attribution text.
 */
export function activeMapAttributionTexts(
  filters: MapFilters,
  asOf: string | null,
): string[] {
  return activeMapAttributions(filters, asOf).map((entry) => {
    const license = entry.license ? ` (${entry.license})` : ''
    return `${entry.title}${license}: ${entry.text}`
  })
}

export interface MapAttributionsButtonProps {
  filters?: MapFilters
  asOf?: string | null
  className?: string
}

/**
 * Persistent compact "Atrybucje" disclosure in the map controls. It renders
 * the active-layer attribution/legal-link summary without opening LayerManager
 * and wraps below the control row so it never becomes a full-map sheet.
 */
export function MapAttributionsButton({
  filters,
  asOf,
  className,
}: MapAttributionsButtonProps) {
  const storeFilters = useMapUiFilters()
  const { asOf: storeAsOf } = useMapUiSelection()
  const { config } = useAppConfig()
  const experimentalMapLayers = config.features.experimental_map_layers
  const baseFilters = filters ?? storeFilters
  const effectiveFilters = useMemo(
    () => filterExperimentalLayers(baseFilters, experimentalMapLayers),
    [baseFilters, experimentalMapLayers],
  )
  const effectiveAsOf = asOf === undefined ? storeAsOf : asOf
  const [open, setOpen] = useState(false)
  const buttonRef = useRef<HTMLButtonElement>(null)
  const entries = useMemo(
    () => activeMapAttributions(effectiveFilters, effectiveAsOf),
    [effectiveAsOf, effectiveFilters],
  )

  useEffect(() => {
    if (!open) {
      return
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) {
        return
      }

      // Let an open modal Sheet consume its own Escape first.
      if (document.querySelector(MAP_POPOVER_OPEN_SHEET_SELECTOR)) {
        return
      }

      event.preventDefault()
      setOpen(false)
      buttonRef.current?.focus()
    }

    document.addEventListener('keydown', handleKeyDown)
    return () => document.removeEventListener('keydown', handleKeyDown)
  }, [open])

  return (
    <>
      <Button
        ref={buttonRef}
        type="button"
        variant="secondary"
        size="sm"
        className={cn(
          'pointer-events-auto h-9 gap-1.5 rounded-full shadow-sm pointer-coarse:min-h-11 pointer-coarse:min-w-11',
          className,
        )}
        aria-label="Atrybucje"
        aria-expanded={open}
        aria-controls="map-attributions-panel"
        onClick={() => setOpen((current) => !current)}
      >
        <Info aria-hidden="true" />
        <span className="hidden sm:inline">Atrybucje</span>
      </Button>

      {open ? (
        <div className="order-last w-full min-w-0">
          <section
            id="map-attributions-panel"
            data-testid="map-attributions-panel"
            aria-label="Atrybucje aktywnych warstw"
            className="pointer-events-auto flex max-h-[min(45dvh,22rem)] w-[min(22rem,calc(100vw-1.5rem))] max-w-full flex-col gap-2 overflow-y-auto rounded-lg border border-border bg-card/95 p-3 text-card-foreground shadow-lg backdrop-blur supports-backdrop-filter:bg-card/85"
          >
            <p className="text-xs font-semibold text-foreground">
              Atrybucje aktywnych warstw
            </p>
            {entries.length === 0 ? (
              <p className="text-[11px] text-muted-foreground">
                Brak aktywnych atrybucji.
              </p>
            ) : (
              <ul className="flex min-w-0 flex-col gap-2.5">
                {entries.map((entry) => (
                  <li
                    key={entry.id}
                    data-testid={`map-attribution-${entry.id}`}
                    className="flex min-w-0 flex-col gap-0.5 border-b border-border/50 pb-2 last:border-0 last:pb-0"
                  >
                    <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                      <span className="text-[11px] font-semibold break-words text-foreground">
                        {entry.title}
                      </span>
                      {entry.license ? (
                        <Badge
                          variant="outline"
                          className="text-[10px] break-words"
                        >
                          {entry.license}
                        </Badge>
                      ) : null}
                    </div>
                    <p className="text-[11px] break-words text-muted-foreground [overflow-wrap:anywhere]">
                      {entry.text}
                    </p>
                    {entry.links && entry.links.length > 0 ? (
                      <div className="flex flex-wrap gap-x-3 gap-y-0.5 text-[11px]">
                        {entry.links.map((link) => {
                          const href = safeExternalUrl(link.href)
                          if (!href) {
                            return null
                          }

                          return (
                            <a
                              key={`${entry.id}-${link.href}`}
                              href={href}
                              target="_blank"
                              rel="noopener noreferrer"
                              className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center max-w-full break-all text-primary underline underline-offset-4 hover:text-foreground"
                            >
                              {link.label}
                            </a>
                          )
                        })}
                      </div>
                    ) : null}
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      ) : null}
    </>
  )
}
