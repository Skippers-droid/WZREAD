# WZRead themes

## Theme files

Theme packs are CSS and UI only. Required fields: `name` and `folder`. Optional fields include `dark_mode`, `description`, `level` (`basic`, `custom`, `high`), `style`, `colors`, `typography`, `shadows` and `components`. `frames` and any JavaScript are not supported and are ignored.

Theme CSS may reference files inside the same pack only. External URLs and `@import` are rejected.

## Where packs are served

The desktop app serves active packs through the `theme://` scheme (or `http://theme.localhost` on Windows and Android). `wzread-server` serves them over HTTP at `/theme/<folder>/<path>` with the same path checks, a sandboxed CSP and `Cache-Control: no-store`. The UI picks the right base automatically.

## CSS variables

The app publishes shared variables on `:root` so themes and custom CSS can match the current palette:

`--wz-primary`, `--wz-primary-light`, `--wz-primary-dark`, `--wz-secondary`, `--wz-error`, `--wz-warning`, `--wz-info`, `--wz-success`, `--wz-background`, `--wz-surface`, `--wz-text`, `--wz-text-secondary`, `--wz-text-disabled`, `--wz-divider`, `--wz-font-family`, `--wz-heading-font-family`, `--wz-radius`, `--wz-spacing`.

## Importing a zip pack

Theme packs can be imported as a zip through the `import_theme_pack` command with `dir`, `folder` and base64 `data`. The importer rejects packs over 16 MB, more than 256 files, files over 8 MB, symlinks, absolute paths and any path that escapes the pack folder.
