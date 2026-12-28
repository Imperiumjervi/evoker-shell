<p align="center">
  <img src="assets/branding/hero-evoker-bw.png" alt="Evoker Shell — Shell de escritorio TUI nativo en Rust para Wayland y Niri" width="100%">
</p>

<h1 align="center">Evoker Shell</h1>

<p align="center">
  <strong>Shell de escritorio Wayland nativo en Rust para <a href="https://github.com/YaLTeR/niri">Niri</a> — estética TUI nítida, paletas adaptativas WCAG AA y ~19 MiB en reposo.</strong>
</p>

<p align="center">
  <a href="https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.3.1"><img src="https://img.shields.io/badge/release-v0.3.1-F2F2F2?style=flat-square&labelColor=0A0A0A" alt="Release v0.3.1"></a>
  <img src="https://img.shields.io/badge/binario-8.31%20MiB%20(8.71%20MB)-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="Binario 8.31 MiB">
  <img src="https://img.shields.io/badge/RSS%20reposo-19.0%20MiB-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="RSS reposo 19.0 MiB">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencia-GPL--3.0--only-8A8A8A?style=flat-square&labelColor=0A0A0A" alt="Licencia GPL-3.0-only"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <strong>Español</strong> · <a href="https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.3.1">Descargar v0.3.1</a> · <a href="docs/README.md">Documentación</a> · <a href="AGENTS.md">AGENTS.md</a> · <a href="config/config.example.toml">Referencia de configuración</a>
</p>

https://github.com/user-attachments/assets/1c8a80bc-e7f4-4a51-9b01-ef1eace3cac4

---

## Aspectos destacados

- **Shell de escritorio core 100 % en Rust (sin QML, sin Electron, sin webviews):** todo el shell Wayland renderiza directamente sobre memoria compartida BGRA en un único binario de `8.31 MiB` (`8.71 MB`). *(Nota: el tema opcional de inicio de sesión SDDM en `scripts/install-sddm.sh` se implementa por separado con QtQuick fuera del shell de escritorio.)*
- **8 layouts de barra y zonas libres de módulos:** alterna entre `edge`, `floating`, `compact`, `top_only`, `bottom_only`, `left_rail`, `right_rail` y `custom` en estilos `classic` o `modern`, ubicando cualquiera de los 11 módulos en `left` / `center` / `right` (o `top` / `center` / `bottom` en barras laterales), con presets guardados automáticamente por layout.
- **Paletas adaptativas WCAG AA y perfiles visuales (`Rice Profiles`):** extrae paletas oscuras, claras, vívidas, amplias, neón o monocromas desde tu fondo de pantalla con contraste garantizado. Guarda, aplica y comparte configuraciones desde `8: PROFILES` o `evoker profile` (`.toml` / `.evoker-rice.tar.gz`) sin exportar nunca claves API ni rutas personales.
- **Suite de escritorio completa en un solo daemon:** galería interactiva de fondos (`ALL / IMAGES / GIFS / LIVE / ★ FAV`), lanzador de apps/ASCII/portapapeles, Quick Panel (Wi-Fi, Bluetooth, DND, Caffeine, Night Light, perfiles de energía), OSD, calendario + clima, reproductor MPRIS + letras sincronizadas `.lrc`, pantalla de bloqueo PAM, capturas/grabación, gestores de monitores/atajos y 11 widgets arrastrables de escritorio.
- **12 idiomas integrados:** detección automática del idioma del sistema en `es`, `en`, `pt`, `fr`, `de`, `it`, `ru`, `pl`, `nl`, `tr`, `ja` y `zh`.
- **11 integraciones de temas opt-in reversibles:** sincroniza la paleta viva con Fastfetch, Neovim/LazyVim, rmpc, Lazygit, Yazi, btop, Foot/Kitty/Alacritty, GTK 3/4, Vesktop/Spicetify, Obsidian y navegadores Gecko/Chromium/Brave — todas desactivadas por defecto y con respaldo automático de una sola vez.

### Novedades en `main` (posteriores a `v0.3.1`, sin publicar)

> Estas funciones ya están fusionadas en `main` y **no** forman parte de los binarios de `v0.3.1`; compila desde `main` para probarlas. Settings ahora tiene 9 pestañas (`1–9`; las capturas de abajo muestran el diseño de 8 pestañas de `v0.3`).

