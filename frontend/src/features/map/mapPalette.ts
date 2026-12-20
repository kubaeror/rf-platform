import type { Theme } from '@/theme/theme'

/**
 * Colour palette for every custom MapLibre layer, label and legend.
 *
 * Light and dark palettes are explicit and immutable-by-convention: callers
 * pass the palette for the active theme into the layer builders instead of
 * mutating module-level colour state. Feature-category hues stay consistent
 * between themes (so a marker keeps its semantic colour), while neutral
 * navigation colours — label text/halo, outlines, overlays and base statuses —
 * adapt for contrast on the light positron and dark base styles.
 */
export interface MapPalette {
  theme: Theme
  /** Map surface shown behind tiles while loading or at tile seams. */
  background: string
  labelText: string
  labelHalo: string
  markerStroke: string
  overlay: {
    selected: string
    scan: string
    sondeTrack: string
    sondeHalo: string
    losClear: string
    losBlocked: string
    losTargetFill: string
    losTargetStroke: string
    measure: string
  }
  stationStatus: {
    active: string
    expired: string
    confirmedDead: string
    unknown: string
  }
  linkStatus: {
    active: string
    expired: string
    confirmedDead: string
    unknown: string
  }
  networkSite: string
  hotspot: string
  osmOther: string
  broadband: string
  btsMatch: {
    matched: string
    ukeOnly: string
    opencellidOnly: string
    ambiguous: string
    unknown: string
  }
  btsClusters: {
    fill: string
    text: string
  }
  btsHeatmap: {
    transparent: string
    low: string
    medium: string
    high: string
    max: string
  }
  lorawan: {
    online: string
    offline: string
    unknown: string
  }
  liveRepeaterStroke: {
    online: string
    offline: string
  }
  liveRepeaterSource: {
    brandmeister: string
    fmPoland: string
    fallback: string
  }
  airport: string
  airportTypes: {
    large: string
    medium: string
    heliport: string
    seaplane: string
    closed: string
  }
  navaid: string
  navaidTypes: {
    vor: string
    ndb: string
    dme: string
    fallback: string
  }
  airspaceFill: string
  airspaceTypes: {
    ctr: string
    tma: string
    atz: string
    rmz: string
    tra: string
    tsa: string
    fallback: string
  }
  osmCategory: {
    tower: string
    antenna: string
    bts: string
    repeater: string
    fallback: string
  }
  aprsPacket: {
    weather: string
    telemetry: string
    status: string
    fallback: string
  }
  liveSonde: string
  webSdr: string
  mesh: {
    meshtastic: string
    meshcore: string
  }
  satellite: string
  networkCity: string
  networkBoundary: string
  networkFacility: string
  networkIxp: string
  fiberRoute: string
  submarineCable: string
  landingPoint: string
  externalLanding: string
  networkPerformanceDeclared: string
  networkPerformanceMeasured: string
  networkCoverage: {
    ramp: [string, string, string]
    missing: string
    tech: {
      gigabit: string
      ftth: string
      '5g': string
      fwa: string
    }
  }
  networkAsnPresence: string
  networkOutage: {
    critical: string
    high: string
    medium: string
    low: string
    unknown: string
  }
  pathHighlight: {
    line: string
    approximate: string
    endpoint: string
  }
  drap: {
    transparent: string
    yellow: string
    orange: string
    red: string
    magenta: string
    purple: string
  }
  airQuality: {
    colors: [
      string,
      string,
      string,
      string,
      string,
      string,
    ]
    missing: string
  }
  dabScope: {
    national: string
    regional: string
    local: string
    experimental: string
    unknown: string
  }
  dvbScope: {
    national: string
    local: string
    experimental: string
    crossBorder: string
    unknown: string
  }
  amateurStatus: {
    onAir: string
    offAir: string
    testing: string
    building: string
    planned: string
    unknown: string
  }
  atlasStatus: {
    connected: string
    disconnected: string
    abandoned: string
    neverConnected: string
    writtenOff: string
    other: string
  }
  cellRadio: {
    GSM: string
    UMTS: string
    LTE: string
    NR: string
    CDMA: string
    other: string
  }
  maidenheadGrid: {
    line: string
    label: string
    halo: string
  }
  maritime: {
    zones: {
      eez: string
      territorialSea: string
      contiguousZone: string
      baseline: string
      fallback: string
    }
    ports: {
      port: string
      roadstead: string
      marina: string
      fallback: string
    }
    restrictions: {
      RESTRICTED_ZONE: string
      SAFETY_ZONE: string
      TRAFFIC_ROUTE: string
      WRECK: string
      CABLE_PIPELINE: string
      WIND_FARM: string
      fallback: string
    }
    windStatus: {
      Operational: string
      Construction: string
      Planned: string
      Approved: string
      fallback: string
    }
    depth: {
      '0-20': string
      '20-50': string
      '50-100': string
      '100+': string
    }
    habitats: {
      MB1: string
      MB2: string
      MB3: string
      MB4: string
      MB5: string
      MC1: string
      MC2: string
      MC3: string
      MC4: string
      MC5: string
    }
    habitatUnknown: string
  }
}

