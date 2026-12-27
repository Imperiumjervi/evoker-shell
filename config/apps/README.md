# Apps tematizadas de Evoker Shell (opt-in y aislamiento multi-shell)

Integraciones 100 % opcionales y reversibles ligadas a `~/.cache/evoker/palette.json` que **nunca rompen otra shell (`iNiR`, Noctalia, etc.)** cuando Evoker está apagado:

- **CLI / TUI aislados (`rmpc`, `fastfetch`, `yazi`, `lazygit`, `nvim`, `fish`, `evoker-kitty`)**:
  - Sus temas viven exclusivamente bajo `~/.config/evoker/` y `~/.local/state/evoker/themes/`.
  - Todos los wrappers verifican el socket/PID vivo de Evoker (`$XDG_RUNTIME_DIR/evoker/ipc.sock` + `pid`) o la bandera de sesión `$XDG_STATE_HOME/evoker/theme-active`. Si Evoker NO está en ejecución, delegan directamente al binario normal respetando el tema activo de tu otra shell.
- **GUI y configuraciones compartidas (`vesktop`, `spicetify`, `GTK 3/4`, `btop`, `kitty`/`foot`/`alacritty`)**:
  - Guardan respaldos de una sola vez en `~/.local/state/evoker/backups/apps/`.
  - `evoker apps suspend` (invocado automáticamente al salir de Evoker y en `config/niri-shell-switcher-evoker.fish`) restaura todos los respaldos conservando tus marcadores opt-in.
  - `evoker apps resume` (invocado automáticamente al volver a iniciar Evoker) reaplica únicamente las apps que dejaste activadas.

## Detalle por app

1. **`rmpc`** (`~/.config/evoker/rmpc/` + `~/.local/bin/evoker-rmpc`):
   - Replica el layout TUI de `inir-hub` con bordes dobles por defecto: columna izquierda (`AlbumArt`, metadatos + total de cola, `Lyrics`) y columna derecha (`ProgressBar` punteada con tiempo/bitrate/`[R z c 1]`, barra de 7 pestañas `Queue`/`Directories`/`Artists`/`Album Artists`/`Albums`/`Playlists`/`Search`, tabla con selección resaltada y scroll, y visualizador `cava` en Braille).
   - 100 % personalizable en `~/.config/evoker/rmpc/user.json` (`layout`, `borders`, `progress`, `cava_shape`, `cava_color`, `cava_symbols`, `dirs`, `selection`, `mpd_address`, `lyrics_dir`, `cava_fifo`), sin rutas ni colores fijos.
2. **`fastfetch`** (`~/.config/evoker/fastfetch/` + `~/.local/bin/evoker-fastfetch`):
   - **No destructivo:** si ya tienes `~/.config/fastfetch/config.jsonc`, conserva tu estructura, logo, módulos e íconos intactos y adapta únicamente los colores internos desde `palette.json` en el archivo aislado de Evoker.
   - Si no existe `config.jsonc` global (o defines `"preserve_user_config": false` en `user.json`), genera el perfil minimalista con logo automático de tu distribución.
3. **`yazi`** (`~/.config/evoker/yazi/` + `~/.local/bin/evoker-yazi`):
   - Tema ligero en `~/.config/evoker/yazi/theme.toml` con enlaces simbólicos a tu `yazi.toml`, `keymap.toml`, `init.lua` y `plugins` del usuario, sin tocar jamás `~/.config/yazi/theme.toml`.
4. **`lazy.nvim` / LazyVim** (`~/.config/nvim/colors/evoker.lua` + `~/.config/nvim/lua/plugins/evoker.lua`):
   - Colorscheme dinámico + `lualine` + watcher `vim.uv.new_fs_event` activo únicamente cuando Evoker está corriendo.
5. **`fish` & terminales (`kitty`/`foot`/`alacritty`)**:
   - Tema `fish` aislado en `~/.config/evoker/fish/evoker-theme.fish` (`set -g` solamente, nunca `set -U`), leyendo `~/.local/state/evoker/themes/fish/palette.fish` y `terminals/sequences.txt`.
   - Wrapper aislado `evoker-kitty` que inyecta `~/.local/state/evoker/themes/terminals/kitty.conf` únicamente con Evoker activo.
6. **`Vesktop` & `Spicetify` + `GTK 3/4`**:
   - CSS limpio y ligero sin selectores universales `*` ni `backdrop-filter` pesados (óptimo para Intel N100), con respaldo y restauración automática al cambiar de shell.

## Comandos de sesión CLI

```fish
evoker apps status   # ver apps habilitadas y estado de sesión
evoker apps resume   # activar bandera y reaplicar apps habilitadas
evoker apps suspend  # restaurar respaldos al salir o cambiar de shell
evoker apps sync     # regenerar temas aislados desde palette.json
```

## Uso desde la interfaz de Evoker

Abre **Ajustes → `1:GENERAL` → `Apps tematizadas`** o `:apps` en el launcher (`evoker ctl apps`).