- **Chrome TUI unificado (`[tui]`):** 8 estilos de marco, 5 de título, separación entre paneles, mini-previews en vivo en `6: EFFECTS` y controles TUI de barra (modo de apariencia, separadores, medidores, estilo de workspaces y visibilidad `on_hover` con histéresis) aplicados a Settings, popups, widgets, overlays y apps tematizadas.
- **Greeter TUI nativo (activo por defecto):** greeter fullscreen Pac-Man / Snake / minimal (`[greeter].enabled = true`), IPC con `evoker ctl greeter` y vista previa en `6: EFFECTS`.
- **Micrófono y privacidad:** volumen/mute del micrófono y selectores de entrada/salida en el popup de audio y `7: SYSTEM`, más chips de privacidad `MIC` / `CAM` en las barras.
- **Historial de notificaciones:** historial en memoria (50 entradas) en un popup TUI anclado, con copia, descarte, `[CLEAR ALL]` y `evoker ctl notifications history`. Los popups ahora se anclan bajo el módulo de barra que los abrió.
- **Calculadora del launcher:** escribe `= <expr>` en el launcher para evaluar y copiar el resultado.
- **Módulos custom de barra:** `[[bars.custom_modules]]` por script (hasta 16, con intervalo de sondeo configurable).
- **Modo gaming:** `evoker ctl gaming [on|off|toggle|status]` — DND, widgets ocultos, live wallpaper en pausa y perfil de energía `performance` (cada uno configurable en `[gaming]`).
- **Visualizador `cava` (opt-in):** visualizador Unicode de audio, también disponible dentro de la barra; `cava` solo corre mientras hay reproducción.
- **Agente Polkit TUI (opt-in):** `evoker polkit-agent` / `[system].polkit_agent = true`, diálogo de autenticación TUI nativo.
- **`9: EXTRAS`:** gestiona componentes opcionales (`rmpc` + `on_song_change`, SDDM, Spotify/Spicetify, fastfetch, lazy.nvim, bundle Apps TUI) desde Settings.

---

## Galería visual

### Layouts y estilos de barra (Monocromo)

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/bar-floating.jpg" alt="Barra floating modern">
      <p align="center"><sub><strong>Floating · Modern</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/bar-edge.jpg" alt="Barra edge modern">
      <p align="center"><sub><strong>Edge · Modern</strong></sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/bar-left-rail.jpg" alt="Barra lateral izquierda">
      <p align="center"><sub><strong>Left Rail · Vertical compacto</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/bar-compact.jpg" alt="Barra compacta clásica">
      <p align="center"><sub><strong>Compact · Classic con celdas</strong></sub></p>
    </td>
  </tr>
</table>

### Ajustes v0.3, zonas libres y perfiles

<table>
  <tr>
    <td width="33.3%">
      <img src="assets/preview/v0.3/bw/settings-1-general.jpg" alt="Ajustes 1: GENERAL">
      <p align="center"><sub><strong>1: GENERAL</strong> (Barra lateral: pestañas 1–8 en v0.3, 1–9 en main)</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/v0.3/bw/settings-2-bars.jpg" alt="Ajustes 2: BARS">
      <p align="center"><sub><strong>2: BARS</strong> (Zonas libres y presets)</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/v0.3/bw/settings-8-profiles.jpg" alt="Ajustes 8: PROFILES">
      <p align="center"><sub><strong>8: PROFILES</strong> (Guardar / Exportar / Aplicar)</sub></p>
    </td>
  </tr>
</table>

### Galería de fondos y widgets de escritorio

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/gallery-filters.jpg" alt="Galería con filtros y favoritos">
      <p align="center"><sub><strong>Galería de fondos</strong> (<code>ALL / IMAGES / GIFS / LIVE / ★ FAV</code>)</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/widgets-music-lyrics.jpg" alt="Widgets de música y letras">
      <p align="center"><sub><strong>Widgets de escritorio</strong> (<code>[ MUSIC ]</code> 48×48 + <code>[ LYRICS ]</code> sincronizadas)</sub></p>
    </td>
  </tr>
