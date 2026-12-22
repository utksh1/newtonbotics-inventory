# Page-by-page redesign plan

This plan maps each route to its shell and redesign treatment. The work is implemented in the current frontend; business actions, authentication checks, API requests and existing server contracts stay in their route components.

| Route / page | Surface and treatment | Existing behavior retained |
| --- | --- | --- |
| `/` | Public home: two-column editorial hero at desktop, custom workshop diagram, membership actions, workflow sequence and compact footer; stacks at 800px and below | Sign-in and request-membership links route to existing auth pages; workflow copy reflects existing member/catalog/kiosk flow |
| `/login` | Shared authentication card for members and admins, with role-aware copy, brand link, field hierarchy, skip link and focus states | Password, magic link and passkey sign-in honor protected-route redirects; admins route to `/admin`, linked members to `/my`, and accounts without a member link to `/profile`; Google errors return as readable messages |
| `/register` | Same auth card and theme as login | Account creation and error/status messages unchanged |
| `/verify-email`, `/auth/magic`, `/auth/reset-password`, `/auth/invite` | Same authentication visual language and reachable main content; invitation route imports the theme directly | Token validation, magic link, reset, invite redemption and redirects unchanged |
| `/onboarding`, `/pending` | Shared `AuthShell` visual language | Member onboarding, optional passkey and approval status behavior unchanged |
| `/profile` | Protected auth card surface for profile/password/passkey actions | Profile API, password update and passkey registration/removal behavior unchanged |
| `/browse` | Member shell; page title and supporting text; filters, count, grid/list switch and responsive cards | Existing API/catalog visibility, basket controls and locked item handling retained; search is debounced |
| `/my` | Protected member shell and member dashboard summary/history layout | Existing activity and loan data remain the source; missing or expired sessions return to sign-in |
| `/review` | Member shell with basket review and checkout affordances | Basket provider, availability/validation behavior and submit API retained |
| `/returns` | Member shell around return-condition form cards | Return submission and validation remain unchanged |
| `/requests` | Member shell around locked-item request list/status | Request create and status behavior retained |
| `/issues` | Member shell around issue-report form/history | Issue reporting handlers and API remain unchanged |
| `/kiosk` | Kiosk welcome surface, centered card, device state and ID form | Existing session startup, device state and accessibility/session timeout logic retained |
| `/kiosk/home` | Kiosk member surface with current rentals, an overdue warning and clearly separated checkout/return/report actions | Existing timeout, member session, check-in/out and cleanup logic retained |
| `/admin` | Admin shell and overview with linked inventory totals, real work queues, stock watch and recent activity | Counts and rows use the existing overview API response; all links route to their existing admin sections |
| `/admin/inventory` | Protected admin shell, responsive tables, receive controls and reasoned reclassify/count-correction forms | Component create/edit/archive, stock and image actions retain existing API behavior; journaled adjustments exclude borrowed stock |
| `/admin/members` | Admin shell and responsive member/approval lists | Approval, role, search and member management controls retain existing behavior |
| `/admin/requests`, `/admin/returns` | Admin shell and review/action layouts | Review decisions and return inspection workflows unchanged |
| `/admin/overdue` | Admin shell and overdue transaction table/actions | Existing overdue and reconciliation workflow unchanged |
| `/admin/reports` | Admin shell and issue report review UI | Existing report queue and admin decisions unchanged |
| `/admin/transactions`, `/admin/reconciliation` | Admin shell and dense, horizontally safe data tables/forms | Existing audit and reconciliation operations unchanged |
| `/admin/settings` | Admin shell and settings forms | Existing settings, kiosk and user configuration behavior unchanged |
| Unknown routes | Clear not-found view with home and sign-in links | Unrelated URLs no longer show an inventory setup status |

## Shared interaction rules

- All app routes keep direct URLs and React Router navigation; route code loads lazily behind an accessible status fallback.
- Admin and member areas verify the active session and role before rendering; session expiry routes back to sign-in, while kiosk workflows continue under their separate temporary kiosk session.
- The member and admin shells show an obvious active route. Admin mobile navigation exposes primary destinations directly and groups the rest in a native disclosure.
- Cards and summaries are links only when they lead to a real destination. Static information is not styled as an action.
- Controls keep their original form state and API behavior. The refresh changes presentation and search timing, not backend semantics.
- Focus rings, skip links, accessible region labels, status/error roles and reduced-motion rules apply across the shared surfaces.

## Follow-up visual verification

The current Playwright suite verifies the home shell at 360, 390, 768, 1024, 1440 and 1920px, the 390px admin quick navigation, protected-route and not-found behavior, member catalog grid/list/search behavior, stock reclassification and count correction, kiosk rental/overdue states, Google OAuth errors, and axe scans for every authentication state and admin route in both themes. It also checks keyboard focus and Escape behavior for member enrollment and details dialogs. Before release, review screen-reader announcements and zoom/reflow with assistive technology, and exercise the remaining admin actions and kiosk timeout/cleanup using realistic records. Lighthouse on the home route does not substitute for route-by-route profiling.
