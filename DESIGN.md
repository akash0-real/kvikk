# Kvikk Design System — Professional Swiss-Brutalism

An architectural, Swiss-brutalist Scrum workspace built for speed, high-contrast legibility, and tactile precision. Zero soft SaaS shadows, zero rounded pill clutter, and zero marketing chrome.

## DESIGN SYSTEM (REQUIRED)

- **Platform:** Web PWA, Desktop-first (responsive to `390x844` mobile)
- **Theme:** Light & Dark (`color-scheme: light dark` via CSS `light-dark()`) — Professional Architectural Brutalism (Swiss grid + Braun/Teenage Engineering precision)
- **Geometry:** Strict `0px` border radius across all surfaces, buttons, inputs, cards, and modals. Exposed `1px solid` full-bleed structural grid rules; `2px solid` borders and hard `2px`/`6px` solid offset shadows reserved strictly for primary CTAs and modal overlays.
- **Colors (Light / Dark):**
  - Canvas Background: Concrete White (`#F2F2EF`) / Carbon Black (`#0A0A0B`)
  - Primary Surface: Pure Paper (`#FFFFFF`) / Machined Charcoal (`#111113`)
  - Secondary Surface: Raw Stock (`#E8E8E3`) / Deep Anodized (`#16161A`)
  - Structural Rule: Hairline Slate (`#D0D0C8`) / Carbon Rule (`#27272A`)
  - Strong Rule: Carbon Ink (`#0A0A0A`) / Chalk White (`#F4F4F5`)
  - Text Primary: Carbon Ink (`#0A0A0A`) / Chalk White (`#F5F5F4`)
  - Text Secondary: Graphite (`#4B4D52`) / Ash Gray (`#A1A1AA`) — WCAG AA >= 4.5:1
  - Primary Accent: Signal Vermilion (`#E12D1D`) / Bright Vermilion (`#FF4D3D`) for primary CTA, active navigation indicator, urgent priority, and drag insertion bar
  - Semantic Status: Signal Blue (`#0047AB` / `#60A5FA`) for In progress, Ochre (`#9A5B00` / `#FBBF24`) for In review, Pine (`#0E6B38` / `#4ADE80`) for Done
- **Typography (2 families, 3 body sizes, all >= 13px):**
  - UI & Headings: `Space Grotesk` (tight `-0.03em` display tracking, sentence-case labels)
  - Keys, Counts & Proofs: `IBM Plex Mono` (`tabular-nums`, strictly for issue keys `KVK-1`, counts, DoD proofs, and CLI/shortcut hints)
  - Scale: `--text-lg: 1rem` (16px), `--text-base: 0.875rem` (14px), `--text-sm: 0.8125rem` (13px)

## Page Structure

1. **Top Utility Bar (`52px`, full-bleed bottom rule):** Bold `KVIKK` wordmark block, project selector, flush architectural tab strip (`Board`, `Backlog`, `Triage`), Search trigger (`Cmd+K`), Theme switch, and hard-shadow Signal Vermilion `New ticket` CTA.
2. **Sprint Control Strip:** Active sprint title and goal on the left; `Start sprint` / `Complete sprint` control on the right, separated by a full-bleed `1px` hairline.
3. **Full-Bleed Workspace Grid:**
   - **Board:** Four full-height vertical bays (`Todo`, `In progress`, `In review`, `Done`) divided by `1px` vertical structural lines (no floating rounded containers). Index-plate cards with crisp `1px` rules and tactile hover/drag feedback.
   - **Backlog & Triage:** Edge-to-edge ledger rows with crisp `1px` horizontal rules and inline Accept/Decline controls.
4. **Status Footer Bar:** Compact bottom strip displaying keyboard shortcut reference (`C`, `/`, `1-3`, `J/K/A/D`) and local SQLite mode.
5. **Native Modal Overlays (`<dialog closedby="any">`):** Sharp `0px` frame, `2px` solid ink border, hard `6px 6px 0` offset shadow, flat backdrop.
