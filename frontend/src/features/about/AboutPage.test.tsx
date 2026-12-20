import {
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useLocation } from 'react-router-dom'
import { beforeAll, describe, expect, it } from 'vitest'

import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import { formatDateTime } from '@/lib/format'
import type { DataSourceInfo, DataSourcesResponse } from '@/types/api'

import { AboutPage } from './AboutPage'

const FIXTURE_NOW = '2026-12-14T12:00:00Z'

const OPENCELLID_ATTRIBUTION =
  'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.'

function makeSources(): DataSourcesResponse {
  return {
    generated_at: FIXTURE_NOW,
    sources: [
      {
        key: 'RRL',
        name: 'RRL registry',
        category: 'UKE_PL',
        license: 'CC BY 4.0',
        attribution: 'Źródło danych: Urząd Komunikacji Elektronicznej (UKE)',
        terms_url: 'https://dane.gov.pl/pl/dataset/1070',
        enabled: true,
        license_status: 'approved',
        consent_required: false,
        data_freshness: 'DAILY',
        last_success_at: '2026-12-14T06:00:00Z',
      },
      {
        key: 'PEERINGDB',
        name: 'PeeringDB infrastructure',
        category: 'NETWORK_INFRA',
        license: 'PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)',
        attribution: 'PeeringDB',
        terms_url: 'https://www.peeringdb.com/aup',
        enabled: false,
        license_status: 'pending',
        consent_required: true,
        data_freshness: 'DAILY',
        last_success_at: null,
      },
      {
        key: 'DVREF',
        name: 'DVRef YSF reflectors',
        category: 'EXTERNAL_STATIC',
        license: 'CC BY 4.0',
        attribution: 'Reflector data provided by DVRef',
        terms_url: 'javascript:alert(1)',
        enabled: false,
        license_status: 'approved',
        consent_required: false,
        data_freshness: 'MANUAL',
        last_success_at: null,
      },
      {
        key: 'OPENCELLID',
        name: 'OpenCelliD',
        category: 'CELLULAR',
        license: 'CC BY-SA 4.0',
        attribution: OPENCELLID_ATTRIBUTION,
        terms_url: 'https://opencellid.org',
        enabled: true,
        license_status: 'approved',
        consent_required: false,
        data_freshness: 'DAILY',
        last_success_at: FIXTURE_NOW,
      },
    ],
  }
}

function sourcesHandler(response: DataSourcesResponse = makeSources()) {
  return http.get('/api/v1/data-sources', () => HttpResponse.json(response))
}