/** Colours shared by both themes because they encode stable data categories. */
function categoricalColors(): Pick<
  MapPalette,
  | 'airport'
  | 'airportTypes'
  | 'navaid'
  | 'navaidTypes'
  | 'airspaceFill'
  | 'airspaceTypes'
  | 'osmOther'
  | 'osmCategory'
  | 'aprsPacket'
  | 'mesh'
  | 'drap'
  | 'airQuality'
  | 'dabScope'
  | 'dvbScope'
  | 'amateurStatus'
  | 'atlasStatus'
  | 'cellRadio'
  | 'maritime'
> {
  return {
    airport: '#67e8f9',
    airportTypes: {
      large: '#f8fafc',
      medium: '#38bdf8',
      heliport: '#f472b6',
      seaplane: '#34d399',
      closed: '#9ca3af',
    },
    navaid: '#fbbf24',
    navaidTypes: {
      vor: '#f59e0b',
      ndb: '#fb7185',
      dme: '#a78bfa',
      fallback: '#fbbf24',
    },
    airspaceFill: '#38bdf8',
    airspaceTypes: {
      ctr: '#22d3ee',
      tma: '#38bdf8',
      atz: '#a3e635',
      rmz: '#facc15',
      tra: '#f472b6',
      tsa: '#fb7185',
      fallback: '#94a3b8',
    },
    osmOther: '#94a3b8',
    osmCategory: {
      tower: '#f472b6',
      antenna: '#a3e635',
      bts: '#facc15',
      repeater: '#fb7185',
      fallback: '#94a3b8',
    },
    aprsPacket: {
      weather: '#22d3ee',
      telemetry: '#fbbf24',
      status: '#94a3b8',
      fallback: '#60a5fa',
    },
    mesh: {
      meshtastic: '#2dd4bf',
      meshcore: '#f472b6',
    },
    drap: {
      transparent: 'rgba(0,0,0,0)',
      yellow: '#facc15',
      orange: '#fb923c',
      red: '#ef4444',
      magenta: '#d946ef',
      purple: '#7e22ce',
    },
    airQuality: {
      colors: [
        '#22c55e',
        '#a3e635',
        '#facc15',
        '#fb923c',
        '#ef4444',
        '#a855f7',
      ],
      missing: '#94a3b8',
    },
    dabScope: {
      national: '#f59e0b',
      regional: '#38bdf8',
      local: '#a3e635',
      experimental: '#f472b6',
      unknown: '#94a3b8',
    },
    dvbScope: {
      national: '#0ea5e9',
      local: '#84cc16',
      experimental: '#f472b6',
      crossBorder: '#a78bfa',
      unknown: '#94a3b8',
    },
    amateurStatus: {
      onAir: '#22c55e',
      offAir: '#94a3b8',
      testing: '#f59e0b',
      building: '#38bdf8',
      planned: '#a78bfa',
      unknown: '#64748b',
    },
    atlasStatus: {
      connected: '#22c55e',
      disconnected: '#f59e0b',
      abandoned: '#94a3b8',
      neverConnected: '#ef4444',
      writtenOff: '#a855f7',
      other: '#64748b',
    },
    cellRadio: {
      GSM: '#f59e0b',
      UMTS: '#38bdf8',
      LTE: '#a78bfa',
      NR: '#f472b6',
      CDMA: '#94a3b8',
      other: '#64748b',
    },
    maritime: {
      zones: {
        eez: '#0ea5e9',
        territorialSea: '#22d3ee',
        contiguousZone: '#38bdf8',
        baseline: '#94a3b8',
        fallback: '#64748b',
      },
      ports: {
        port: '#f59e0b',
        roadstead: '#fbbf24',
        marina: '#34d399',
        fallback: '#94a3b8',
      },
      restrictions: {
        RESTRICTED_ZONE: '#ef4444',
        SAFETY_ZONE: '#f97316',
        TRAFFIC_ROUTE: '#38bdf8',
        WRECK: '#f472b6',
        CABLE_PIPELINE: '#eab308',
        WIND_FARM: '#a78bfa',
        fallback: '#94a3b8',
      },
      windStatus: {
        Operational: '#22c55e',
        Construction: '#f59e0b',
        Planned: '#38bdf8',
        Approved: '#a78bfa',
        fallback: '#94a3b8',
      },
      depth: {
        '0-20': '#a5f3fc',
        '20-50': '#22d3ee',
        '50-100': '#0ea5e9',
        '100+': '#1d4ed8',
      },
      habitats: {
        MB1: '#22c55e',
        MB2: '#84cc16',
        MB3: '#eab308',
        MB4: '#f59e0b',
        MB5: '#b45309',
        MC1: '#06b6d4',
        MC2: '#3b82f6',
        MC3: '#8b5cf6',
        MC4: '#ec4899',
        MC5: '#f43f5e',
      },
      habitatUnknown: '#94a3b8',
    },
  }
}