</table>

### Lanzador, menú de energía y consumo real

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/launcher-apps.jpg" alt="Lanzador pestaña APPS">
      <p align="center"><sub><strong>Lanzador · APPS</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/launcher-clip.jpg" alt="Lanzador pestaña ASCII">
      <p align="center"><sub><strong>Lanzador · ASCII / CLIP</strong></sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/power-menu.jpg" alt="Menú de energía y sesión">
      <p align="center"><sub><strong>Menú de energía y sesión</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/metrics-btop-v03.jpg" alt="btop mostrando memoria en reposo de evoker">
      <p align="center"><sub><strong>Consumo en vivo (<code>btop</code>)</strong> — reposo limpio tras inicio (<code>23M</code> junto a Niri)</sub></p>
    </td>
  </tr>
</table>

### Paletas adaptativas (extracción automática de color)

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/palettes/palette-1.jpg" alt="Paleta adaptada azul eléctrico">
      <p align="center"><sub><strong>Azul eléctrico · Oscuro vívido</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/palettes/palette-2.jpg" alt="Paleta adaptada rojo carmesí">
      <p align="center"><sub><strong>Rojo carmesí · Oscuro vívido</strong></sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/palettes/palette-3.jpg" alt="Paleta adaptada cian esmeralda">
      <p align="center"><sub><strong>Cian y esmeralda · Oscuro vívido</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/palettes/palette-4.jpg" alt="Paleta adaptada ámbar modo claro">
      <p align="center"><sub><strong>Ámbar cálido · Modo claro</strong></sub></p>
    </td>
  </tr>
</table>

### Temas de apps opt-in y SDDM

Cada integración se activa y desactiva en vivo desde **`[ THEMED APPS ]`** (`evoker ctl apps`) bajo una regla estricta de **aislamiento multi-shell**: una app aplica el tema de Evoker **únicamente mientras Evoker Shell está en ejecución Y su toggle está en `[ON]`**. Los temas CLI/TUI viven aislados en rutas propias (`~/.config/evoker/`, `~/.local/state/evoker/themes/`), mientras que las apps GUI y terminales guardan respaldos de una sola vez en `~/.local/state/evoker/backups/apps/` y se restauran automáticamente al cerrar Evoker o cambiar de shell (`evoker apps suspend` / `resume`), respetando al 100 % los temas de `iNiR` u otra shell cuando Evoker está apagado.

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/themed-apps-modal.jpg" alt="Panel THEMED APPS de Evoker">
      <p align="center"><sub><strong>Panel <code>[ THEMED APPS ]</code></strong> — toggles <code>[ON]</code>/<code>[OFF]</code> en vivo con respaldos reversibles</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/sddm-evoker.jpg" alt="Tema SDDM TUI de Evoker por LTAR">
      <p align="center"><sub><strong>Tema SDDM TUI</strong> (<code>scripts/install-sddm.sh</code>) — autoría de <strong>LTAR</strong></sub></p>
    </td>
  </tr>
</table>

<p align="center">
  <img src="assets/preview/v0.3/apps/rmpc-custom.jpg" alt="rmpc con bordes dobles, portada, letras sincronizadas, 7 pestañas y cava Braille" width="100%">
  <br><sub><strong><code>rmpc</code> personalizado</strong> — layout con bordes dobles (portada, metadatos, letras sincronizadas, 7 pestañas, barra punteada y <code>cava</code> en Braille), editable desde <code>~/.config/evoker/rmpc/user.json</code> (<code>layout</code>, <code>borders</code>, <code>progress</code>, <code>cava</code>, <code>selection</code>)</sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/kitty-fastfetch-btop.jpg" alt="Kitty con Fastfetch no destructivo y btop">
      <p align="center"><sub><strong>Suite de terminal · Kitty, Fastfetch y btop</strong> — colores internos no destructivos en Fastfetch + btop <code>r = 0</code></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/nvim-yazi.jpg" alt="Neovim evoker edition y Yazi aislado">
      <p align="center"><sub><strong>Suite de terminal · Neovim y Yazi</strong> — cambio en vivo vía <code>SIGUSR1</code> + Yazi aislado conservando tu config</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/vesktop-themed.jpg" alt="Vesktop Discord con tema TUI de Evoker">
      <p align="center"><sub><strong>Apps de escritorio · Vesktop (Discord)</strong> — CSS TUI ligero sin blur y con restauración automática</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/spicetify-themed.jpg" alt="Spotify Spicetify con tema EvokerTUI">
      <p align="center"><sub><strong>Apps de escritorio · Spicetify (Spotify)</strong> — <code>EvokerTUI</code> ligado a <code>palette.json</code> y reversible al cambiar de shell</sub></p>
    </td>
  </tr>
