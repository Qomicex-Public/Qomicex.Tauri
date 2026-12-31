# Qomicex Launcher — UI Design Specification

## 1. Design Tokens

### 1.1 Color System

All colors use HSL via CSS custom properties. Tailwind maps them with `hsl(var(--<name>))`.

| Token | Dark | Light | Usage |
|-------|------|-------|-------|
| `--background` | `230 20% 6%` | `0 0% 100%` | Page background |
| `--foreground` | `220 20% 93%` | `228 20% 10%` | Primary text |
| `--card` | `228 18% 10%` | `0 0% 98%` | Card background |
| `--card-foreground` | `220 20% 93%` | `228 20% 10%` | Card text |
| `--popover` | `228 18% 10%` | `0 0% 98%` | Dropdown/popup background |
| `--popover-foreground` | `220 20% 93%` | `228 20% 10%` | Popup text |
| `--primary` | `142 71% 48%` | `142 71% 42%` | Accent green (active, CTA) |
| `--primary-foreground` | `230 20% 6%` | `0 0% 100%` | Text on primary bg |
| `--secondary` | `228 18% 14%` | `228 15% 94%` | Secondary bg |
| `--secondary-foreground` | `220 20% 93%` | `228 20% 10%` | Text on secondary bg |
| `--muted` | `228 10% 18%` | `228 15% 94%` | Muted bg (inputs, disabled) |
| `--muted-foreground` | `228 8% 55%` | `228 8% 48%` | Muted text, icon default color |
| `--accent` | `228 18% 14%` | `228 15% 94%` | Hover bg |
| `--accent-foreground` | `220 20% 93%` | `228 20% 10%` | Text on hover bg |
| `--destructive` | `0 84% 60%` | `0 84% 60%` | Danger red |
| `--border` | `228 14% 21%` | `228 12% 88%` | Borders |
| `--input` | `228 14% 21%` | `228 12% 88%` | Form control borders |
| `--ring` | `142 71% 48%` | `142 71% 42%` | Focus ring (primary green) |

### 1.2 Typography

| Context | Class | Size |
|---------|-------|------|
| Page title | `text-2xl font-semibold tracking-tight` | 24px |
| Card title | `font-semibold leading-none tracking-tight` | 16px |
| Dialog title | `text-base font-semibold leading-none tracking-tight` | 16px |
| Body text | `text-sm` | 14px |
| Secondary text | `text-sm text-muted-foreground` | 14px |
| Small label | `text-xs text-muted-foreground` | 12px |
| Micro label | `text-2xs` | 11px |
| Tiny label | `text-3xs` | 10px |
| Code/log | `font-mono text-xs` | 12px |
| Font stack | `-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, 'Helvetica Neue', Arial, sans-serif` | — |
| Rendering | `-webkit-font-smoothing: antialiased` | — |

### 1.3 Border Radius

| Level | Token | Value | Usage |
|-------|-------|-------|-------|
| Small | `rounded-sm` | 4px | — |
| Medium | `rounded-md` | 6px | Input, Button, Select trigger, Badge, Checkbox |
| Large | `rounded-lg` | 8px | Card inner elements, Dropdown menu, Tabs button, Tooltip |
| Extra large | `rounded-xl` | 12px | Card, Dialog, Sidebar, BatchToolbar, icon tile |
| 2x large | `rounded-2xl` | 16px | Popover/Dialog panel, icon picker panel |
| Full | `rounded-full` | 9999px | Badge pill, Avatar, Slider thumb |

### 1.4 Shadows

| Level | Class | Usage |
|-------|-------|-------|
| Low | `shadow-sm` | Input, Card inner elements |
| Medium | `shadow` | Card |
| High | `shadow-lg` | BatchToolbar, dropdown |
| Very high | `shadow-xl` | Dropdown menu |
| Maximum | `shadow-2xl` | Dialog panel |
| Sidebar | `shadow-xl shadow-black/20` | Sidebar |

### 1.5 Spacing Scale

