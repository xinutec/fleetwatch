import { test, type Page } from '@playwright/test';
import {
  expectBackGoesUp,
  expectCleanLayout,
  expectNoHorizontalOverflow,
  expectRecoversFromMissingBundle,
  expectUpInTheBar,
  expectViewportIsPhone,
} from '@xinutec/ui-harness';
import { routesFrom, screens } from '@xinutec/ui-harness/routes';

import type { History, HistoryPoint, OverviewEntry, Problems, ReportDetail } from '../src/app/models';

/**
 * Phone-width layout checks for fleetwatch (Pixel 7, 412px). Every screen: no text
 * collisions, nothing spilling past the viewport. The overview screen is the
 * one that shipped a 24px-too-wide page (missing box-sizing reset); this locks
 * that fixed.
 *
 * fleetwatch fetches via httpResource; the backend is mocked with busy fixtures so
 * tiles, pills and the problems list all render at their fullest.
 */

const now = new Date('2026-07-03T20:00:00Z');
const ago = (s: number): string => new Date(now.getTime() - s * 1000).toISOString();
const inHours = (h: number): string => new Date(now.getTime() + h * 3600 * 1000).toISOString();

const OVERVIEW = [
  {
    source: 'mac-mini', collector: 'doc-checks', report_id: 'r1', collected_at: ago(780),
    age_s: 780, interval_s: 3600, freshness: 'fresh',
    worst: 'pass', pass: 82, warn: 0, fail: 0, skip: 0, muted: 0, total: 82,
  },
  {
    source: 'mac-mini', collector: 'fleet-health', report_id: 'r2', collected_at: ago(660),
    age_s: 660, interval_s: 3600, freshness: 'fresh',
    worst: 'warn', pass: 85, warn: 7, fail: 0, skip: 0, muted: 0, total: 92,
  },
  {
    source: 'mac-mini', collector: 'dependabot-and-container-image-freshness', report_id: 'r3',
    collected_at: ago(90000), age_s: 90000, interval_s: 86400, freshness: 'overdue',
    worst: 'fail', pass: 3, warn: 1, fail: 2, skip: 4, muted: 0, total: 10,
  },
] satisfies OverviewEntry[];

const PROBLEMS = {
  checks: [
    {
      source: 'mac-mini', collector: 'fleet-health', report_id: 'r2', section: 'disk',
      label: 'root filesystem usage above threshold', subject: '/dev/disk1s1',
      verdict: 'warn', observed: '86%', expected: '< 80%', ref: null, detail: null, collected_at: ago(660),
      first_seen: new Date(Date.now() - 9 * 86400_000).toISOString(), confirmed: true,
    },
    {
      source: 'mac-mini', collector: 'dependabot-and-container-image-freshness', report_id: 'r3',
      section: 'images', label: 'container image is behind the upstream tag',
      subject: 'xinutec/fleetwatch', verdict: 'fail', observed: 'sha 9dc8fec', expected: 'sha f335fb2',
      ref: null, detail: null, collected_at: ago(90000),
      first_seen: null, confirmed: true,
    },
  ],
  // A first report, so the harness renders that section at phone width too.
  // Hostile content (see the REPORT note): a long unbreakable path in observed.
  // Synthetic path — no real home dir / username.
  pending: [
    {
      source: 'mac-mini', collector: 'code-health', report_id: 'r4',
      section: 'lint', label: 'example-repo', subject: null, verdict: 'fail',
      observed:
        '/build/example/frontend/src/app/features/controllers/controller-list.component.scss:42',
      expected: null, ref: null, detail: null, collected_at: ago(660),
      first_seen: ago(660), confirmed: false,
    },
  ],
  muted: [
    {
      source: 'amun', collector: 'vpn-nodes', report_id: 'r5', section: 'wireguard',
      label: 'bes', subject: null, verdict: 'fail',
      observed: 'stale: last handshake 1d16h ago', ref: null, detail: null, collected_at: ago(300),
      mute_id: '01J0MUTE0000000000000BES0', reason: 'Pi powered off — enough thermometer data from other devices',
      expires_at: inHours(20),
    },
  ],
  stale: [OVERVIEW[2]],
  // One mute inside the notice window, so the harness renders the section at
  // phone width rather than only ever seeing it empty.
  lapsing: [
    {
      id: '01JZE2E0000000000000000001', source: 'mac-mini', collector: 'fleet-health',
      label: 'root filesystem usage above threshold',
      reason: 'clearing caches this week', created_by: 'user',
      created_at: ago(86400), expires_at: ago(-3600),
    },
  ],
  // A retired producer reporting again, so the harness renders that section at
  // phone width too. The long collector name is deliberate: this row carries a
  // pill AND a button beside the title, so it is the narrowest thing on the page.
  returned: [
    {
      source: 'amun', collector: 'dependabot-and-container-image-freshness',
      report_id: 'r9', collected_at: ago(60), age_s: 60, interval_s: 3600,
      freshness: 'fresh', worst: 'pass', pass: 5, warn: 0, fail: 0, skip: 0, muted: 0, total: 5,
    },
  ],
} satisfies Problems;