function lightPalette(): MapPalette {
  const categorical = categoricalColors()

  return {
    theme: 'light',
    background: '#f8fafc',
    labelText: '#0f172a',
    labelHalo: '#ffffff',
    markerStroke: '#0f172a',
    overlay: {
      selected: '#0891b2',
      scan: '#b45309',
      sondeTrack: '#b45309',
      sondeHalo: '#b45309',
      losClear: '#22c55e',
      losBlocked: '#ef4444',
      losTargetFill: '#0f172a',
      losTargetStroke: '#ffffff',
      measure: '#7c3aed',
    },
    stationStatus: {
      active: '#22c55e',
      expired: '#f59e0b',
      confirmedDead: '#9ca3af',
      unknown: '#64748b',
    },
    linkStatus: {
      active: '#38bdf8',
      expired: '#f59e0b',
      confirmedDead: '#9ca3af',
      unknown: '#64748b',
    },
    networkSite: '#a855f7',
    hotspot: '#fb923c',
    osmOther: categorical.osmOther,
    broadband: '#7c3aed',
    btsMatch: {
      matched: '#22d3ee',
      ukeOnly: '#22c55e',
      opencellidOnly: '#a78bfa',
      ambiguous: '#f59e0b',
      unknown: '#94a3b8',
    },
    btsClusters: {
      fill: '#1d4ed8',
      text: '#ffffff',
    },
    btsHeatmap: {
      transparent: 'rgba(0,0,0,0)',
      low: '#f59e0b',
      medium: '#f97316',
      high: '#dc2626',
      max: '#7f1d1d',
    },
    lorawan: {
      online: '#22c55e',
      offline: '#94a3b8',
      unknown: '#3b82f6',
    },
    liveRepeaterStroke: {
      online: '#0f172a',
      offline: '#9ca3af',
    },
    liveRepeaterSource: {
      brandmeister: '#a78bfa',
      fmPoland: '#22d3ee',
      fallback: '#94a3b8',
    },
    liveSonde: '#fbbf24',
    webSdr: '#34d399',
    satellite: '#f59e0b',
    networkCity: '#0f766e',
    networkBoundary: '#6d28d9',
    networkFacility: '#b45309',
    networkIxp: '#be123c',
    fiberRoute: '#047857',
    submarineCable: '#4338ca',
    landingPoint: '#9f1239',
    externalLanding: '#c2410c',
    networkPerformanceDeclared: '#6d28d9',
    networkPerformanceMeasured: '#0369a1',
    networkCoverage: {
      ramp: ['#16a34a', '#15803d', '#166534'],
      missing: '#64748b',
      tech: {
        gigabit: '#15803d',
        ftth: '#0369a1',
        '5g': '#7e22ce',
        fwa: '#b45309',
      },
    },
    networkAsnPresence: '#0f766e',
    networkOutage: {
      critical: '#b91c1c',
      high: '#c2410c',
      medium: '#a16207',
      low: '#475569',
      unknown: '#64748b',
    },
    pathHighlight: {
      line: '#0e7490',
      approximate: '#be185d',
      endpoint: '#0f172a',
    },
    airport: categorical.airport,
    airportTypes: categorical.airportTypes,
    navaid: categorical.navaid,
    navaidTypes: categorical.navaidTypes,
    airspaceFill: categorical.airspaceFill,
    airspaceTypes: categorical.airspaceTypes,
    osmCategory: categorical.osmCategory,
    aprsPacket: categorical.aprsPacket,
    mesh: categorical.mesh,
    drap: categorical.drap,
    airQuality: categorical.airQuality,
    dabScope: categorical.dabScope,
    dvbScope: categorical.dvbScope,
    amateurStatus: categorical.amateurStatus,
    atlasStatus: categorical.atlasStatus,
    cellRadio: categorical.cellRadio,
    maidenheadGrid: {
      line: '#0f172a',
      label: '#0f172a',
      halo: '#ffffff',
    },
    maritime: categorical.maritime,
  }
}