function LocationProbe() {
  const location = useLocation()

  return (
    <output data-testid="about-location">
      {location.pathname}
      {location.search}
    </output>
  )
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

function renderAbout(route = '/about') {
  return renderWithProviders(
    <>
      <AboutPage />
      <LocationProbe />
    </>,
    { route },
  )
}

describe('AboutPage', () => {
  it('renders the overview with privacy, architecture, and shortcuts', async () => {
    renderAbout()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'O platformie' }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()

    expect(
      screen.getByRole('heading', { level: 2, name: 'O platformie' }),
    ).toBeInTheDocument()

    const tabs = screen.getAllByRole('tab')
    expect(tabs.map((tab) => tab.textContent)).toEqual([
      'O platformie',
      'Źródła i licencje',
      'Metodologia',
      'RODO i prywatność',
    ])
    expect(screen.getByRole('tab', { name: 'O platformie' })).toHaveAttribute(
      'aria-selected',
      'true',
    )

    expect(
      screen.getByText(/brak publicznej rejestracji/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/brak analityki zewnętrznej/i),
    ).toBeInTheDocument()
    expect(screen.getByText(/PostgreSQL \+ PostGIS/i)).toBeInTheDocument()

    expect(screen.getByRole('link', { name: 'Mapa' })).toHaveAttribute(
      'href',
      '/map',
    )
    expect(
      screen.getByRole('link', { name: 'BTS — stacje bazowe' }),
    ).toHaveAttribute('href', '/bts')
    expect(screen.getByRole('link', { name: 'Narzędzia RF' })).toHaveAttribute(
      'href',
      '/tools',
    )

    expect(screen.getByTestId('about-location')).toHaveTextContent('/about')
  })

  it('opens the help glossary and links to the changelog from the footer', async () => {
    const user = userEvent.setup()
    renderAbout()

    const changelog = await screen.findByRole('link', { name: 'Co nowego' })
    expect(changelog).toHaveAttribute('href', '/changelog')

    const helpButton = screen.getByRole('button', {
      name: 'Pomoc i słowniczek',
    })
    await user.click(helpButton)

    const dialog = await screen.findByRole('dialog', {
      name: 'Pomoc i skróty',
    })
    expect(
      within(dialog).getByRole('tab', { name: 'Słowniczek' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(
      within(dialog).getByRole('searchbox', { name: 'Szukaj w słowniczku' }),
    ).toBeInTheDocument()
    expect(within(dialog).getByText('ERP / EIRP')).toBeInTheDocument()

    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(helpButton).toHaveFocus()
    })
  })

  it('deep-links to the sources tab and shows grouped licences, statuses, attribution, and safe terms links', async () => {
    server.use(sourcesHandler())

    renderAbout('/about?sekcja=zrodla')

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Źródła i licencje' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('tab', { name: 'Źródła i licencje' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByTestId('about-location')).toHaveTextContent(
      '/about?sekcja=zrodla',
    )

    expect(await screen.findByText('Rejestry UKE')).toBeInTheDocument()
    expect(screen.getByText('Dane zewnętrzne')).toBeInTheDocument()
    expect(screen.getByText('Sieci komórkowe')).toBeInTheDocument()
    expect(screen.getByText('Infrastruktura sieciowa')).toBeInTheDocument()

    const rrl = screen.getByTestId('about-source-RRL')
    expect(within(rrl).getByText('RRL registry')).toBeInTheDocument()
    const keyCode = within(rrl).getByText('RRL')
    expect(keyCode.tagName).toBe('CODE')
    expect(within(rrl).getByText('CC BY 4.0')).toBeInTheDocument()
    expect(
      within(rrl).getByText(
        'Źródło danych: Urząd Komunikacji Elektronicznej (UKE)',
      ),
    ).toBeInTheDocument()
    expect(within(rrl).getByText('Aktywne')).toBeInTheDocument()
    expect(within(rrl).getByText('Dzienna')).toBeInTheDocument()
    expect(
      within(rrl).getByText(formatDateTime('2026-12-14T06:00:00Z')),
    ).toBeInTheDocument()
    const rrlTerms = within(rrl).getByRole('link', {
      name: 'Regulamin źródła: RRL registry',
    })
    expect(rrlTerms).toHaveAttribute(
      'href',
      'https://dane.gov.pl/pl/dataset/1070',
    )
    expect(rrlTerms).toHaveAttribute('target', '_blank')
    expect(rrlTerms).toHaveAttribute('rel', 'noopener noreferrer')

    const peeringdb = screen.getByTestId('about-source-PEERINGDB')
    expect(
      within(peeringdb).queryByText('Aktywne'),
    ).not.toBeInTheDocument()
    expect(
      within(peeringdb).getByText('Oczekuje na zgodę'),
    ).toBeInTheDocument()
    expect(
      within(peeringdb).getByRole('link', {
        name: 'Regulamin źródła: PeeringDB infrastructure',
      }),
    ).toHaveAttribute('href', 'https://www.peeringdb.com/aup')

    const dvref = screen.getByTestId('about-source-DVREF')
    expect(within(dvref).getByText('Wyłączone')).toBeInTheDocument()
    expect(
      within(dvref).queryByRole('link', {
        name: 'Regulamin źródła: DVRef YSF reflectors',
      }),
    ).not.toBeInTheDocument()
    expect(dvref.querySelector('a[href^="javascript:"]')).toBeNull()

    const opencellid = screen.getByTestId('about-source-OPENCELLID')
    expect(within(opencellid).getByText('Aktywne')).toBeInTheDocument()
    expect(
      within(opencellid).getByText(OPENCELLID_ATTRIBUTION),
    ).toBeInTheDocument()
    expect(
      within(opencellid).getByText(formatDateTime(FIXTURE_NOW)),
    ).toBeInTheDocument()

    const notices = screen.getAllByText(
      'Dane referencyjne — nie do nawigacji',
    )
    expect(notices).toHaveLength(2)
    expect(
      screen.getByText(/Aneks atrybucji: dane morskie i lotnicze/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Aneks atrybucji: warstwa sieciowa (Wave 6)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/GeoNames · CC BY 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/GHSL Urban Centre Database R2024A.*CC BY 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/OpenStreetMap contributors.*ODbL/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/© EuroGeographics for the administrative boundaries.*Eurostat\/GISCO.*niekomercyjne/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/PeeringDB.*Acceptable Use Policy.*badawcze.*niekomercyjne.*bez bulk pass-on/i),
    ).toBeInTheDocument()
    expect(
      screen.getAllByText(/Wikidata.*CC0 1\.0/i).length,
    ).toBeGreaterThanOrEqual(1)
    expect(
      screen.getByText(/Deklarowana pojemność portów IXP \(PeeringDB \/ PCH IXP Directory, samodzielnie zgłaszana\).*nie jest zmierzonym ruchem/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Aneks atrybucji: warstwa łączności i backbone (Wave 7)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/RouteViews · CC BY 4\.0.*University of Oregon/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Cloudflare Radar · CC BY-NC 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/OONI · CC BY-NC-SA 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/PCH IXP Directory · CC BY-NC-SA 3\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/HELCOM HOLAS 3 · CC-BY/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/ARCEP · Licence Ouverte/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Ofcom Connected Nations · OGL v3\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/RTR Breitbandatlas · CC BY 3\.0 AT/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/ANACOM GEO\.ANACOM · CC BY 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/WRI Aqueduct 4\.0 · CC BY 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/WRI Global Power Plant Database v1\.3\.0 \(2021\) · CC BY 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Global Solar Atlas 2\.0 \/ Global Wind Atlas 4\.0 · CC BY 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/World Bank Open Data \/ ITU · CC BY 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/M-Lab NDT · CC0 1\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Ookla Open Data · CC BY-NC-SA 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/EMODnet Human Activities · CC BY 4\.0/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/OPENCELLID · CC BY-SA 4\.0.*nie regulator\/5G/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Przywrócone źródła badawcze.*IT AGCOM CC BY 4\.0.*bez danych, workerów i importów/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: /listę linków zewnętrznych/i }),
    ).toHaveAttribute('href', '/open-data/external')
  })

  it('switches tabs and writes the section to the URL query', async () => {
    server.use(sourcesHandler())
    const user = userEvent.setup()

    renderAbout()

    await user.click(screen.getByRole('tab', { name: 'Metodologia' }))

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Metodologia' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByTestId('about-location')).toHaveTextContent(
        '/about?sekcja=metodologia',
      )
    })
    expect(screen.getByText(/as_of/)).toBeInTheDocument()
    expect(screen.getByText(/SGP4/)).toBeInTheDocument()
    expect(screen.getByText(/6 dB/)).toBeInTheDocument()
    expect(screen.getByText(/bez modelu terenu/i)).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Logiczna topologia BGP ≠ fizyczna trasa',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/nie fizyczny przebieg kabla ani pojemność łącza/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Awarie i jakość — próbka i zagregowane anomalie',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/brak zdarzenia nie oznacza braku awarii.*ANOMALY_INDEX.*bez surowych pomiarów/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Cztery rozdzielone pojęcia przepustowości',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/nie mieszamy ich, nie sumujemy ani nie uzupełniamy brakujących/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Geometria przybliżona, luki i brak fabrykowania',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Trasa przybliżona — połączenie miasto–miasto, nie dokładny przebieg kabla/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Wrażliwość infrastruktury krytycznej i kuracya',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/SUPPRESS ukrywają obiekt.*APPROXIMATE.*MERGE.*DISMISS_CONFLICT/i),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'RODO i prywatność' }))

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'RODO i prywatność',
      }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByTestId('about-location')).toHaveTextContent(
        '/about?sekcja=rodo',
      )
    })
    expect(screen.getByText(/minimalizacj/i)).toBeInTheDocument()
    expect(screen.getByText(/nazwisk.*adresów/i)).toBeInTheDocument()
    expect(screen.getByText(/opt-out/i)).toBeInTheDocument()
    expect(screen.getByText(/surowych zgłoszeń/i)).toBeInTheDocument()
    expect(screen.getByText(/rf_session/)).toBeInTheDocument()
    expect(screen.getByText(/rf_csrf/)).toBeInTheDocument()
    expect(screen.getByText(/brak analityki zewnętrznej/i)).toBeInTheDocument()
    expect(
      screen.getByText(/lokalny cache danych referencyjnych/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/nie zawiera danych osobowych.*wylogowaniu.*Dane lokalne/i),
    ).toBeInTheDocument()
    expect(screen.getByText(/eksport cache/i)).toBeInTheDocument()
    expect(
      screen.getByText(/rf-cache-YYYYMMDD\.json/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Mapa offline niedostępna',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/kafelki mapy nie są zapisywane offline/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/unikalnego User-Agent aplikacji.*przeglądarka nie pozwala ustawić/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Log zapytań API' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/przechowuje wyłącznie metadane operacyjne/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/metodę, endpoint, zredagowane query/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/status, czas odpowiedzi.*użytkownika.*adres IP.*User-Agent/i),
    ).toBeInTheDocument()
    expect(screen.getByText(/\[redacted\]/)).toBeInTheDocument()
    expect(
      screen.getByText(/nie zapisujemy ciał.*ciasteczek.*haseł.*sekretów/i),
    ).toBeInTheDocument()
    expect(screen.getByText(/30 dni/i)).toBeInTheDocument()
    expect(screen.getByText(/wyłącznie administratorzy/i)).toBeInTheDocument()
    expect(screen.getByText(/eksport.*panel \/admin\/request-log/i)).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Dane sieciowe (Warstwa sieciowa Europy — Wave 6)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/wyłącznie z publicznych danych biznesowych i obiektowych/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Nie przechowujemy ani nie udostępniamy.*e-maili.*telefonów.*osób kontaktowych.*notatek.*adresów.*adresów IP.*surowych payloadów/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/źródła wyłączone lub oczekujące na zgodę nigdy nie są wyświetlane/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Deklarowana pojemność portów IXP.*PeeringDB.*samodzielnie zgłaszana.*nie jest zmierzonym ruchem ani pojemnością tras backbone/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/GeoNames \(CC BY 4\.0\).*GHSL UCDB \(CC BY 4\.0\).*OpenStreetMap \(ODbL\).*EuroGeographics for the administrative boundaries.*PeeringDB.*AUP.*Wikidata \(CC0\)/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Dane łączności, routingu, pokrycia i energii (Wave 7)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Nie przechowujemy ani nie zwracamy.*adresów IP.*peer_ip\/next_hop.*UUID.*surowych pomiarów.*postcode.*komórek rastra.*raw/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/allowlistowane publiczne linki źródłowe, warunków i atrybucji.*source_url.*safeExternalUrl.*bez linków zawierających poświadczenia ani wewnętrznych URL-i/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/opublikowane publiczne współrzędne z flagami location_precision\/przybliżenia.*APPROXIMATE.*SUPPRESSED/i),
    ).toBeInTheDocument()
    expect(
      screen.queryByText(/Nie przechowujemy ani nie zwracamy.*współrzędnych/i),
    ).not.toBeInTheDocument()
    expect(
      screen.getByText(/przywrócone źródła badawcze pozostają jako seedy disabled\/pending.*bez danych, workerów i importów.*nie scrapingujemy/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/OPENCELLID pozostaje istniejącym approved\+enabled.*CC BY-SA 4\.0.*nie regulator\/5G/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Budżet frontendu podniesiony 2026-12-18',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/entry JS ≤ 220 KB.*map chunk \+ worker ≤ 700 KB.*CSS ≤ 90 KB.*fonts ≤ 60 KB.*total JS \+ worker ≤ 1600 KB/i),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/wcześniej 180\/500\/60\/60\/1100 KB.*MapLibre pozostaje tylko w lazy/i),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Preferencje konta' }),
    ).toBeInTheDocument()
    expect(screen.getByText(/user_preferences/i)).toBeInTheDocument()
    expect(screen.getByText(/rf-settings-YYYYMMDD\.json/i)).toBeInTheDocument()
    expect(
      screen.getByText(/bez identyfikatorów konta.*haseł.*tokenów/i),
    ).toBeInTheDocument()
  })

  it('falls back to the default tab for an unknown section value', async () => {
    renderAbout('/about?sekcja=nieznana')

    expect(
      await screen.findByRole('heading', { level: 2, name: 'O platformie' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'O platformie' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
  })

  it('shows a loading state while the sources request is pending', async () => {
    server.use(
      http.get('/api/v1/data-sources', () => new Promise<never>(() => {})),
    )

    renderAbout('/about?sekcja=zrodla')

    const panel = await screen.findByTestId('about-sources-panel')
    expect(
      within(panel).getByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
  })

  it('shows an error with retry and recovers when the request succeeds', async () => {
    let calls = 0

    server.use(
      http.get('/api/v1/data-sources', () => {
        calls += 1

        if (calls === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'teapot',
                message: 'raw sources failure',
              },
            },
            { status: 418 },
          )
        }

        return HttpResponse.json(makeSources())
      }),
    )

    const user = userEvent.setup()
    renderAbout('/about?sekcja=zrodla')

    const panel = await screen.findByTestId('about-sources-panel')
    expect(
      await within(panel).findByText(
        'Nie udało się pobrać listy źródeł danych.',
      ),
    ).toBeInTheDocument()
    expect(within(panel).queryByText('raw sources failure')).toBeNull()

    await user.click(
      within(panel).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(
      await screen.findByTestId('about-source-RRL'),
    ).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('shows an empty state when the catalog contains no sources', async () => {
    server.use(
      sourcesHandler({ generated_at: FIXTURE_NOW, sources: [] }),
    )

    renderAbout('/about?sekcja=zrodla')

    const panel = await screen.findByTestId('about-sources-panel')
    expect(
      await within(panel).findByText('Brak źródeł danych'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('about-source-RRL')).not.toBeInTheDocument()
  })

  it('keeps the source rows typed for an empty attribution or missing freshness', async () => {
    const sourceWithoutProvenance: DataSourceInfo = {
      key: 'UNKNOWN_SOURCE',
      name: 'Źródło bez atrybucji',
      category: 'EXTERNAL_STATIC',
      license: null,
      attribution: null,
      terms_url: null,
      enabled: false,
      license_status: 'rejected',
      data_freshness: 'UNKNOWN',
      last_success_at: null,
    }

    server.use(
      sourcesHandler({
        generated_at: FIXTURE_NOW,
        sources: [sourceWithoutProvenance],
      }),
    )

    renderAbout('/about?sekcja=zrodla')

    const row = await screen.findByTestId('about-source-UNKNOWN_SOURCE')
    expect(within(row).getByText('Wyłączone')).toBeInTheDocument()
    expect(within(row).getByText('Nieznana')).toBeInTheDocument()
    expect(within(row).getAllByText('—').length).toBeGreaterThanOrEqual(3)
  })
})