- Page padding: `p-8` (32px)
- Card padding: `p-6` (24px)
- Section gap: `space-y-6` (24px)
- Element gap: `gap-3` (12px), `gap-2` (8px), `gap-1.5` (6px)
- Button padding: `px-4 py-2` / `px-3 text-xs` (sm)
- Dialog padding: `px-6 py-4`

### 1.6 Z-Index Layers

| Level | Token | Value | Elements |
|-------|-------|-------|----------|
| Base | `z-0` | 0 | Backgrounds |
| Content | `z-10` | 10 | Page content, Sidebar |
| Fixed | `z-50` | 50 | BatchToolbar, Dropdown menus, Dialog |
| Toast | `z-toast` | 110 | MessageBox toast, update toast |
| Overlay | `z-overlay` | 200 | Global drag overlay |
| Map | `z-map` | 500 | World preview controls |
| Tooltip | `z-tooltip` | 9999 | Tooltips, FPS/log overlay |
| Top modal | `z-top` | 10000 | Close guard / top MessageBox dialog |

### 1.7 表面、渐变与圆角约束（新增/修改组件必读）

- 表面颜色只使用主题语义 token（`bg-background` / `bg-card` / `bg-popover` / `bg-muted` / `bg-secondary` / `bg-accent` 及对应的 `border-*`、`text-*`），让组件自动适配亮/暗主题、自定义主题色和 `data-material` 材质。
- 卡片、弹窗、浮层沿用 `Card` / `Dialog` / `Popover` 的 `bg-card` / `bg-popover` / `glass-surface` 约定；普通组件不得另写 `bg-gradient-*`、`linear-gradient`、`radial-gradient` 等装饰性渐变或自定义渐变底板。功能性渐隐/高光统一使用语义类：内容过渡遮罩与折叠渐隐用 `src/index.css` 的 `.content-veil` / `.collapse-fade-bottom`，骨架高光用共享 preset 的 `bg-skeleton-shimmer`（独立插件构建同样可用）；材质渐变/模糊只由材质规则提供。
- 选中/激活态使用主题色组合：`border-primary bg-primary/10 text-primary` 或现有卡片选中样式 `border-primary/40 bg-primary/5`；悬停使用 `hover:bg-accent` / `hover:bg-muted/40`，不要用渐变模拟。
- 圆角只用 Tailwind 标准尺度 `rounded-md` / `rounded-lg` / `rounded-xl` / `rounded-2xl` / `rounded-full`；禁止 `rounded-[14px]` 这类任意值。
- 字号使用 `text-3xs`（10px）/ `text-2xs`（11px）及标准 `text-xs` 以上尺度，禁止 `text-[11px]` 等任意字号；两档小字号以 px 为下限，Android 横屏缩根字号时不低于 10px/11px。
- 组件视觉尺寸与间距优先用标准尺度（`h-9` / `h-11` / `h-12` / `h-14`、`gap-2`、`p-4`）。视口/安全区等响应式约束使用 preset 语义 token：`max-h-dialog-*`、`max-h-menu*`、`max-h-panel`、`max-h-widget`、`h-preview-*`、`max-w-toast*`、`max-w-version`、`max-w-value`、`w-capsule`、`w-side-panel`、`aspect-photo`、`aspect-skin`、`pb-safe-b`；层级使用 `z-tooltip` / `z-top` / `z-toast` / `z-overlay` / `z-map`。禁止 `h-[52px]`、`max-h-[60vh]`、`z-[9999]` 这类一次性任意值。

---

## 2. Component Specs

### 2.1 Button

Uses CVA with the following variants:

