# Frontend audit and design system

## Scope and architecture

The frontend is a React and TypeScript single-page app built with Vite and React Router. `App.tsx` owns route declarations and a shared basket provider; API calls and auth/session rules live in the existing feature pages and contexts. The app has three distinct surfaces: public and authentication pages, member inventory workflows, and admin/kiosk workflows. The API and database contracts were left in place.

The redesign is a presentation and navigation layer over those routes. It adds a shared member shell, mobile admin navigation and route-level lazy page imports. The landing bundle keeps its own base stylesheet; the admin, member, kiosk and authentication surfaces load their shared theme when those chunks load.

## Audit findings

| Area | Before | Change |
| --- | --- | --- |
| Public home | Generic dark hero, limited explanation of the lab workflow and weak route signposting | Editorial hero, custom technical illustration, workspace sign-in and membership actions, and a three-step workflow linked to the actual product model |
| Admin sign-in | The shared sign-in worked for admins but was labeled “Member access” and described member-only activity | Login copy now covers members and admins; active admins go to `/admin`, linked members go to `/my`, and unlinked accounts go to `/profile` |
| Navigation and access | Member pages lacked a common navigation frame; admin/member routes had no client session or role guard | Added member navigation, account entry, protected routes, session-expiry redirects and role-aware destinations; added five-item mobile admin quick navigation with an expandable section list |
| Admin overview | Summary tiles did not make the next operational action clear | Linked summary cards and added a work queue for existing membership, request, return, overdue and issue routes; labels/counts come from current app state |
| Member catalog | Search updated on each keystroke and the inventory view was grid-only | Debounced search, visible result count, grid/list switch, image dimensions and lazy loading; inventory actions remain the existing actions |
| Stock adjustments | Receive was available, but reclassification and physical count correction had no inventory UI | Added reason-required forms for `RECLASSIFY` and signed `COUNT_CORRECTION`, keeping borrowed stock out of editable buckets and using idempotency keys |
| Kiosk overview | The member confirmation screen offered actions without showing current rentals or overdue status | Added current rental rows and an overdue warning from the existing `/me/borrowings` response |
| OAuth errors and unknown URLs | Google callback failures showed an API JSON body; unknown routes implied setup was underway | Google callback errors return to sign-in with a readable message; unknown routes show a 404 page with home and sign-in links |
| Visual system | Admin, kiosk, auth and public surfaces used conflicting blue/dark and teal styles, with inconsistent control sizing | Established shared ivory/forest palette, type and spacing tokens, control sizes, borders, states and focus treatment |
| Responsive behavior | Desktop navigation and page grids compressed into narrow widths | Reflowed the landing hero and workflow, added responsive member navigation and a fixed mobile admin bar, and stacked dense content at narrow widths |
| Accessibility | Focus and skip behavior were not consistent across surfaces | Added skip links, visible focus rings, landmark labels, link-based route navigation and reduced-motion CSS; axe scans cover authentication and admin states in both themes, and keyboard checks cover the member dialog and details drawer |
| Loading/performance | Route page code and internal theme styles loaded with the initial page | React lazy route chunks and route-local internal theme imports; images in catalog reserve their dimensions and load lazily |

### Gaps still outside this pass

- Automated axe scans do not establish full WCAG conformance. Screen-reader announcements and zoom/reflow still need assistive-technology review; workflow-specific checks with populated records and secondary dialogs remain useful before release.
- Lighthouse is a lab snapshot of the local public home route. It does not establish real-user p75 Core Web Vitals or field INP.
- Pixel-diff screenshot baselines cover the public home at desktop and mobile. Responsive width assertions cover home and mobile admin navigation, but the suite does not pixel-diff every route at every width.
- Existing inventory image quality and completeness depend on uploaded catalog content; the redesign does not invent or substitute product photos.

## Design system

### Color

| Token / use | Light | Dark |
| --- | --- | --- |
| `--admin-bg` page canvas | `#f3f2ec` | `#101815` |
| `--admin-surface` cards and controls | `#fffefa` | `#19231f` |
| `--admin-sidebar` navigation surface | `#eeefe8` | `#141e19` |
| `--admin-border` dividers | `#d8dcd3` | `#33423a` |
| `--admin-text` primary text | `#16231f` | `#eff3ed` |
| `--admin-muted` secondary text | `#52635c` | `#acb8af` |
| `--admin-teal` primary/positive accent | `#176c57` | `#8ad3ad` |
| `--admin-teal-soft` selected/positive fill | `#e1eee6` | `#20372b` |
| `--admin-amber` warning | `#805026` | `#ffd18a` |
| `--admin-red` error/destructive | `#a2342a` | `#ffaaa1` |
| Home chartreuse accent | `#c8dc6a` | Not used on dark internal surfaces |
| Focus | `#9b3d2e` | `#ffd18a` |

Use the status color with its text label; do not communicate a workflow state by color alone. Home uses a warm paper canvas and a dark forest illustration panel. Internal surfaces reuse the same forest/ivory family and retain the existing theme toggle.

### Type, space and shape

- Font stack: `Inter, ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`; it is system-fallback based and adds no font request.
- Shared type tokens: caption 11px, label 12px, body 15px, lead 18px, and responsive title `clamp(30px, 4vw, 42px)`. Display headings use page-specific `clamp()` sizes and tight tracking.
- Spacing scale: 4, 8, 12, 16, 20, 24, 32, 40 and 48px. Dense data tables use 8–14px cell padding; page gutters grow from 16–20px mobile to 34–62px wide.
- Radius: 5px controls, 9px cards, 16px feature panels. Keep data tables and operational cards quieter than the home illustration.
- Shadows: shared admin shadow `0 18px 46px rgba(22, 35, 31, .065)` in light mode and `0 18px 46px rgba(0, 0, 0, .22)` in dark mode. Reserve the deeper shadow for overlays and the feature illustration.

