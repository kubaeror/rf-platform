import { ArrowLeft } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'

import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'

function PolicySection({
  id,
  title,
  children,
}: {
  id: string
  title: string
  children: ReactNode
}) {
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle as="h2" id={id} className="text-base">
          {title}
        </CardTitle>
      </CardHeader>
      <CardContent className="flex min-w-0 flex-col gap-3 text-sm">
        {children}
      </CardContent>
    </Card>
  )
}

/**
 * In-app summary of the data export policy (`docs/runbooks/data-export-policy.md`).
 * The runbook remains the source of truth; this page renders the rules users
 * need before downloading a dataset without relying on an unserved markdown
 * path.
 */
export function ExportPolicyPage() {
  return (
    <section
      data-testid="export-policy-page"
      aria-label="Polityka eksportu danych"
      className="flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Polityka eksportu danych"
        description="Zasady bezpiecznego eksportu danych z RF Platform. Dokument źródłowy: docs/runbooks/data-export-policy.md."
        actions={
          <Button asChild variant="outline" size="sm">
            <Link to="/export">
              <ArrowLeft aria-hidden="true" />
              Wróć do zrzutu danych
            </Link>
          </Button>
        }
      />

      <div className="grid min-w-0 gap-4 lg:grid-cols-2">
        <PolicySection id="policy-scope" title="Zakres i limity">
          <p data-testid="policy-scope">
            Eksport jest dostępny wyłącznie po uwierzytelnieniu, tylko do
            odczytu, dla zamkniętej allowlisty zasobów z manifestu
            <code className="mx-1 font-mono text-xs break-all">
              GET /api/v1/export/manifest
            </code>
            . Zasoby obejmują stacje UKE, dane live (przemienniki, sondy, APRS,
            mesh, WebSDR), rejestry otwarte UKE, DAB+/DVB-T, jakość powietrza
            GIOŚ, sieci amatorskie, dane morskie SIPAM, sondy RIPE Atlas,
            satelity oraz agregaty pokrycia.
          </p>
          <p data-testid="policy-limits">
            Twardy limit wynosi 5000 wierszy, domyślnie 1000. Plik pobiera
            <code className="mx-1 font-mono text-xs break-all">
              GET /api/v1/export/dataset
            </code>
            z parametrem <code className="font-mono text-xs">limit</code> w
            zakresie 1–5000. Wynik może być przycięty — zawęź filtry, jeśli
            wynik jest większy. Odpowiedzi mają{' '}
            <code className="font-mono text-xs">Cache-Control: no-store</code>{' '}
            i <code className="font-mono text-xs">X-Content-Type-Options: nosniff</code>.
          </p>
          <p>
            Formaty <code className="font-mono text-xs">json</code> i{' '}
            <code className="font-mono text-xs">csv</code> są dostępne dla
            wszystkich zasobów; <code className="font-mono text-xs">geojson</code>,{' '}
            <code className="font-mono text-xs">kml</code> i{' '}
            <code className="font-mono text-xs">gpx</code> tylko dla zasobów z
            geometrią punktową. <code className="font-mono text-xs">satellites</code>{' '}
            i <code className="font-mono text-xs">analytics/coverage</code> mają
            wyłącznie <code className="font-mono text-xs">json</code> i{' '}
            <code className="font-mono text-xs">csv</code>.
          </p>
        </PolicySection>

        <PolicySection id="policy-gates" title="Bramki źródeł i pokrycie">
          <p data-testid="policy-gates">
            Każdy zasób respektuje bramki źródeł (enabled + licencja
            zatwierdzona). Źródło wyłączone, oczekujące lub odrzucone zwraca
            puste dane (HTTP 200) z metadanymi{' '}
            <code className="font-mono text-xs">gated: true</code> w JSON;
            wiersze z zamkniętych źródeł nie trafiają do plików. Wyjątkiem jest{' '}
            <strong data-testid="policy-coverage-gate">
              analytics/coverage
            </strong>
            : to pochodny agregat aktywnych stacji UKE, który pozostaje
            niebramkowany i odzwierciedla semantykę endpointu{' '}
            <code className="font-mono text-xs">GET /api/v1/analytics/coverage</code>{' '}
            (opcjonalne filtry <code className="font-mono text-xs">band</code>,{' '}
            <code className="font-mono text-xs">region</code>,{' '}
            <code className="font-mono text-xs">operator</code>,{' '}
            <code className="font-mono text-xs">source</code>). Jego wiersze są
            płaskie i mają jawną kolumnę{' '}
            <code className="font-mono text-xs">section</code>.
          </p>
          <p>
            <code className="font-mono text-xs">as_of</code> (migawka
            historyczna) obsługują wyłącznie{' '}
            <code className="font-mono text-xs">stations</code>; zasoby
            bieżące odrzucają go z HTTP 400. Nieznany zasób zwraca HTTP 400 z
            kodem <code className="font-mono text-xs">unknown_export_resource</code>.
          </p>
        </PolicySection>

        <PolicySection id="policy-bts" title="BTS — eksport wstrzymany (BTS-D08)">
          <p data-testid="policy-bts-d08">
            Dane BTS (UKE i OpenCelliD, licencja CC BY-SA 4.0 z klauzulą
            ShareAlike oraz zasadą izolacji surowych źródeł) są objęte
            wstrzymaniem eksportu plikowego do czasu prawnej decyzji{' '}
            <strong>BTS-D08</strong>. Zasób{' '}
            <code className="font-mono text-xs">bts</code> jest widoczny w
            manifeście jako niedostępny (<code className="font-mono text-xs">available=false</code>,{' '}
            puste formaty), a żądanie pobrania zwraca HTTP 409 z kodem{' '}
            <code className="font-mono text-xs">export_unavailable</code>. Nie
            istnieje endpoint ani przycisk eksportu BTS. Do decyzji BTS-D08
            raport BTS pozostaje widokiem wewnętrznym z pełną atrybucją UKE CC
            BY 4.0 i OpenCelliD CC BY-SA 4.0, bez pobierania pliku.
          </p>
        </PolicySection>

        <PolicySection id="policy-pzk" title="PZK, AllStarLink i RIPE Atlas">
          <p data-testid="policy-pzk">
            <strong>PZK</strong> jest dostępny wyłącznie w ramach wyjątku
            prywatnego, niekomercyjnego i wewnętrznego: eksport przez
            uwierzytelniony endpoint{' '}
            <code className="font-mono text-xs">open-data/amateur</code> nie
            jest eksportem publicznym ani nie służy monetyzacji; wiersze PZK są
            uwzględniane tylko wtedy, gdy bramka źródła PZK jest zatwierdzona,
            z poszanowaniem opt-outów. Publiczne udostępnianie lub użycie
            komercyjne wymaga wyłączenia PZK. AllStarLink ma licencję CC BY-SA
            4.0 i wymaga zachowania atrybucji oraz ShareAlike; RIPE Atlas jest
            przeznaczony do badań i użycia niekomercyjnego (użycie komercyjne
            wymaga zgody RIPE NCC). Dane morskie SIPAM są CC BY 3.0 PL i nie
            zawierają tekstów CC BY-NC-SA.
          </p>
        </PolicySection>

        <PolicySection id="policy-rodo" title="RODO, licencje i brak raw">
          <p data-testid="policy-rodo">
            Zrzut zawiera wyłącznie bezpieczne pola z jawnych allowlist —
            <strong> bez raw i danych osobowych</strong>. Nigdy nie są
            eksportowane: <code className="font-mono text-xs">raw</code>, pliki
            i adresy źródeł, komentarze/pogoda/telemetria APRS, opisy i strony
            przemienników, dane kontaktowe, e-maile, telefony ani inne dane
            osobowe. CSV używa jawnego nagłówka i cytowania RFC 4180; GeoJSON
            zawiera bezpieczne właściwości, a KML/GPX są poprawnie escapowane
            XML. Kolumny licencji i atrybucji są dołączane, jeśli nie
            występują już w wierszach.
          </p>
          <p>
            Pobierający musi zachować licencję i pełną atrybucję źródeł (np.
            UKE CC BY 4.0, GIOŚ, BrandMeister/FM Poland, SondeHub, RIPE Atlas,
            PZK/AllStarLink) widoczną w interfejsie i w danych. Nie wolno
            usuwać atrybucji ani zmieniać licencji przy dalszym
            rozpowszechnianiu.
          </p>
        </PolicySection>
      </div>
    </section>
  )
}