</table>

---

## Ingeniería y rendimiento

- **Hardware y entorno exacto medido:**
  - **SO / Kernel:** `CachyOS` (`Linux 7.4.0-6-cachyos`)
  - **CPU:** `Intel(R) N100` (4 núcleos)
  - **Compositor / Monitor:** `niri 26.04 (v26.04-modified)` · 1 salida `eDP-1` (`1366×768@60.004Hz`, escala `1.0`)
  - **Compilador:** `rustc 1.101.0` (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`)
  - **Módulos activos durante [`scripts/measure-rss.sh`](scripts/measure-rss.sh):** sesión Niri anidada con barras por defecto `edge` + `classic` (`workspaces`, `apps`, `clock`, `battery`, `tray`, `power_profile`, `power`, `launcher`, `metrics`, `volume`), `metrics_mode = "off"`, `widgets.enabled = []`, opacidad 100 % (sin blur).

| Métrica | Resultado medido (`Intel N100`) | Cómo reproducirlo |
|---|---|---|
| **Tamaño del binario release** | **`8.31 MiB`** (`8.71 MB` / `8,710,584 B`) | `cargo build --release -p evoker` |
| **Reposo 60 s (`evoker daemon`)** | **`19.0 MiB` RSS / `11.9 MiB` PSS** (`0 kB` delta estable, `5` vol / `0` invol ctx switches) | `sh scripts/measure-rss.sh` |
| **Pico en galería (preview + thumbs)** | **`38.7 MiB` RSS / `29.9 MiB` PSS** | `sh scripts/measure-rss.sh` |
| **Post-galería (10 s tras cerrar)** | **`27.7 MiB` RSS / `20.1 MiB` PSS** | `sh scripts/measure-rss.sh` |

> **CI vs. hardware real:** el CI de GitHub Actions verifica presupuestos internos mediante tests unitarios deterministas y valida la sintaxis de [`scripts/measure-rss.sh`](scripts/measure-rss.sh) con `sh -n` y `shellcheck`. Las cifras de RSS/PSS reales anteriores se miden en hardware real dentro de una sesión Niri activa.

### Live Wallpapers: reproducción activa vs. pausa inteligente

- **Reproducción activa (muestra real de 10 s en `Intel N100`, `assets/preview/v0.3/demo-v0.3.mp4` `1366×768` H.264, `live_fps = 15`, `live_scale_pct = 75`, `live_backend = "builtin"`):**
  - Daemon `evoker`: **`1.1 %` CPU**, **`70.9 MiB` RSS** (incluye el ring SHM doble activo).
  - Proceso hijo `ffmpeg` (decodificación a 1 hilo): **`18.1–24.7 %` CPU** (media **`21.3 %`**), **`107.9–110.4 MiB` RSS**.
  - Backend opcional `mpvpaper`: preferido automáticamente si `mpvpaper` está en `PATH` (`live_backend = "auto"`), delegando la reproducción a un **proceso aparte fuera del RSS de `evoker`**. *(No instalado en el equipo de pruebas, por lo que no se publican cifras de `mpvpaper`.)*
- **Comportamiento pausado (`SIGSTOP`):** congela el proceso hijo a **`0 %` CPU** cuando una ventana cubre el monitor (`live_pause_mode = "maximized_or_fullscreen"` o `"any_window"`), se bloquea la sesión, se apaga la pantalla (DPMS), hay `60 s` de inactividad o la batería baja a `<= 20 %`.

---

## Instalación

### 1. Release estable (`v0.3.1` — Recomendado)

Descarga el binario precompilado y verifica su firma SHA-256 (`fish`):

```fish
set -l tag v0.3.1
set -l base "https://github.com/Imperiumjervi/evoker-shell/releases/download/$tag"
mkdir -p /tmp/evoker-install; and cd /tmp/evoker-install
curl -fsSLO "$base/evoker-$tag-linux-x86_64.tar.gz"
curl -fsSLO "$base/SHA256SUMS.txt"
sha256sum -c --ignore-missing SHA256SUMS.txt
tar -xzf "evoker-$tag-linux-x86_64.tar.gz"
install -Dm755 "evoker-$tag-linux-x86_64/evoker" "$HOME/.local/bin/evoker"
evoker --version
```

### 2. Compilar desde código fuente

> **Nota:** usa el tag `v0.3.1` para la release estable exacta; `main` incluye cambios de desarrollo posteriores a la release.

```fish
git clone https://github.com/Imperiumjervi/evoker-shell.git
cd evoker-shell
git checkout v0.3.1   # omite esta línea para compilar main en desarrollo
sh scripts/install.sh --install-deps --setup-niri
```

Para desinstalar limpiamente a nivel de usuario:
- Primero desactiva las apps tematizadas activas desde `evoker ctl apps` → **`DISABLE ALL`** para restaurar todos los respaldos.
- Luego ejecuta `fish scripts/uninstall.fish` (añade `--purge-config` para borrar también `~/.config/evoker/`) o `sh scripts/uninstall.sh`.

---

## Compatibilidad, temas de apps y privacidad

<details>
<summary><strong>Compatibilidad y requisitos (Distros, Rust MSRV, PAM, protocolos Wayland y dependencias)</strong></summary>

- **Distribuciones:**
  - **Probado en hardware real:** Arch Linux / CachyOS (`pacman`).
  - **Soportado por `scripts/install.sh --install-deps`:** Arch/CachyOS (`pacman`), Gentoo (`emerge`), Fedora (`dnf`), Debian/Ubuntu (`apt-get`) y **Void Linux** (`xbps-install`).
- **Rust MSRV:** `1.85.0` (requerido por `edition = "2024"`).
- **Dependencias de compilación:** `pkg-config`/`pkgconf`, cabeceras de `libpam`, `libwayland` y `libxkbcommon`, y cabeceras de `libpulse` (opcional si se compila con `--no-default-features`).
- **Requisitos de ejecución:** compositor `niri` (`NIRI_SOCKET`), `libpam` (`/etc/pam.d/evoker` o fallback automático a `/etc/pam.d/login`), D-Bus (sesión y sistema) y una fuente monoespaciada (`JetBrains Mono` recomendada).
- **Protocolos Wayland consumidos:**
  - *Obligatorios:* `wl_compositor`, `wl_shm`, `wl_output`, `wl_seat`, `wl_data_device_manager`, `zwlr_layer_shell_v1`.
  - *Opcionales (degradan limpiamente):* `ext_session_lock_manager_v1` (bloqueo PAM), `zwlr_gamma_control_manager_v1` (Night Light nativo), `wp_fractional_scale_manager_v1` + `wp_viewporter`, `ext_data_control_manager_v1` / `zwlr_data_control_manager_v1` (historial de portapapeles), `zwp_relative_pointer_manager_v1` (arrastre suave de widgets), `ext_idle_notifier_v1` (pausa de live wallpapers tras 60 s de inactividad).
- **Dependencias opcionales y degradación:**
  - `pipewire-pulse` / `libpulse`: control de volumen (`VOL --` si falta).
  - `brightnessctl`: ajuste de brillo (la lectura sysfs funciona sin él; se oculta si no hay hardware backlight).
  - `mpvpaper`: backend GPU opcional para live wallpapers (fallback automático a `ffmpeg`).
  - `ffmpeg`: live wallpapers integrados, posters y remux `.mp4` (wallpapers estáticos intactos).
  - `wf-recorder` + `pactl`: grabación de pantalla y captura de audio del sistema.
  - `swayidle`: temporizadores de bloqueo/DPMS/suspensión (el bloqueo manual `evoker ctl lock` sigue funcionando).
  - `power-profiles-daemon`: selector de perfiles de energía (`PWR`/`BAL`/`PRF`).
  - `tar` / `sha256sum`: exportación/importación `.evoker-rice.tar.gz` y `evoker update`.

</details>

<details>
<summary><strong>11 integraciones de temas opt-in (Rust puro, respaldos reversibles)</strong></summary>

Gestionadas desde `evoker ctl apps` (todas desactivadas por defecto). Los respaldos de una sola vez se guardan en `~/.local/state/evoker/backups/apps/`. **Antes de desinstalar Evoker, pulsa `DISABLE ALL` en `evoker ctl apps` para restaurar cada configuración modificada.**

| # | App | Archivos gestionados | Comportamiento al restaurar |
|---|---|---|---|
| 1 | **Fastfetch** | `~/.config/evoker/fastfetch/{config.jsonc,user.json}`, `~/.local/bin/evoker-fastfetch` (adapta de forma no destructiva solo los colores de tu `~/.config/fastfetch/config.jsonc`) | Elimina marcador, wrapper y `config.jsonc` (conserva `user.json` y tu config global) |
| 2 | **Neovim / LazyVim** | `~/.local/state/evoker/apps/nvim` + recarga viva `SIGUSR1` (respeta `lua/config/theme.lua` modular; en LazyVim respalda e instala `colors/evoker.lua` + `lua/plugins/evoker.lua`) | Elimina marcador, envía `SIGUSR1` (vuelve a `neutral` en vivo) y restaura respaldo si aplica |
| 3 | **rmpc** | `~/.config/evoker/rmpc/{config.ron,user.json,themes/evoker.ron}`, `~/.local/bin/evoker-rmpc` | Elimina marcador, config/tema aislados y wrapper (conserva `user.json`) |
| 4 | **Lazygit** | `~/.config/evoker/lazygit/config.yml`, `~/.local/bin/evoker-lazygit` | Elimina marcador, configuración aislada y wrapper |
| 5 | **Yazi** | `~/.config/evoker/yazi/theme.toml` (+ enlaces a tu `yazi.toml`/`keymap.toml`/`init.lua`/`plugins`), `~/.local/bin/evoker-yazi` | Elimina marcador, enlaces, tema aislado y wrapper (nunca toca `~/.config/yazi/theme.toml`) |
| 6 | **btop** | `~/.config/btop/themes/evoker.theme`, parchea `btop.conf` + recarga `USR2` | Restaura `btop.conf`, borra tema y envía `USR2` |
| 7 | **Terminales y Fish** | Temas aislados en `~/.local/state/evoker/themes/{terminals,fish}/`, `evoker-kitty`, `evoker-theme.fish`, más `foot`/`kitty`/`alacritty` con respaldo | Restaura respaldos automáticamente en `suspend` o `[OFF]` + recarga `USR1` |
| 8 | **GTK 3 y 4** | `~/.config/gtk-3.0/gtk.css`, `~/.config/gtk-4.0/gtk.css` | Restaura respaldos `gtk3.css` / `gtk4.css` automáticamente en `suspend` o `[OFF]` |
| 9 | **Vesktop / Spicetify** | `vesktop/themes/evoker-dynamic.theme.css`, `vesktop/settings/settings.json`; `spicetify/Themes/EvokerTUI/{color.ini,user.css}` + `spicetify-prev.txt` | Restaura respaldos de Vesktop y Spicetify automáticamente en `suspend` o `[OFF]` |
| 10 | **Obsidian** | `~/.config/evoker/obsidian/evoker-theme.css` + `<vault>/.obsidian/snippets/evoker-theme.css` + `enabledCssSnippets` | Elimina snippet y lo retira de `appearance.json` |
| 11 | **Navegadores** | Gecko (`userChrome.css`, `userContent.css`, bloque marcado en `user.js`) y Chromium/Brave Manifest V3 (`~/.config/evoker/browser-theme/manifest.json` + `gtk.css` Flatpak) | Retira CSS/marcadores y restaura respaldos GTK Flatpak |

</details>

<details>
<summary><strong>Privacidad y accesos de red (HTTPS estricto, cero telemetría)</strong></summary>

Evoker envía **cero telemetría** y usa exclusivamente peticiones **HTTPS estrictas** (`ureq` + `rustls`, rechazando `http://`). Cada acceso de red ocurre solo bajo demanda:

| Módulo | Endpoint | Datos enviados | Cómo desactivarlo en `config.toml` |
|---|---|---|---|
| **Widget AI** (`ai`) | OpenAI (`api.openai.com`), Gemini (`generativelanguage.googleapis.com`), Anthropic (`api.anthropic.com`) o `[ai].base_url` `https://` | `system_prompt`, hasta 8 turnos recientes, modelo, `max_tokens` y clave API (`[ai].api_key` → `EVOKER_AI_API_KEY` → `OPENAI_API_KEY` / `GEMINI_API_KEY` / `ANTHROPIC_API_KEY`) | No incluir `"ai"` en `[widgets].enabled` (default `[]`) |
| **Clima** | `https://api.open-meteo.com/v1/forecast` | Solo `latitude` y `longitude` (4 decimales); 0 peticiones si `(0.0, 0.0)` | `[weather].enabled = false` |
| **Letras** | `https://lrclib.net/api/get` y `/api/search` | Metadatos MPRIS limpiados (`artist_name`, `track_name`, `album_name`, `duration`) solo si no hay `.lrc` local ni caché | `[lyrics].lrclib = false` o `[lyrics].enabled = false` |
| **Carátulas MPRIS** | URL `https://` en `mpris:artUrl` | GET HTTPS estándar a la carátula remota (archivos `file://` nunca salen a red) | Solo aplica si un reproductor emite URLs `https://` |
| **Widget Ping** (`ping`) | ICMP echo a `[widgets].ping_host` (default `1.1.1.1`) | Paquetes ICMP echo mientras el widget está visible | No incluir `"ping"` en `[widgets].enabled` (default `[]`) |
| **Actualizador** | GitHub Releases API + `SHA256SUMS.txt` | GET HTTPS estándar **solo** al ejecutar `evoker update` manualmente | Nunca corre en segundo plano |
| **Búsqueda web (Launcher)** | `https://duckduckgo.com/?q=<consulta>` | Abre la URL en el navegador por defecto solo al buscar explícitamente | No usar búsqueda web |

</details>

---

## Créditos y Aviso de Medios

- **Inspiración y ecosistema:** Agradecimiento a [`snowarch/iNiR`](https://github.com/snowarch/iNiR) (incluida su familia `ANSi`) y [`snowarch/inir-hub`](https://github.com/snowarch/inir-hub) por la inspiración de flujo/estética, la gramática TUI de marcos, títulos, separadores y mini-previews, y como referencia para el diseño configurable del componente `rmpc`. La convivencia multi-shell se integra mediante el adaptador incluido para `niri-shell-switcher` ([`config/niri-shell-switcher-evoker.fish`](config/niri-shell-switcher-evoker.fish)).
- **Referencias Wayland:** También inspirado en **Noctalia**, **DankMaterialShell**, **Caelestia** y **Morgan** como referencias de utilidades Wayland (privacidad, calculadora, módulos custom, modo gaming, visualizador y agente Polkit).
- **Contribuciones y seguridad:**
  - **LTAR** — autor del tema SDDM TUI de Evoker (`sddm/evoker/`).
  - **[@amdelulu](https://github.com/amdelulu)** — divulgación responsable de `GHSA-f93p-68gg-g6w5` (CWE-732, permisos atómicos `0600` en `config.toml`, estado y perfiles).
- **Wallpapers y arte en capturas/demos:** Los fondos de pantalla y carátulas visibles en las capturas y videos **no se distribuyen** con Evoker Shell. Los wallpapers utilizados en las vistas previas fueron obtenidos de [`snowarch/iNiR-Walls`](https://github.com/snowarch/iNiR-Walls) (recopilados originalmente desde **Wallhaven** y **MoeWalls**). Todo el arte pertenece a sus respectivos autores y será acreditado o retirado de las vistas previas a petición.
- **Tipografía:** JetBrains Mono (SIL OFL 1.1), no incluida en el binario.
- **Nombre:** «Evoker» es una referencia a *Persona 3*. Proyecto independiente de fans, sin afiliación ni respaldo de Atlus o SEGA.

---

## Licencia

Distribuido bajo la licencia [GNU General Public License v3.0 only (`GPL-3.0-only`)](LICENSE).