| Variant | Default | Hover | Disabled |
|---------|---------|-------|----------|
| `default` | `bg-primary text-primary-foreground shadow` | `hover:bg-primary/90` | `opacity-50 pointer-events-none` |
| `destructive` | `bg-destructive text-destructive-foreground shadow-sm` | `hover:bg-destructive/90` | same |
| `outline` | `border border-input bg-background/60 shadow-sm` | `hover:bg-accent hover:text-accent-foreground` | same |
| `secondary` | `bg-secondary text-secondary-foreground shadow-sm` | `hover:bg-secondary/80` | same |
| `ghost` | `text-muted-foreground` | `hover:bg-accent hover:text-accent-foreground` | same |
| `link` | `text-primary underline-offset-4` | `hover:underline` | same |

- Icon inside button inherits button's `color` (CSS inheritance)
- All buttons: `transition-all duration-150 active:scale-95 focus-visible:ring-1 focus-visible:ring-ring`
- Icon-only: `size="icon"` → `h-9 w-9`
- SVG in button: `[&_svg]:size-4 [&_svg]:shrink-0`

### 2.2 Card

```html
<div class="rounded-xl border bg-card text-card-foreground shadow">
  <div class="p-6 flex flex-col space-y-1.5">  <!-- CardHeader -->
    <h3 class="font-semibold leading-none tracking-tight">  <!-- CardTitle -->
    <p class="text-sm text-muted-foreground">  <!-- CardDescription -->
  </div>
  <div class="p-6 pt-0">  <!-- CardContent -->
  <div class="flex items-center p-6 pt-0">  <!-- CardFooter -->
</div>
```

- Heading icons inside CardTitle use `text-muted-foreground` (not `text-primary`)

### 2.3 Dialog

```html
<!-- Overlay -->
<div class="fixed inset-0 z-50 bg-background/70 backdrop-blur-sm animate-in fade-in" />

<!-- Panel -->
<div class="fixed left-[50%] top-[50%] z-50 translate-x-[-50%] translate-y-[-50%]
            w-full max-w-lg rounded-xl border bg-popover/90 backdrop-blur-lg
            shadow-2xl animate-in zoom-in-95">
  <div class="border-b border-border px-6 py-4" data-qomicex-drag-region>  <!-- Header（拖动条：见 ADR-086，位移超阈值才拖窗，避免触控板误拖） -->
    <button class="h-7 w-7 rounded-md text-muted-foreground hover:bg-accent hover:text-foreground" />
  </div>
  <div class="px-6 py-4">  <!-- Body -->
  <div class="flex items-center justify-end gap-2 border-t border-border px-6 py-4">  <!-- Footer -->
</div>
```

### 2.4 Input / Select / Combobox

All form controls share a consistent look:

| Property | Value |
|----------|-------|
| Height | `h-9` |
| Border | `rounded-md border border-input` |
| Background | `bg-background/60 backdrop-blur-sm` |
| Padding | `px-3 py-1` |
| Font | `text-sm shadow-sm transition-colors` |
| Focus | `focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring` |
| Disabled | `disabled:cursor-not-allowed disabled:opacity-50` |
| Placeholder | `placeholder:text-muted-foreground` |

Dropdown menus:

```
fixed z-50 mt-1 w-full min-w-[180px] rounded-lg border border-border/50
bg-popover/90 backdrop-blur-lg p-1 shadow-xl animate-in fade-in zoom-in-95
```

Dropdown options:

| State | Class |
|-------|-------|
| Selected | `bg-primary/10 font-medium text-primary` |
| Unselected | `text-foreground hover:bg-accent` |
| Disabled | `cursor-not-allowed text-muted-foreground/50` |

### 2.5 Tabs

| Orientation | Layout |
|-------------|--------|
| Horizontal | `flex-row` |
| Vertical | `flex-col` |

- Active indicator: `absolute bg-primary/10 rounded-lg transition-all duration-200`, positioned dynamically via JS
- Tab button: `rounded-lg px-3.5 py-2.5 text-sm transition-all duration-200 relative z-10`
- Active label: `font-medium text-primary`
- Inactive label: `text-muted-foreground hover:bg-accent hover:text-foreground`
- Disabled tab: `cursor-not-allowed opacity-40 hover:bg-transparent hover:text-muted-foreground`
- TabContent: `animate-in slide-in-right` on switch, no animation on first mount

