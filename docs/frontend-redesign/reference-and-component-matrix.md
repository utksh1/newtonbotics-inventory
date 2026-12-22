# Reference review and component selection matrix

## Decision summary

The app needs reliable inventory forms and operational tables as much as it needs a memorable front door. I used the supplied libraries and product/design references as a pattern catalogue and fit check. The implementation uses existing React, semantic HTML, CSS and inline SVG; it does not add a UI or animation runtime. The public hero is an original workshop instrument diagram rather than copied product art, and internal routes retain their existing workflows.

Patterns carried forward:

- The calmer hierarchy and restrained chrome described in [Linear’s design refresh](https://linear.app/now/behind-the-latest-design-refresh) informed the admin overview and nav hierarchy.
- The responsive landing page uses one authored story: clear product proposition, custom lab illustration, real actions and a workflow sequence. The editorial/product clarity references were [Apple](https://www.apple.com/), [Stripe](https://stripe.com/) and [Vercel](https://vercel.com/design/guidelines); no layouts or visual assets were copied.
- For building blocks, [shadcn/ui](https://ui.shadcn.com/docs) and [React Bits](https://reactbits.dev/) show source-first composition. I kept the resulting components local to this codebase to avoid imposing another component system or class convention.
- Motion research included [Motion’s reduced-motion guidance](https://motion.dev/docs/react-use-reduced-motion), [GSAP ScrollTrigger](https://gsap.com/docs/v3/Plugins/ScrollTrigger/), [Lenis](https://lenis.dev/), and [Three.js WebGLRenderer](https://threejs.org/docs/pages/WebGLRenderer). This product has no complex timeline, immersive scene, or scroll choreography that justifies their runtime cost; the reduced-motion principle is implemented in CSS.
- [WCAG 2.2](https://www.w3.org/TR/WCAG22/) and [Vercel’s interface guidelines](https://vercel.com/design/guidelines) informed focus, keyboard and hit-target checks.

## Component selection matrix

| Component / capability | Source and disposition | Project customization | Performance / accessibility impact |
| --- | --- | --- | --- |
| Home hero and technical artwork | [Linear](https://linear.app/now/behind-the-latest-design-refresh), [Apple](https://www.apple.com/) and [Stripe](https://stripe.com/) used as visual references; original local React/SVG/CSS | Workshop instrument drawing, product-specific copy, working member sign-in and membership links, small workflow cue | Inline vector and CSS; no remote image, canvas or animation runtime. SVG is decorative and captioned by a semantic figure. |
| Public navigation and member shell | [shadcn/ui navigation patterns](https://ui.shadcn.com/docs) reviewed; built locally | Member routes share a header, current-route indicator, account entry, footer and skip link | One shared layout. Semantic nav labels and route links; mobile links remain keyboard reachable. |
| Admin navigation | [Vercel interface guidelines](https://vercel.com/design/guidelines) for visible focus and hit targets; built locally | Icon rail at tablet widths, bottom quick nav on mobile and native expandable “More” section | Inline 18–20px SVGs; no icon package. Bottom nav avoids sideways navigation rail at phone widths. |
| Admin overview cards and work queue | [Linear](https://linear.app/now/behind-the-latest-design-refresh) hierarchy reference; built locally using existing app state | Linked summary cards and explicit route queue for existing work | No new data source, chart library or generated metrics. Direct links make the next task discoverable. |
| Catalog cards and view switch | Existing catalog and [shadcn card/data-table patterns](https://ui.shadcn.com/docs) as structure reference; built locally | Debounced search, visible result count, grid/list toggle and inventory action rows | 180ms debounce; intrinsic image sizes and lazy loading. Grid/list state is accessible through pressed state. |
| Buttons, form states, and focus | [WCAG 2.2](https://www.w3.org/TR/WCAG22/) and [Vercel guidelines](https://vercel.com/design/guidelines); local CSS | Forest primary, bordered secondary, quiet links, red destructive/error state, theme-aware colors | 42–46px primary controls; explicit focus outline; no new dependency. |
| Microinteractions | CSS, guided by [Motion reduced-motion docs](https://motion.dev/docs/react-use-reduced-motion) | 140–180ms color, border, shadow and small arrow/position transitions | Transform/color-only hover effects; global reduced-motion override. No always-running animation. |
| Route loading | React `lazy` and `Suspense`; no external source | Feature screens and layouts split by route, with accessible status fallback | Defers member/admin/auth/kiosk code. Initial landing and shared styles remain small and independent of internal theme CSS. |

## Supplied library and tool catalogue

These links were supplied as candidates. The table records their intended fit and whether they affected this implementation. “Not selected” means no runtime or source was imported.

| Candidate | Fit assessment | Decision |
| --- | --- | --- |
| [React Bits](https://reactbits.dev/) | Source-copy animated React components; useful as a pattern catalogue | Not selected; custom illustration and local CSS better match lab operations |
| [21st.dev](https://21st.dev/community/components) | Community examples and components across landing and app UI | Not selected; no imported component |
| [Aceternity UI](https://ui.aceternity.com/) | Landing components built around React/Tailwind/Motion | Not selected; styling/runtime conventions would add unnecessary weight |
| [Magic UI](https://magicui.design/) | Animated React/Tailwind/Motion effects and blocks | Not selected; no background effects needed |
| [shadcn/ui](https://ui.shadcn.com/) | Source-owned, composable components | Reviewed for composition patterns; not installed |
| [Animate UI](https://animate-ui.com/) | Animated primitives for UI primitive libraries | Not selected; project does not use its expected primitive layer |
| [Motion Primitives](https://motion-primitives.com/) | Motion-oriented React primitives | Not selected; page transitions and gestures do not need a runtime |
| [Kokonut UI](https://kokonutui.com/) | UI components including AI-specific pieces | Not selected; AI controls are unrelated to this product |
| [SmoothUI](https://smoothui.dev/) | Motion/Tailwind components | Not selected; no such dependency added |
| [Kibo UI](https://www.kibo-ui.com/) | Composable components for shadcn | Not selected; the app does not use shadcn primitives |
| [Cult UI](https://cult-ui.com/) | Community component patterns | Not selected; page was unavailable to text browsing during review |
| [OriginUI / COSS UI](https://originui.com/) | Accessible Base UI/Tailwind components | Not selected; no Base UI dependency added |
| [Uiverse](https://uiverse.io/) | Community UI snippets | Not selected; avoiding isolated snippet styling and provenance concerns |
| [Hover.dev](https://www.hover.dev/) | Animated React/Tailwind examples | Not selected; CSS covers the small hover states used here |
| [UI Layouts](https://ui-layouts.com/) | UI component and block library | Not selected; no imported block |
| [Motion](https://motion.dev/) | React gestures and layout transitions | Not selected; no gesture or shared layout animation requirement |
| [GSAP](https://gsap.com/) | Timelines and scroll-linked sequences | Not selected; no complex timeline or pinned storytelling section |
| [Lenis](https://lenis.dev/) | Smooth scrolling | Not selected; native scroll is appropriate and accessible |
| [Three.js](https://threejs.org/) and [React Three Fiber](https://r3f.docs.pmnd.rs/) | 3D/WebGL experiences | Not selected; the brief’s technical story works as SVG and does not need a GPU scene |
| [Anime.js](https://animejs.com/) | JavaScript animation engine and timelines | Not selected; CSS transitions are enough |
| [Rive](https://rive.app/) and [LottieFiles](https://lottiefiles.com/) | Authored interactive/illustration animation | Not selected; no animated asset was needed and no external asset was added |
| [AutoAnimate](https://auto-animate.formkit.com/) | Automatic list-layout transitions | Not selected; catalog layout changes are immediate and predictable |
| [React Spring](https://www.react-spring.dev/) | Spring-driven React interactions | Not selected; no spring gesture or continuous physics interaction |
| [Theatre.js](https://www.theatrejs.com/) | Timeline authoring and motion design | Not selected; no cinematic sequence requirement |
| [Spline](https://spline.design/) | Interactive 3D authoring | Not selected; avoids embedded 3D scene and asset requests |

## Inspiration catalogue

The design platforms below are useful for visual pattern discovery; they are not production dependencies. Selected references shaped the principles described above. A few pages did not return readable content through the research browser, so their links are retained without claims about specific examples.

- [Awwwards](https://www.awwwards.com/) and [Awwwards Websites](https://www.awwwards.com/websites/) — broad showcase; unreadable in the research browser.
- [CSS Design Awards](https://www.cssdesignawards.com/) — award and nominee showcase.
- [Land-book](https://land-book.com/) — landing-page reference library; unreadable in the research browser.
- [Lapa Ninja](https://www.lapa.ninja/) — categorized landing-page reference library.
- [Mobbin](https://mobbin.com/) — shipped app and site screen patterns.
- [Siteinspire](https://www.siteinspire.com/) — website showcase with layout/style categories.
- [Behance](https://www.behance.net/) — design projects; unreadable in the research browser.
- [Dribbble](https://dribbble.com/) — design portfolio and shot discovery.
- [Codrops](https://tympanus.net/codrops/) — creative web showcases, case studies and tutorials.
- [One Page Love](https://onepagelove.com/) — one-page websites and sections.
- [Refero](https://refero.design/) — product interface patterns; unreadable in the research browser.
- [Figma Community](https://www.figma.com/community) — community design resources; unreadable in the research browser.

## Product references

The supplied product sites were used as broad quality references, not as copy targets. The implementation’s concrete design decisions are original and recorded in the design-system report.

- [Linear](https://linear.app/) — restrained hierarchy and calmer product chrome; [design refresh write-up](https://linear.app/now/behind-the-latest-design-refresh).
- [Stripe](https://stripe.com/) and [Apple](https://www.apple.com/) — product-specific storytelling and clear action hierarchy.
- [Vercel](https://vercel.com/) — interface guidance, including focus behavior and target sizing.
- [Raycast](https://www.raycast.com/), [Resend](https://resend.com/), [Notion](https://www.notion.com/) and [Figma](https://www.figma.com/) — product navigation, operational clarity and interaction references.
- [ElevenLabs](https://elevenlabs.io/), [Framer](https://www.framer.com/), [Lusion](https://lusion.co/), [Basement Studio](https://basement.studio/), and [Active Theory](https://www.activetheory.net/) — higher-expression creative direction. The most motion-heavy references were deliberately not translated into app-wide 3D or scroll effects. Active Theory and Awwwards pages were unreadable in the research browser.

## Dependencies and licensing

- No production UI, animation, icon, image, or font dependency was added. Existing React/React Router dependencies remain the production UI stack.
- The E2E workspace adds `@axe-core/playwright` as a development-only dependency for automated accessibility scans. npm reports MPL-2.0 for `@axe-core/playwright` and `axe-core`; Playwright’s package is Apache-2.0. The app’s existing React packages declare MIT licenses. No third-party artwork or copied component source is shipped.
- The custom SVG artwork and favicon are project-authored files. Catalog images remain existing user-managed content.
- License metadata is package metadata, not legal advice; preserve upstream notices when redistributing dependency files.