// A realistic trend: enough points for a line, mixed verdicts for the strip,
// and a null-value run (the chart must skip it, the timeline must not).
const HISTORY = {
  source: 'mac-mini', collector: 'fleet-health', section: 'disk',
  label: 'root filesystem usage above threshold', unit: '%',
  points: [
    ...Array.from({ length: 10 }, (_, i): HistoryPoint => ({
      collected_at: ago((12 - i) * 21600),
      verdict: i === 7 ? 'warn' : 'pass',
      value: 43 + i * 4,
    })),
    { collected_at: ago(2 * 21600), verdict: 'skip', value: null },
    { collected_at: ago(21600), verdict: 'fail', value: 86 },
  ],
} satisfies History;

const REPORT = {
  id: 'r2', source: 'mac-mini', collector: 'fleet-health', schema: 1,
  collected_at: ago(660), received_at: ago(659), duration_ms: 4210, interval_s: 3600, ok: false,
  checks: [
    {
      section: 'disk', label: 'root filesystem usage above threshold', subject: '/dev/disk1s1',
      verdict: 'warn', observed: '86%', expected: '< 80%', value: 86, unit: '%',
      ref: null, detail: 'clean the nix store or the Backup volume',
    },
    {
      section: 'memory', label: 'swap in use', subject: null, verdict: 'pass',
      observed: '0 MB', expected: '0 MB', value: 0, unit: 'MB', ref: null, detail: null,
    },
    // Hostile content: long UNBREAKABLE tokens (a deep file path, a store hash)
    // with no spaces — the exact SHAPE that overflowed the phone in production.
    // Normal word-wrap can't break these, so without an overflow-wrap rule they
    // spill past the viewport. Keep this so the overflow assertion exercises the
    // worst case, not just tidy data. Paths are DELIBERATELY SYNTHETIC — never
    // put a real home dir / username / machine path in a committed fixture.
    {
      section: 'lint', label: 'example-repo',
      subject: '/build/example/frontend/src/app/features/controllers/controller-list.component.scss',
      verdict: 'fail',
      observed:
        "error (ignored): SQLite database '/build/cache/eval-cache/00000000aaaaaaaabbbbbbbbccccccccdddddddd11112222333344445555.sqlite' is busy",
      expected: null, value: 5, unit: 'violations', ref: null,
      detail:
        '/build/example/frontend/src/app/features/controllers/controller-list.component.scss:42 DL-SCSS-ADHOC-FONT-SIZE',
    },
  ],
} satisfies ReportDetail;

async function mockApi(page: Page): Promise<void> {
  await page.route('**/api/overview', (r) => r.fulfill({ json: OVERVIEW }));
  await page.route('**/api/problems', (r) => r.fulfill({ json: PROBLEMS }));
  await page.route('**/api/reports/*', (r) => r.fulfill({ json: REPORT }));
  await page.route('**/api/history*', (r) =>
    r.fulfill({ json: HISTORY }),
  );
}

/** Every screen in the route table (`routes.json`), not only those a test opens. */
for (const { route, url } of screens(
  routesFrom('e2e/routes.json'),
  { id: 'r2' },
)) {
  test(`back from ${route} as the first screen goes up`, async ({ page }) => {
    await mockApi(page);
    await expectBackGoesUp(page, url);
  });
  test(`${route} lays out cleanly @ phone width`, async ({ page }, testInfo) => {
    await mockApi(page);
    await page.goto(url);
    await page.waitForLoadState('networkidle');
    await expectCleanLayout(page, testInfo);
  });
}