### 2.6 Tooltip

- Portal to `document.body`
- Container: `fixed z-[9999] rounded-md border border-border/50 bg-popover/90 backdrop-blur-lg px-2.5 py-1.5 text-xs font-medium shadow-md whitespace-nowrap animate-in zoom-in-95`
- Positioned via `side` with hardcoded offsets
- `pointer-events-none`

### 2.7 Badge

| Variant | Style |
|---------|-------|
| `default` | `border-transparent bg-primary text-primary-foreground shadow` |
| `secondary` | `border-transparent bg-secondary text-secondary-foreground` |
| `destructive` | `border-transparent bg-destructive text-destructive-foreground` |
| `outline` | `text-foreground` (border-only) |

Base: `inline-flex items-center rounded-md border px-2.5 py-0.5 text-xs font-semibold`

### 2.8 Checkbox

- Radix UI `@radix-ui/react-checkbox`
- Size: `h-4 w-4`, `rounded border border-primary/50 bg-background`
- Checked: `data-[state=checked]:bg-primary data-[state=checked]:text-primary-foreground`
- Focus: `focus-visible:ring-2 focus-visible:ring-ring`
- Checkmark: inline SVG, `h-3 w-3`

### 2.9 BatchToolbar

```
fixed bottom-8 left-1/2 z-50 -translate-x-1/2
rounded-xl border bg-card px-5 py-3 shadow-lg shadow-black/10
transition-all duration-200
```

- Visible: `translate-y-0 opacity-100 scale-100`
- Hidden (0 selected): `translate-y-4 opacity-0 scale-95 pointer-events-none`, DOM removed after 200ms
- Count: `text-sm text-muted-foreground`, number `font-semibold text-foreground`
- Action buttons: `rounded-md px-3 py-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground`
- Separator: `h-5 w-px bg-border`

### 2.10 Sidebar

| Element | Class |
|---------|-------|
| Container | `flex w-16 flex-col items-center border-r border-border/50 bg-card/80 backdrop-blur-xl shadow-xl shadow-black/20` |
| Logo | `h-8 w-8 rounded-lg object-cover` |
| Nav icon (default) | `h-11 w-11 rounded-lg text-muted-foreground transition-all duration-200` |
| Nav icon (active) | `bg-primary/10 text-primary` |
| Nav icon (hover) | `hover:bg-accent hover:text-foreground` |
| Indicator bar | `absolute left-0 top-1/2 h-5 w-0.5 -translate-y-1/2 rounded-r-full bg-primary transition-all duration-200` |
| Bottom icons | `h-9 w-9 text-base` |
| Download progress | Clockwise ring around the download icon, with the current batch percentage in the tooltip |
| Count badge | Remaining downloads or running games; hidden at zero, capped at `99+` visually; `rounded-full bg-primary text-primary-foreground tabular-nums ring-1 ring-card` |

### 2.11 PageShell / PageHeader

PageShell:
```
flex min-h-0 flex-1 flex-col animate-in slide-up
```

PageHeader:
```
flex items-center justify-between gap-4
Title: text-2xl font-semibold tracking-tight
Subtitle: text-sm text-muted-foreground
```

Scroll fade mask (optional addition to PageShell):
- `.scroll-fade-mask`: `mask-image: linear-gradient(to bottom, black 95%, transparent 100%)`
- `.scroll-fade-mask-both`: gradient on both top (4%) and bottom (95%)

---

## 3. Animation System

### 3.1 Duration Multiplier

`--anim-duration-multiplier` CSS variable controls all animation speeds. Set to `0` to disable all animations (F8 debug toggle).

### 3.2 Keyframes

