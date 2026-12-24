# Apps tematizadas de Evoker Shell (opt-in)

Integraciones 100 % opcionales y reversibles ligadas a `~/.cache/evoker/palette.json` que **nunca sobrescriben tu configuración global** sin respaldo y se activan **solo cuando Evoker Shell está activo**:

1. **`rmpc`** (`~/.config/evoker/rmpc/`):
   - Tema dinámico `themes/evoker.ron` regenerado en cada cambio de wallpaper/paleta por `render-themes.py`.
   - Wrapper `evoker-rmpc` que usa `~/.config/evoker/rmpc/config.ron` únicamente con Evoker activo.
2. **`lazy.nvim` / LazyVim** (`~/.config/nvim/colors/evoker.lua` + `~/.config/nvim/lua/plugins/evoker.lua`):
   - Colorscheme dinámico (oscuro y claro) ligado directamente a `~/.cache/evoker/palette.json`.
   - Watcher nativo `vim.uv.new_fs_event` (0 polling) para recargar colores y `lualine` al vuelo.
   - Se activa únicamente cuando Evoker está corriendo (o forzando `vim.g.evoker_force = true`).
3. **`fastfetch`** (`~/.config/evoker/fastfetch/`):
   - Usa **solo el logo automático de tu distribución** (`logo_type: "auto"`), coloreado con `accent1`/`accent2` de tu paleta viva.
   - **Customizable sin perder el tema:** edita `~/.config/evoker/fastfetch/user.json` (`logo_type`, `logo_source`, `separator`, `key_width`, `padding`, `modules`) y `render-themes.py` respeta tus ajustes en cada recarga.
   - Wrapper `evoker-fastfetch` activo únicamente cuando Evoker está corriendo; fuera de Evoker ejecuta tu `fastfetch` normal intacto.

## Uso desde la interfaz de Evoker (ventana dedicada)

Abre **Ajustes → `1:GENERAL` → `Apps tematizadas`** o el menú rápido **`PANEL` → `Apps tematizadas`** (también `:apps` en el launcher o `evoker ctl apps`). En la ventana **`[ APPS TEMATIZADAS ]`** puedes activar o desactivar con 1 clic (con respaldo automático y sincronización viva con `palette.json`):

- **`Fastfetch`** (solo logo de distro, editable en `user.json`) + selector rápido **`AUTO` / `SMALL`**
- **`LazyVim / Neovim`** (`colors/evoker.lua` + `lualine` + watcher `vim.uv.new_fs_event`)
- **`rmpc`** (cliente MPD TUI aislado · `evoker-rmpc`)
- **`Lazygit`** (Git TUI aislado · `evoker-lazygit`)
- **`Yazi`** (gestor de archivos TUI aislado · `evoker-yazi`)
- **`btop`** (monitor TUI cuadrado · `evoker.theme`)
- **`Terminales`** (`Foot`, `Kitty` y `Alacritty`)
- **`GTK 3 & 4`** (`gtk.css` TUI cuadrado)
- **`Vesktop / Spicetify`** (Discord y Spotify TUI)

## Instalación / desinstalación por CLI

```sh
sh scripts/install-apps.sh --all         # instala las 3 apps (opt-in)
sh scripts/install-apps.sh --fastfetch   # solo fastfetch
sh scripts/install-apps.sh --nvim        # solo lazy.nvim / Neovim
sh scripts/install-apps.sh --rmpc        # solo rmpc
sh scripts/install-apps.sh --status      # ver estado actual
sh scripts/install-apps.sh --uninstall   # revertir limpiamente y restaurar respaldos
```