test('the suite really runs at phone geometry', async ({ page }) => {
  await mockApi(page);
  await page.goto('/');
  await expectViewportIsPhone(page);
});

// A service worker can serve an index naming a bundle a later deploy removed, and
// the app's own update handling is inside that bundle (#1819). The recovery is
// inline in `src/index.html`; this is the check that it is there and works.
test('a bundle a deploy removed reloads into the app, not a blank screen', async ({ page }) => {
  await mockApi(page);
  await expectRecoversFromMissingBundle(page, '/', 'text=fleet-health');
});

test('overview — tiles + pills: lays out cleanly @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto('/');
  await page.getByText('doc-checks').waitFor();
  await page.getByText('fleet-health').waitFor();
  await expectCleanLayout(page, testInfo);
});

test('problems — checks + stale list: lays out cleanly @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto('/problems');
  await page.getByText('root filesystem usage', { exact: false }).first().waitFor();
  // Scope to the scrolling content: with the mute actions + a muted section this
  // page is taller than the phone screen, so its lower rows sit UNDER the opaque
  // fixed bottom nav at scroll 0. That is normal (you scroll to reach them), but a
  // whole-body scan reads nav-label-over-content as a collision — the occlusion
  // false positive the harness documents for overlays. `main` excludes the nav
  // while still catching any real overlap within the content.
  await expectCleanLayout(page, testInfo, { root: 'main' });
  await expectNoHorizontalOverflow(page, testInfo);
});

test('problems — open mute form: lays out cleanly @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto('/problems');
  await page.getByRole('button', { name: 'Mute this check' }).first().click();
  await page.getByText('Why is this expected?').waitFor();
  await expectCleanLayout(page, testInfo, { root: 'main' });
  await expectNoHorizontalOverflow(page, testInfo);
});

test('problems — open retire form: lays out cleanly @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto('/problems');
  await page.getByRole('button', { name: 'Retire this producer' }).first().click();
  await page.getByText('Why is this producer finished?').waitFor();
  await expectCleanLayout(page, testInfo, { root: 'main' });
  await expectNoHorizontalOverflow(page, testInfo);
});

test('history — chart + runs: lays out cleanly @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto(
    '/history?source=mac-mini&collector=fleet-health&section=disk' +
      '&label=root+filesystem+usage+above+threshold',
  );
  await page.getByText('Verdict timeline').waitFor();
  await expectCleanLayout(page, testInfo, { root: 'main' });
  await expectNoHorizontalOverflow(page, testInfo);
});

test('report — one collector detail: lays out cleanly @ phone width', async ({ page }, testInfo) => {
  await mockApi(page);
  await page.goto('/reports/r2');
  await page.getByText('fleet-health', { exact: false }).first().waitFor();
  await expectCleanLayout(page, testInfo);
});

// A report and a history are drilled into: the bar leads with the arrow up and
// names the screen (@xinutec/ui-scaffold, #1805).
test('report — the bar goes up and names the collector', async ({ page }) => {
  await mockApi(page);
  await page.goto('/reports/r2');
  await page.getByText('mac-mini ·', { exact: false }).first().waitFor();
  await expectUpInTheBar(page);
});

test('history — the bar goes up and names the check', async ({ page }) => {
  await mockApi(page);
  await page.goto('/history?source=odin&collector=doc-checks&section=s&label=swap%20in%20use');
  await page.getByText('Recent runs').waitFor();
  await expectUpInTheBar(page);
});

// The phone's case: the app reopened on a history screen, the overview tab, then
// back. Up then counted three navigations as "opened from the app" and stepped
// back into nothing, so the arrow did nothing.
test('history — up from the first screen, returned to by back, goes to its parent', async ({ page }) => {
  await mockApi(page);
  await page.goto('/history?source=odin&collector=doc-checks&section=s&label=swap%20in%20use');
  await page.getByText('Recent runs').waitFor();
  await page.locator('nav.nav a.tab', { hasText: 'Overview' }).click();
  await page.waitForURL((url) => url.pathname === '/');
  await page.goBack();
  await page.getByText('Recent runs').waitFor();
  await page.locator('mat-toolbar button', { has: page.locator('mat-icon', { hasText: 'arrow_back' }) }).click();
  await page.waitForURL((url) => url.pathname === '/problems', { timeout: 5000 });
});