| Name | From | To | Usage |
|------|------|----|-------|
| `fadeIn` | `opacity: 0` | `opacity: 1` | `.fade-in` |
| `zoomIn95` | `opacity: 0; scale: 0.95` | `opacity: 1; scale: 1` | `.zoom-in-95` |
| `slideUp` | `opacity: 0; translateY: 8px` | `opacity: 1; translateY: 0` | `.slide-up` |
| `slideUpIn` | `opacity: 0; translateY: 16px` | `opacity: 1; translateY: 0` | `.slide-up-in` |
| `scaleIn` | `opacity: 0; scale: 0.95` | `opacity: 1; scale: 1` | `.scale-in` |
| `slideInRight` | `opacity: 0; translateX: -12px` | `opacity: 1; translateX: 0` | `.slide-in-right` |
| `slideInLeft` | `opacity: 0; translateX: 12px` | `opacity: 1; translateX: 0` | `.slide-in-left` |

### 3.3 Easing

`cubic-bezier(0.16, 1, 0.3, 1)` — Tailwind class: `ease-out-expo`

### 3.4 Animation Patterns by Component

| Component | Animation | Duration |
|-----------|-----------|----------|
| Page enter | `animate-in slide-up` | 150ms |
| TabContent switch | `animate-in slide-in-right` | 150ms |
| Dropdown open | `animate-in fade-in zoom-in-95` | 150ms |
| Dialog open | `animate-in fade-in` (overlay) + `animate-in zoom-in-95` (panel) | 150ms |
| Tooltip | `animate-in zoom-in-95` | 150ms |
| Sidebar indicator | `transition-all duration-200` | 200ms |
| Tabs indicator | `transition-all duration-200` | 200ms |
| Button press | `active:scale-95` | 150ms |
| BatchToolbar | `transition-all duration-200` | 200ms |
| Staggered list | `.anim-stagger > *` — `scaleIn`, delays 0-360ms | 150ms |

### 3.5 Scroll Fade

Used on pages with overflow-y-auto to indicate scrollable content:
- Bottom fade: `.scroll-fade-mask`
- Top + bottom fade: `.scroll-fade-mask-both`

---

## 4. Icon System

### 4.1 Library

FontAwesome 6 Free Solid (`@fortawesome/free-solid-svg-icons`), rendered via `@fortawesome/react-fontawesome`.

### 4.2 Color Rules

| Context | Default Color | Hover Color |
|---------|---------------|-------------|
| Sidebar navigation | `text-muted-foreground` | `text-foreground` |
| Active sidebar | `text-primary` | — |
| Card heading icons | `text-muted-foreground` | — |
| Button icons | Inherit button text color | Inherit button hover color |
| Ghost button icons | `text-muted-foreground` | `text-accent-foreground` |
| Status indicators | Status-specific (emerald, amber, red, blue) | — |

### 4.3 Sizes

| Context | Size Class | Pixel |
|---------|-----------|-------|
| Sidebar nav | `h-5 w-5` | 20px |
| Sidebar bottom | `h-4 w-4` | 16px |
| Button (default) | `h-4 w-4` (via `[&_svg]:size-4`) | 16px |
| Button (sm) | `h-3.5 w-3.5` | 14px |
| Card heading | `h-4 w-4` | 16px |
| Dropdown item | `h-3 w-3` | 12px |
| Checkmark | `h-3 w-3` | 12px |
| Input prefix | `h-3.5 w-3.5` | 14px |

---

## 5. Layout Patterns

### 5.1 App Shell

```
┌─────────────────────────────────┐
│  TitleBar (Windows only)        │  h-9
├──────┬──────────────────────────┤
│      │  Page Content            │
│ S    │  (PageShell)             │
│ i    │  overflow-y-auto         │
│ d    │  animate-in slide-up     │
│ e    │                          │
│ b    │  scroll-fade-mask        │
│ a    │  (optional)              │
│ r    │                          │
│      │                          │
│ w-16 │                          │
└──────┴──────────────────────────┘
```

### 5.2 Page Padding

- Default: `p-8 space-y-6`
- Account/Instance detail: `p-8 space-y-6` with `overflow-y-auto`
- PageShell wraps content: `flex min-h-0 flex-1 flex-col animate-in slide-up`