function darkPalette(): MapPalette {
  const categorical = categoricalColors()

  return {
    theme: 'dark',
    background: '#0f172a',
    labelText: '#f8fafc',
    labelHalo: '#020617',
    markerStroke: '#f8fafc',
    overlay: {
      selected: '#22d3ee',
      scan: '#fde047',
      sondeTrack: '#fde047',
      sondeHalo: '#fde047',
      losClear: '#4ade80',
      losBlocked: '#f87171',
      losTargetFill: '#f8fafc',
      losTargetStroke: '#0f172a',
      measure: '#c4b5fd',
    },
    stationStatus: {
      active: '#4ade80',
      expired: '#fbbf24',
      confirmedDead: '#94a3b8',
      unknown: '#94a3b8',
    },
    linkStatus: {
      active: '#38bdf8',
      expired: '#fbbf24',
      confirmedDead: '#94a3b8',
      unknown: '#94a3b8',
    },
    networkSite: '#c084fc',
    hotspot: '#fdba74',
    osmOther: categorical.osmOther,
    broadband: '#a78bfa',
    btsMatch: {
      matched: '#67e8f9',
      ukeOnly: '#4ade80',
      opencellidOnly: '#c4b5fd',
      ambiguous: '#fcd34d',
      unknown: '#cbd5e1',
    },
    btsClusters: {
      fill: '#60a5fa',
      text: '#0f172a',
    },
    btsHeatmap: {
      transparent: 'rgba(0,0,0,0)',
      low: '#fde047',
      medium: '#fb923c',
      high: '#ef4444',
      max: '#f472b6',
    },
    lorawan: {
      online: '#4ade80',
      offline: '#94a3b8',
      unknown: '#60a5fa',
    },
    liveRepeaterStroke: {
      online: '#f8fafc',
      offline: '#cbd5e1',
    },
    liveRepeaterSource: {
      brandmeister: '#c4b5fd',
      fmPoland: '#67e8f9',
      fallback: '#cbd5e1',
    },
    liveSonde: '#fcd34d',
    webSdr: '#6ee7b7',
    satellite: '#fbbf24',
    networkCity: '#2dd4bf',
    networkBoundary: '#c4b5fd',
    networkFacility: '#fbbf24',
    networkIxp: '#fb7185',
    fiberRoute: '#34d399',
    submarineCable: '#a5b4fc',
    landingPoint: '#fda4af',
    externalLanding: '#fdba74',
    networkPerformanceDeclared: '#c4b5fd',
    networkPerformanceMeasured: '#7dd3fc',
    networkCoverage: {
      ramp: ['#4ade80', '#22c55e', '#16a34a'],
      missing: '#94a3b8',
      tech: {
        gigabit: '#4ade80',
        ftth: '#7dd3fc',
        '5g': '#c084fc',
        fwa: '#fbbf24',
      },
    },
    networkAsnPresence: '#5eead4',
    networkOutage: {
      critical: '#f87171',
      high: '#fb923c',
      medium: '#fbbf24',
      low: '#94a3b8',
      unknown: '#cbd5e1',
    },
    pathHighlight: {
      line: '#22d3ee',
      approximate: '#f472b6',
      endpoint: '#f8fafc',
    },
    airport: categorical.airport,
    airportTypes: categorical.airportTypes,
    navaid: categorical.navaid,
    navaidTypes: categorical.navaidTypes,
    airspaceFill: categorical.airspaceFill,
    airspaceTypes: categorical.airspaceTypes,
    osmCategory: categorical.osmCategory,
    aprsPacket: categorical.aprsPacket,
    mesh: categorical.mesh,
    drap: categorical.drap,
    airQuality: categorical.airQuality,
    dabScope: categorical.dabScope,
    dvbScope: categorical.dvbScope,
    amateurStatus: categorical.amateurStatus,
    atlasStatus: categorical.atlasStatus,
    cellRadio: categorical.cellRadio,
    maidenheadGrid: {
      line: '#f8fafc',
      label: '#f8fafc',
      halo: '#020617',
    },
    maritime: categorical.maritime,
  }
}

export const LIGHT_MAP_PALETTE: MapPalette = lightPalette()

export const DARK_MAP_PALETTE: MapPalette = darkPalette()

/** Resolve the map palette for the active UI theme. */
export function getMapPalette(theme: Theme): MapPalette {
  return theme === 'dark' ? DARK_MAP_PALETTE : LIGHT_MAP_PALETTE
}
