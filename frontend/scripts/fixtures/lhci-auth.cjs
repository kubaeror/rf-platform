/**
 * LHCI puppeteerScript: seed or clear the fixture session cookie for each URL.
 *
 * `/login` is audited anonymously (no cookie) so the login screen renders.
 * `/map`, `/bts`, `/network`, and `/admin/network` receive the admin fixture
 * cookie so protected routes render without a live Rust API.
 */
const FIXTURE_AUTH_COOKIE = 'rf_fixture_auth'

module.exports = async (browser, context) => {
  const url = new URL(context.url)
  const existing = (await browser.cookies()).filter(
    (cookie) => cookie.name === FIXTURE_AUTH_COOKIE,
  )

  if (existing.length > 0) {
    await browser.deleteCookie(...existing)
  }

  if (url.pathname !== '/login') {
    await browser.setCookie({
      name: FIXTURE_AUTH_COOKIE,
      value: 'admin',
      url: url.origin,
    })
  }
}