### 5.3 Dashboard

```
┌──────────────────────────────────┐
│  Instance Card                   │
│        launch button             │
├────────────────┬─────────────────┤
│                │ Account Widget  │
│                │ Announcement    │
│                │ (fixed right)   │
└────────────────┴─────────────────┘
```

- Account widget: `absolute right-8 top-24 w-72`, card style with dropdown
- Announcement card: same right column, card style with backdrop-blur

### 5.4 Detail Pages (AccountDetail, InstanceDetail)

```
┌──────────────────────────────────┐
│ ← Back button (ghost icon)       │
├──────────────────────────────────┤
│ Tabs (horizontal/vertical)       │
│ ┌──────┬───────────────────────┐ │
│ │ Tab1 │ Content               │ │
│ │ Tab2 │ (TabContent)          │ │
│ │ Tab3 │                       │ │
│ │      │  BatchToolbar (fixed) │ │
│ └──────┴───────────────────────┘ │
└──────────────────────────────────┘
```

- `h-screen p-8 space-y-6 overflow-y-auto scroll-fade-mask`
- Back button: ghost icon style, `h-8 w-8`

---

## 6. Interaction States

| State | Visual |
|-------|--------|
| Default | As specified per component |
| Hover | `hover:bg-accent hover:text-foreground` (interactive elements) |
| Active/Pressed | `active:scale-95` (buttons) |
| Focus | `focus-visible:ring-1 focus-visible:ring-ring` (form controls) |
| Selected | `bg-primary/10 text-primary font-medium` (options, tabs) |
| Disabled | `disabled:cursor-not-allowed disabled:opacity-50 pointer-events-none` |
| Loading | `animate-spin` on icon + disabled state |

---

## 7. Dark Mode

- Default: `.dark` class on `<html>`
- Toggle: `darkMode: "class"` in Tailwind config
- No separate `.dark` CSS needed — colors are defined in `:root, .dark` block
- `.light` class overrides for testing (not used in production)

---

## 8. Debug Features (F8)

| Feature | Mechanism |
|---------|-----------|
| Toggle | Press F8 8 times fast, unlocks debug panel |
| Disable animations | Toggle → sets `--anim-duration-multiplier: 0` |
| Show component boundaries | Adds `* { outline: 1px solid rgba(255,0,0,0.3) }` |
| Log overlay | Fixed bottom-right log overlay |
| FPS overlay | `fixed top-3 right-3 z-[9999]` semi-transparent badge, color-coded (red < 30, yellow < 55, green) |

All debug toggles are temporary (reset on page reload).


### 2026-08-30 更新
#### CopyActionIcon（复制成功动画）

- 位置：`src/components/CopyActionIcon.tsx`（应用级组件，非 plugin-ui 包）
- 用途：复制按钮的成功反馈。受控组件，`copied=true` 时图标从 Copy morph 为绿色 Check（`text-emerald-500`），800ms 后自动 morph 回 Copy
- 实现：复用 morphicons 库的 `MorphIcon`（同 `MorphActionIcon`），`spring="snappy" reducedMotion="user"`，零新增依赖
- 用法示例（Connect.tsx 联机页）：

```tsx
const [copiedKey, setCopiedKey] = useState<'roomCode' | 'server' | null>(null)
const copiedTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
const copy = (key: 'roomCode' | 'server', text: string) => {
  navigator.clipboard.writeText(text)
  setCopiedKey(key)
  if (copiedTimer.current) clearTimeout(copiedTimer.current)
  copiedTimer.current = setTimeout(() => setCopiedKey(null), 800)
}
<Button size="sm" variant="ghost" onClick={() => status.roomCode && copy('roomCode', status.roomCode)}>
  <CopyActionIcon copied={copiedKey === 'roomCode'} />
</Button>
```

- 成功态颜色使用状态语义色 emerald（同 modrinth badge 惯例），区别于按钮默认继承色
