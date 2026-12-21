import { describe, expect, it } from 'vitest'

import { EMPTY_VALUE } from './format'
import {
  LABEL_GROUPS,
  UNKNOWN_LABEL,
  isKnownLabel,
  labelOf,
  type LabelGroup,
} from './labels'

describe('labelOf', () => {
  it('returns the empty value for missing or blank input', () => {
    expect(labelOf('stationStatus', null)).toBe(EMPTY_VALUE)
    expect(labelOf('stationStatus', undefined)).toBe(EMPTY_VALUE)
    expect(labelOf('stationStatus', '')).toBe(EMPTY_VALUE)
    expect(labelOf('stationStatus', '   ')).toBe(EMPTY_VALUE)
  })

  it('returns a Polish human fallback for unknown codes, never the raw code', () => {
    expect(labelOf('stationStatus', 'SOMETHING_NEW')).toBe(UNKNOWN_LABEL)
    expect(labelOf('stationStatus', 'SOMETHING_NEW')).not.toBe('SOMETHING_NEW')
    expect(labelOf('stationStatus', 'toString')).toBe(UNKNOWN_LABEL)
    expect(isKnownLabel('stationStatus', 'ACTIVE')).toBe(true)
    expect(isKnownLabel('stationStatus', 'SOMETHING_NEW')).toBe(false)
    expect(isKnownLabel('stationStatus', null)).toBe(false)
  })

  it.each<[LabelGroup, string, string]>([
    ['stationStatus', 'ACTIVE', 'Aktywna'],
    ['stationStatus', 'EXPIRED', 'Wygasła'],
    ['stationStatus', 'CONFIRMED_DEAD', 'Potwierdzona likwidacja'],
    ['stationKind', 'FB', 'Stacja bazowa'],
    ['stationKind', 'REPEATER', 'Przemiennik'],
    ['sourceType', 'RRL', 'Rejestr RRL (UKE)'],
    ['sourceType', 'COMMUNITY', 'Dane społecznościowe'],
    ['dataQuality', 'HIGH', 'Wysoka'],
    ['dataQuality', 'UNKNOWN', 'Nieznana'],
    ['locationPrecision', 'PACKED_DMS', 'DMS (spakowane)'],
    ['locationPrecision', 'CITY', 'Centroid miejscowości'],
    ['modulation', 'PULSE', 'Impulsowa'],
    ['modulation', 'UNKNOWN', 'Nieznana'],
    ['modulationSource', 'INFERRED', 'Wnioskowana'],
    ['polarization', 'H', 'Pozioma (H)'],
    ['channelRole', 'TX', 'Nadawcza'],
    ['channelRole', 'RX', 'Odbiorcza'],
    ['channelRole', 'LINK', 'Łącze'],
    ['channelStatus', 'ACTIVE', 'Aktywna'],
    ['audibility', 'AUDIBLE', 'W zasięgu'],
    ['audibility', 'MARGINAL', 'Na granicy zasięgu'],
    ['liveStatus', 'ONLINE', 'Online'],
    ['liveStatus', 'LANDED', 'Wylądowana'],
    ['liveKind', 'repeater', 'Przemiennik'],
    ['liveKind', 'websdr', 'WebSDR'],
    ['liveSource', 'BRANDMEISTER', 'BrandMeister'],
    ['liveSource', 'FM_POLAND', 'FM Poland'],
    ['repeaterKind', 'REPEATER', 'Przemiennik'],
    ['repeaterKind', 'HOTSPOT', 'Hotspot'],
    ['webSdrType', 'KIWISDR', 'KiwiSDR'],
    ['aprsPacketType', 'POSITION', 'Pozycja'],
    ['aprsPacketType', 'WEATHER', 'Pogoda'],
    ['meshSource', 'MESHTASTIC', 'Meshtastic'],
    ['meshRole', 'ROUTER', 'Router'],
    ['dataFreshness', 'LIVE', 'Na żywo'],
    ['dataFreshness', 'HOURLY', 'Godzinowa'],
    ['dataFreshness', 'DAILY', 'Dzienna'],
    ['dataFreshness', 'WEEKLY', 'Tygodniowa'],
    ['dataFreshness', 'ARCHIVAL', 'Archiwalna'],
    ['dataFreshness', 'MANUAL', 'Ręczna'],
    ['dataFreshness', 'STALE', 'Nieaktualna'],
    ['dataFreshness', 'OK', 'Aktualna'],
    ['freshnessSource', 'UKE', 'Dane UKE'],
    ['freshnessSource', 'RRL', 'Rejestr RRL (UKE)'],
    ['freshnessSource', 'RADIOLINK', 'Łącza radiolinkowe (UKE)'],
    ['freshnessSource', 'OPENCELLID', 'OpenCelliD'],
    ['freshnessSource', 'OSM', 'OpenStreetMap'],
    ['freshnessSource', 'FETCH', 'Pobieranie danych'],
    ['sourceCategory', 'UKE_OPEN_DATA', 'Otwarte dane UKE'],
    ['sourceCategory', 'NETWORK_INFRA', 'Infrastruktura sieciowa'],
    ['workerCategory', 'BROADCAST', 'Radiofonia i telewizja'],
    ['workerCategory', 'UNCATEGORIZED', 'Bez kategorii'],
    ['sourceAuthMode', 'FREE_NO_KEY', 'Bez klucza'],
    ['sourceAuthMode', 'PAID', 'Płatne'],
    ['licenseStatus', 'approved', 'Zatwierdzona'],
    ['licenseStatus', 'pending', 'Oczekująca'],
    ['licenseStatus', 'rejected', 'Odrzucona'],
    ['acquisitionMode', 'AUTO_BULK', 'Automatyczny zbiorczy'],
    ['acquisitionMode', 'AUTO_KEY', 'Automatyczny klucz'],
    ['acquisitionMode', 'SEMI_MANUAL', 'Półręczny'],
    ['acquisitionMode', 'MANUAL_ONLY', 'Tylko ręczny'],
    ['acquisitionMode', 'DROP', 'Wyłączony'],
    ['ingestStatus', 'RUNNING', 'W toku'],
    ['ingestStatus', 'SUCCEEDED', 'Zakończony'],
    ['ingestStatus', 'FAILED', 'Nieudany'],
    ['ingestPhase', 'DOWNLOAD', 'Pobieranie'],
    ['ingestPhase', 'WRITE', 'Zapis'],
    ['workerStatus', 'RUNNING', 'W toku'],
    ['workerStatus', 'OK', 'Działa'],
    ['workerStatus', 'SKIPPED', 'Pominięty'],
    ['workerStatus', 'DEGRADED', 'Ograniczony'],
    ['workerStatus', 'FAILED', 'Nieudany'],
    ['workerKind', 'LIVE_STREAM', 'Strumień na żywo'],
    ['workerKind', 'BATCH_INGEST', 'Import wsadowy'],
    ['workerDataCategory', 'STATIONS', 'Stacje'],
    ['workerDataCategory', 'LIVE_VESSELS', 'Statki (na żywo)'],
    ['workerDataCategory', 'NETWORK_CITIES', 'Miasta sieciowe'],
    ['workerDataCategory', 'NETWORK_FACILITIES', 'Obiekty infrastruktury sieciowej'],
    ['workerDataCategory', 'NETWORK_ROUTES', 'Trasy sieciowe'],
    ['workerDataCategory', 'SUBMARINE_CABLES', 'Kable podmorskie'],
    ['workerFetchMode', 'HTTP_JSON', 'HTTP (JSON)'],
    ['workerFetchMode', 'WEBSOCKET', 'WebSocket'],
    ['workerDeploymentKind', 'scheduled_task', 'Zadanie cykliczne'],
    ['workerHealthMode', 'interval', 'Interwał'],
    ['alertEventStatus', 'PENDING', 'Oczekuje'],
    ['alertEventStatus', 'SENT', 'Wysłany'],
    ['manualImportStatus', 'UPLOADED', 'W kolejce'],
    ['manualImportStatus', 'PARSING', 'Przetwarzanie'],
    ['watchdogChannel', 'DISCORD_WEBHOOK', 'Discord'],
    ['watchdogEvent', 'STATION_EXPIRED', 'Wygaśnięcie stacji'],
    ['watchdogEvent', 'TEST', 'Test'],
    ['eventType', 'STATION_NEW', 'Nowa stacja'],
    ['eventType', 'BTS_MATCH_CHANGED', 'Zmiana dopasowania BTS'],
    ['eventType', 'SATELLITE_PASS', 'Przelot satelity'],
    ['userRole', 'admin', 'Administrator'],
    ['btsStatus', 'OBSERVED', 'Obserwowana'],
    ['btsStatus', 'UNKNOWN', 'Nieznana'],
    ['btsStatus', 'EXPIRED', 'Wygasła'],
    ['btsMatch', 'MATCHED', 'Połączone'],
    ['btsMatch', 'AMBIGUOUS', 'Wymaga weryfikacji'],
    ['btsNetworkType', 'NR', '5G NR'],
    ['btsNetworkType', 'IOT', 'IoT'],
    ['btsLocationPrecision', 'UKE_PERMIT', 'Współrzędne z pozwolenia UKE'],
    ['btsLocationPrecision', 'ESTIMATED', 'Szacowana OpenCelliD'],
    ['btsOperator', 't-mobile', 'T-Mobile'],
    ['amateurStatus', 'on_air', 'Na powietrzu'],
    ['atlasStatus', 'connected', 'Połączony'],
    ['lorawanPlacement', 'OUTDOOR', 'Zewnętrzna'],
    ['lorawanPlacement', 'INDOOR', 'Wewnętrzna'],
    ['lorawanFrequencyPlanSource', 'inferred_pl', 'Wnioskowany z bbox PL'],
    ['dabScope', 'national', 'Krajowa'],
    ['dabScope', 'experimental', 'Eksperymentalna'],
    ['dvbScope', 'cross_border', 'Przygraniczna'],
    ['maritimeFeatureType', 'WRECK', 'Wrak'],
    ['maritimeStatus', 'operational', 'Eksploatowana'],
    ['maritimeStatus', 'construction', 'W budowie'],
    ['maritimeStatus', 'obowiązujący', 'Obowiązujący'],
    ['maritimeSubstrate', 'coarse substrate', 'Grube osady'],
    ['maritimeBiozone', 'infralittoral', 'Infralitoral'],
    ['maritimeSource', 'emodnet_ha', 'EMODnet Aktywność człowieka'],
    ['habitatEnergyClass', 'moderate', 'Umiarkowana'],
    ['habitatSalinity', 'brackish', 'Słonawe'],
    ['habitatOxygen', 'well oxygenated', 'Dobrze natleniona'],
    ['atlasTag', 'anchor', 'Kotwica'],
    ['atlasTag', 'system:anchor', 'Kotwica systemowa'],
    ['atlasTag', 'ipv4', 'IPv4'],
    ['atlasTag', 'system:ipv6', 'IPv6'],
    ['atlasTag', 'builtin', 'Wbudowana'],
    ['atlasTag', 'system', 'Systemowa'],
    ['satelliteStatus', 'IN_ORBIT', 'Na orbicie'],
    ['satelliteCategory', 'weather', 'Pogodowy'],
    ['operatorStatus', 'active', 'Aktywny'],
    ['equipmentStatus', 'aktualny', 'Aktualny'],
    ['numberingCategory', 'PSTN', 'Telefonia stacjonarna'],
    ['numberingCategory', 'MNC', 'Kody sieci komórkowej'],
    ['numberingService', 'S1', 'Usługa telefoniczna'],
    ['numberingZone', '2', 'Strefa 2'],
    [
      'openDataSource',
      'UKE_UNLICENSED_EQUIPMENT',
      'UKE — rejestr urządzeń niezlicencjonowanych',
    ],
  ])('maps %s %s to Polish', (group, value, expected) => {
    expect(labelOf(group, value)).toBe(expected)
    expect(isKnownLabel(group, value)).toBe(true)
  })

  it('uses the unknown fallback for unrecognized values in every group without echoing the raw code', () => {
    for (const group of Object.keys(LABEL_GROUPS) as LabelGroup[]) {
      expect(labelOf(group, 'NEVER_A_REAL_CODE'), group).toBe(UNKNOWN_LABEL)
      expect(isKnownLabel(group, 'NEVER_A_REAL_CODE'), group).toBe(false)
    }
  })

  it('has a non-empty Polish label for every known value in every group', () => {
    for (const [group, values] of Object.entries(LABEL_GROUPS)) {
      for (const [value, label] of Object.entries(values)) {
        expect(label, `${group}.${value}`).toBeTruthy()
        expect(label.trim(), `${group}.${value}`).not.toBe('')
        expect(labelOf(group as LabelGroup, value)).toBe(label)
      }
    }
  })
})
