# Themes

WZREAD themes can be plain JSON themes or folder packs with CSS and, at the
highest level, scripted frames.

## Levels

The `level` field in `theme.json` selects what a theme may do. Missing means
`basic`.

| Level | Can do | JavaScript |
|---|---|---|
| `basic` | JSON colors, shadows, typography and component overrides. Unchanged from old themes. | No |
| `custom` | Everything in basic, plus a `style.css`, pack assets (images, fonts) and layout overrides through the documented `data-ui` attributes. | No |
| `high` | Everything in custom, plus interactive frames (sandboxed iframes) with a small `postMessage` API. | Yes, only in sandboxed iframes |

## Pack layout

```
my-theme/
  theme.json
  style.css
  assets/
  ui/
    index.html
    main.js
```

```json
{
  "name": "Sakura",
  "folder": "sakura",
  "apiVersion": 1,
  "level": "high",
  "dark_mode": true,
  "style": "style.css",
  "permissions": ["library.read"],
  "frames": [{ "slot": "app.background", "entry": "ui/index.html" }]
}
```

### theme.json fields

| Field | Type | Notes |
|---|---|---|
| `name`, `folder` | string | Folder must match the pack directory name. |
| `apiVersion` | number | `1` is the only supported value. |
| `level` | string | `basic`, `custom` or `high`. |
| `dark_mode` | bool | Same meaning as existing themes. |
| `colors`, `shadows`, `typography`, `components` | object | Same shape as `basic` themes. CSS values may only use `url()` pointing inside the pack. |
| `style` | string | Relative path to a CSS file (max 256 KB, no `.` or `..` segments). Ignored for `basic`. |
| `permissions` | string[] | Only `library.read`, `navigation.open`, `storage` are allowed. |
| `frames` | `{slot, entry}[]` | `high` level only. `entry` is a relative HTML path inside the pack (max 2 MB). |

Manifest limits: `theme.json` max 64 KB. Referenced files must resolve inside
the pack folder; symlinks that escape it, absolute paths and `..` are rejected.

## Where packs live

Settings -> Themes shows the custom theme folder. Put each pack as a folder
inside it. On Android folder packs are disabled until folder access is
implemented there.

## How styles are applied

- `style.css` is fetched from the `theme://` protocol and injected in one
  `<style id="theme-pack">` element after the app styles.
- `@import` is rejected and any `url()` that resolves outside the pack is
  removed. Relative URLs are rewritten to the pack origin, so
  `url(assets/bg.png)` works.
- The same URL check runs on CSS values inside JSON overrides
  (`components`, `typography`, `shadows`).
- Switching themes replaces the style element; switching to a basic theme
  removes it and deactivates the pack.

## Data attributes

Custom-level CSS can target stable `data-ui` attributes:

| Attribute | Element |
|---|---|
| `app.shell` | Root app container |
| `app.frame` | Sidebar + main row |
| `app.main` | Main scrolling area |
| `nav.sidebar` | Desktop navigation drawer |
| `nav.mobile` | Mobile bottom navigation |
| `nav.item.home`, `nav.item.browse`, `nav.item.settings`, `nav.item.theme-tab` | Navigation buttons |
| `library.header` | Home screen header area |
| `library.grid` | Home library/comic grid |
| `comic.card` | Shared comic card |
| `page.details` | Comic details page |
| `page.reader` | Reader page |
| `page.settings` | Settings page |
| `page.theme-tab` | Full-page theme tab |
| `theme.slot.<name>` | Slot wrapper for a theme frame |
| `theme.frame` | A theme iframe |

## Frame slots (`high` level)

| Slot | Placement | Pointer events |
|---|---|---|
| `app.background` | Fixed full-window, behind the app | none |
| `app.overlay` | Fixed full-window, above the app | none |
| `sidebar.bottom` | Bottom of the desktop sidebar | normal |
| `library.header` | Top of the home screen | normal |
| `comic.details.bottom` | Below the details panel | normal |
| `tab` | Full page, opened from a sidebar entry (`/theme-tab/<index>`) | normal |

Frames render as `<iframe sandbox="allow-scripts">` with no
`allow-same-origin`, so their origin is opaque: they cannot touch the parent
DOM, cookies or storage.

### Frame CSP

Every response from the `theme://` protocol carries a path-scoped CSP:
`script-src` and friends only allow the pack origin, and `connect-src 'none'`
blocks network access. The app's own CSP adds only the pack origin to
`frame-src` (and image/font/media sources for pack assets). The frame's HTML
also gets a matching `<meta http-equiv="Content-Security-Policy">` injected at
serve time.

## Frame message API

Frames talk to the host with `window.parent.postMessage`:

```js
window.parent.postMessage(
  { wzreadTheme: true, id: 1, method: 'library.read', params: {} },
  '*',
);
```

The host checks `event.source`, message shape, rate limit (20 messages per
second) and permissions, then replies:

```js
window.addEventListener('message', (event) => {
  if (event.data?.wzreadTheme !== true || event.data.id !== 1) return;
  console.log(event.data.result, event.data.error);
});
```

| Method | Permission | Params | Result |
|---|---|---|---|
| `theme.get` | none | none | `{name, folder, level, darkMode, permissions}` |
| `library.read` | `library.read` | none | `{comics, history}` counts |
| `navigation.open` | `navigation.open` | `{path: "/settings"}` | `true` (app-internal routes only) |
| `storage.get` | `storage` | `{key}` | string or null |
| `storage.set` | `storage` | `{key, value}` | `true` or `false` |

Pack storage is namespaced per pack and capped at 64 KB total. Frames never
get the server token, Tauri `invoke`, file paths or the main DOM.

## Enabling a high-level theme

When a `high` theme is selected for the first time, WZREAD lists its
permissions and asks before enabling. If a pack later adds permissions, it
asks again.

## Safe mode

Start WZREAD with `--safe-mode` (or set `WZREAD_SAFE_MODE=1`) to disable all
theme packs: only basic JSON themes load, the pack style is removed and no
frames run. In the desktop app you can also launch with safe mode forced by
the environment variable.