# Design System Master File

> **LOGIC:** When building a specific page, first check `design-system/pages/[page-name].md`.
> If that file exists, its rules **override** this Master file.
> If not, strictly follow the rules below.

---

**Project:** UNIMOD
**Generated:** 2026-12-19 17:05:02
**Category:** Gaming
**Design Dials:** Variance 5/10 (Balanced / Modern) | Motion 6/10 (Standard) | Density 6/10 (Standard)

---

> **Operator override (2026-12-19):** the generated neon/dark-arcade palette, the
> Russo One / Chakra Petch pairing and the "3D & Hyperrealism" style are **replaced**
> by the operator's mandated visual direction — *Modern Minimalist Dark-Mode SaaS
> (WeMod layout × Linear / Raycast / Vercel desktop craft)*. Everything below the
> Typography block (spacing, shadows, motion, anti-patterns, checklist) stands.

## Global Rules

### Color Palette — locked tokens

| Role | Hex | CSS Variable |
|------|-----|--------------|
| Canvas | `#09090B` | `--color-bg` |
| Raised | `#111114` | `--color-bg-raised` |
| Surface / card | `#18181B` | `--color-surface` |
| Surface hover | `#1F1F23` | `--color-surface-hover` |
| Hairline | `rgba(255,255,255,0.07)` | `--color-hairline` |
| Hairline strong | `rgba(255,255,255,0.12)` | `--color-hairline-strong` |
| Text primary | `#FAFAFA` | `--color-text` |
| Text secondary | `#A1A1AA` | `--color-text-dim` |
| Text tertiary | `#71717A` | `--color-text-faint` |
| Accent | `#7C6BFF` | `--color-accent` |
| Accent soft | `rgba(124,107,255,0.14)` | `--color-accent-soft` |
| Success / attached | `#34D399` | `--color-ok` |
| Warning / mismatch | `#FBBF24` | `--color-warn` |
| Danger / blocked | `#F87171` | `--color-danger` |

**Rules:** 1px hairlines, never 2px. Card radius 14px, control radius 10px, chip radius 6px.
Ambient glow is **radial, ≤14% alpha, behind hero art and active states only** — never
a flat colored panel. Body copy ≥ 4.5:1 on every surface above.

### Typography — locked

| Role | Stack | Usage |
|------|-------|-------|
| UI / headings | `Inter, "Segoe UI Variable", "Segoe UI", system-ui, sans-serif` | Everything else. Weight 600 for titles, 500 for controls |
| Mono | `ui-monospace, "JetBrains Mono", "Cascadia Code", Consolas, monospace` | Version tags, build IDs, SHA-256, hotkey chips |

**No web-font fetch.** Fonts resolve from the OS stack — a desktop app that blocks
first paint on `fonts.googleapis.com` fails the `<0.5 s` cold-start budget offline.
Type scale: 11 / 12 / 13 / 14 / 20 / 28 px, tight tracking on headings (`-0.02em`).

### Spacing Variables

*Density: 6/10 — Standard*

| Token | Value | Usage |
|-------|-------|-------|
| `--space-xs` | `4px` / `0.25rem` | Tight gaps |
| `--space-sm` | `8px` / `0.5rem` | Icon gaps, inline spacing |
| `--space-md` | `16px` / `1rem` | Standard padding |
| `--space-lg` | `24px` / `1.5rem` | Section padding |
| `--space-xl` | `32px` / `2rem` | Large gaps |
| `--space-2xl` | `48px` / `3rem` | Section margins |
| `--space-3xl` | `64px` / `4rem` | Hero padding |

### Shadow Depths

| Level | Value | Usage |
|-------|-------|-------|
| `--shadow-sm` | `0 1px 2px rgba(0,0,0,0.05)` | Subtle lift |
| `--shadow-md` | `0 4px 6px rgba(0,0,0,0.1)` | Cards, buttons |
| `--shadow-lg` | `0 10px 15px rgba(0,0,0,0.1)` | Modals, dropdowns |
| `--shadow-xl` | `0 20px 25px rgba(0,0,0,0.15)` | Hero images, featured cards |

---

## Component Specs

### Buttons