### Breakpoints and layouts

- Landing page: 1060px tightens the two-column hero; 800px stacks the hero and workflow; 560px reduces gutters and action spacing.
- App surfaces: 1100px collapses the admin rail to icon navigation; 760px changes admin navigation to a fixed bottom bar and moves member links onto a second row; 620px stacks stat/form layouts; 390px tightens filters and long labels.
- Verified target widths in browser tests: 360, 390, 768, 1024, 1440 and 1920 CSS pixels. The page uses fluid gutters, `minmax(0, 1fr)` grids and content reflow rather than page-wide horizontal scaling.

### Controls and icons

- Primary: filled forest, white/ivory text in light mode and theme-aware text in dark mode.
- Secondary: transparent or surface fill with a 1px border; used for secondary actions.
- Quiet: text link or low-emphasis surface control; keep an underline or hover/focus state for discoverability.
- Destructive: red border/text and existing confirmation/action behavior; never use red as the only status cue.
- Standard interactive controls are 42–46px tall; small segmented controls are 33px high with a larger surrounding hit area. Mobile admin navigation items have a 68px bar and individual centered targets.
- Navigation icons are inline stroke SVGs with `aria-hidden` and a 18–20px box. The brand mark and home technical drawing are inline SVG/CSS, avoiding icon fonts and image downloads. Decorative artwork is hidden from the accessibility tree; its figure caption conveys the meaning.

### Motion

- Button/state transitions use 140–160ms; card/list hover transitions use 160–180ms. Ease token: `cubic-bezier(.2, .75, .25, 1)`.
- Use CSS for hover, selected and focus states. No auto-playing or continuous movement, scroll hijacking, parallax or WebGL is used. The home workflow is semantic content in normal document flow; storytelling does not depend on motion.
- `prefers-reduced-motion: reduce` reduces transitions and animation durations to near zero and disables smooth scrolling. Content and state changes remain available without motion.

## Performance and accessibility validation

### Build and browser evidence

- `npm test`: passed 3 Rust unit tests, 75 Rust API integration tests and 8 web unit tests across 6 Vitest files.
- `npm run typecheck`: passed Rust `cargo check` and TypeScript `tsc --noEmit`.
- `npm run build`: passed Rust build and TypeScript/Vite production build.
- `npm run test:e2e`: passed all 16 Playwright tests, including desktop/mobile pixel screenshot baselines, role redirects, admin stock adjustments, kiosk rental warnings, OAuth failure copy, and route accessibility checks.
- Lint: the repository has no lint script or configured ESLint invocation; lint was not run.
- Vite production build succeeded after route chunking. The latest build landing JS entry was 279.56 kB (88.61 kB gzip); internal screens are separate lazy chunks, approximately 0.7–16.3 kB each. CSS outputs were 20.77 kB (5.82 kB gzip) for the landing base and 43.38 kB (7.75 kB gzip) for the deferred internal theme. Sizes vary if dependencies change.
- Lighthouse 13.9.1 was rerun against the local home page at desktop and mobile emulation. Both reports scored 100 Performance, 100 Accessibility, 100 Best Practices and 100 SEO. Desktop LCP was 0.2s, mobile LCP 0.9s, CLS 0 and TBT 0ms in those lab runs. Those values are a single local run, not a production guarantee.
- Playwright checks the home shell at all six target widths, mobile admin navigation, catalog search and grid/list switching, protected-route redirects for missing and wrong-role sessions, not-found navigation, admin sign-in routing, stock reclassification and count correction, kiosk rental/overdue display, Google OAuth failure copy, axe WCAG 2.2 AA scans for all auth states and every admin route in light and dark themes, and focus/Tab/Escape behavior for the member enrollment dialog and details drawer. It also checks visual baselines at 1440×1000 and 390×844 and Event Timing durations for two primary navigation clicks. Event Timing is a synthetic lab sample, not real-user INP.
- The requested INP goal is 200ms. A real-world p75 INP result cannot be claimed without field data (for example CrUX or RUM) after deployment.

### Accessibility work

- Added keyboard-reachable skip links and visible `:focus-visible` outlines.
- Added named navigation regions, main landmarks and an accessible status fallback during lazy route loading.
- Kept actual anchors/React Router links for navigation and native `<details>` for the mobile “More” menu.
- Added reduced-motion behavior. Catalog images use intrinsic dimensions to reduce layout shifts.
- E2E axe scans found no violations across the checked auth/admin routes and states in both themes, plus home, catalog, stock adjustment forms and the populated kiosk overdue state. Keyboard tests verify entry, focus containment and Escape return for the enrollment dialog and details drawer. Manual screen-reader and zoom/reflow review remains as described above.

## Before and after

Desktop (captured at 1440×1000 viewport; full-page image):

![Before redesign, desktop](screenshots/before-home-desktop.png)

![After redesign, desktop](screenshots/after-home-desktop.png)

Mobile (captured at 390×844 viewport; full-page image):

![Before redesign, mobile](screenshots/before-home-mobile.png)

![After redesign, mobile](screenshots/after-home-mobile.png)