```css
/* Primary Button */
.btn-primary {
  background: #F43F5E;
  color: white;
  padding: 12px 24px;
  border-radius: 8px;
  font-weight: 600;
  transition: all 200ms ease;
  cursor: pointer;
}

.btn-primary:hover {
  opacity: 0.9;
  transform: translateY(-1px);
}

/* Secondary Button */
.btn-secondary {
  background: transparent;
  color: #7C3AED;
  border: 2px solid #7C3AED;
  padding: 12px 24px;
  border-radius: 8px;
  font-weight: 600;
  transition: all 200ms ease;
  cursor: pointer;
}
```

### Cards

```css
.card {
  background: #0F0F23;
  border-radius: 12px;
  padding: 24px;
  box-shadow: var(--shadow-md);
  transition: all 200ms ease;
  cursor: pointer;
}

.card:hover {
  box-shadow: var(--shadow-lg);
  transform: translateY(-2px);
}
```

### Inputs

```css
.input {
  padding: 12px 16px;
  border: 1px solid #E2E8F0;
  border-radius: 8px;
  font-size: 16px;
  transition: border-color 200ms ease;
}

.input:focus {
  border-color: #7C3AED;
  outline: none;
  box-shadow: 0 0 0 3px #7C3AED20;
}
```

### Modals

```css
.modal-overlay {
  background: rgba(0, 0, 0, 0.5);
  backdrop-filter: blur(4px);
}

.modal {
  background: white;
  border-radius: 16px;
  padding: 32px;
  box-shadow: var(--shadow-xl);
  max-width: 500px;
  width: 90%;
}
```

---

## Style Guidelines

**Style:** 3D & Hyperrealism

**Keywords:** Depth, realistic textures, 3D models, spatial navigation, tactile, skeuomorphic elements, rich detail, immersive

**Best For:** Gaming, product showcase, immersive experiences, high-end e-commerce, architectural viz, VR/AR

**Key Effects:** WebGL/Three.js 3D, realistic shadows (layers), physics lighting, parallax (3-5 layers), smooth 3D (300-400ms)

### Page Pattern

**Pattern Name:** Feature-Rich Showcase

- **Conversion Strategy:** Clear feature hierarchy. One key message per card. Strong CTA repetition.
- **CTA Placement:** Hero (sticky) + After features + Bottom
- **Section Order:** Hero (value prop) > Feature grid/cards (4-6) > Use cases or benefits > Social proof or logos > CTA

---

## Motion

**Stagger List** (Standard) — Trigger: load or scroll | Duration: 300-450ms | Easing: `back.out(1.4)`

```js
gsap.from('.grid-item', { opacity: 0, scale: 0.92, y: 16, duration: 0.4, stagger: { each: 0.06, from: 'start', grid: 'auto' }, ease: 'back.out(1.4)' });
```

**Framework notes:** grid: 'auto' lets GSAP infer rows/columns from a CSS grid layout for a natural wave stagger; Use matchMedia('(prefers-reduced-motion: reduce)') to skip non-essential motion and render the final state immediately

- ✅ Combine with from: 'center' for a bento-grid layout to draw the eye inward first
- ❌ Don't use back.out on dense data tables; the overshoot reads as sloppy on informational UI
- ⚡ Group DOM writes; avoid interleaving layout reads (getBoundingClientRect) between staggered tweens

---

## Anti-Patterns (Do NOT Use)

- ❌ Minimalist design
- ❌ Static assets

### Additional Forbidden Patterns

- ❌ **Emojis as icons** — Use SVG icons (Heroicons, Lucide, Simple Icons)
- ❌ **Missing cursor:pointer** — All clickable elements must have cursor:pointer
- ❌ **Layout-shifting hovers** — Avoid scale transforms that shift layout
- ❌ **Low contrast text** — Maintain 4.5:1 minimum contrast ratio
- ❌ **Instant state changes** — Always use transitions (150-300ms)
- ❌ **Invisible focus states** — Focus states must be visible for a11y

---

## Pre-Delivery Checklist

Before delivering any UI code, verify:

- [ ] No emojis used as icons (use SVG instead)
- [ ] All icons from consistent icon set (Heroicons/Lucide)
- [ ] `cursor-pointer` on all clickable elements
- [ ] Hover states with smooth transitions (150-300ms)
- [ ] Light mode: text contrast 4.5:1 minimum
- [ ] Focus states visible for keyboard navigation
- [ ] `prefers-reduced-motion` respected
- [ ] Responsive: 375px, 768px, 1024px, 1440px
- [ ] No content hidden behind fixed navbars
- [ ] No horizontal scroll on mobile
