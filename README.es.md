<p align="center">
  <img src="assets/branding/hero-evoker-bw.png" alt="Evoker Shell — Shell de escritorio TUI nativo en Rust para Wayland y Niri" width="100%">
</p>

<h1 align="center">Evoker Shell</h1>

<p align="center">
  <strong>Shell de escritorio Wayland ligero, autocontenido y con estética TUI para <a href="https://github.com/YaLTeR/niri">Niri</a> — escrito en Rust puro con paletas adaptativas WCAG AA.</strong>
</p>

<p align="center">
  <a href="https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.4.1"><img src="https://img.shields.io/badge/release-v0.4.1-F2F2F2?style=flat-square&labelColor=0A0A0A" alt="Release v0.4.1"></a>
  <img src="https://img.shields.io/badge/Rust-1.85%2B-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="Rust 1.85+">
  <img src="https://img.shields.io/badge/evoker-9.17%20MiB-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="evoker 9.17 MiB">
  <img src="https://img.shields.io/badge/evoker--walls-3.54%20MiB-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="evoker-walls 3.54 MiB">
  <img src="https://img.shields.io/badge/tests-516%20pasando-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="516 tests pasando">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencia-GPL--3.0--only-8A8A8A?style=flat-square&labelColor=0A0A0A" alt="Licencia GPL-3.0-only"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <strong>Español</strong> · <a href="https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.4.1">Descargar v0.4.1</a> · <a href="CHANGELOG.md">Changelog</a> · <a href="docs/README.md">Docs</a> · <a href="config/config.example.toml">Referencia de configuración</a>
</p>

<!-- DEMO_VIDEO_SLOT: Insert demo video here when recorded -->

---

## Qué incluye

Evoker Shell renderiza directamente sobre superficies Wayland BGRA `wl_shm` — sin Electron, sin QML y sin webviews en el daemon principal. *(El tema opcional de inicio de sesión SDDM en `scripts/install-sddm.sh` es un tema QtQuick independiente fuera del shell de escritorio.)*

- **Barras y Chrome TUI unificado:** 8 layouts de barra (`edge`, `floating`, `compact`, `top_only`, `bottom_only`, `left_rail`, `right_rail`, `custom`), estilos `classic`/`modern`, zonas libres `left`/`center`/`right` con presets por layout, apariencia `edge`/`floating`/`islands`, 6 separadores (`segments`, `brackets`, `line`, `slash`, `dot`, `space`), medidores inline, workspaces `numbers`/`names`/`dots`, visibilidad `on_hover`, chrome `[tui]` unificado (8 `frame_style`, 5 `title_style`, `title_align`, `title_case`, `panel_gap_ch`) y `[[bars.custom_modules]]` aislados (`process_group`, límite de 4 KiB).
- **Fondos, paletas adaptativas y Rice Profiles:** galería nativa interactiva (`ALL / IMAGES / GIFS / LIVE / ★ FAV`), extracción WCAG AA (`dark`, `light`, `vivid`, `wide`, `neon`, `monochrome`), perfiles visuales compartibles (`8: PROFILES` / `evoker profile`, sin claves API ni rutas privadas) y **`evoker-walls`** independiente (`3.54 MiB`, `0 %` impacto en el daemon) — explorador Rust TUI/CLI multi-fuente (**100 % SFW por defecto** en Wallhaven, Konachan, Safebooru, Danbooru y `ALL`) con filtros por color/resolución, colecciones, paquetes curados y vista previa nativa en Kitty. *(Existe `allow_nsfw` opt-in en la configuración `0600` bajo responsabilidad del usuario; desactivado por defecto.)*
- **Widgets, Launcher y paneles:** 11 widgets arrastrables de escritorio, visualizador `cava` Unicode lazy (`0 %` CPU sin audio), letras `.lrc` sincronizadas al instante para `MPD`/`rmpc`, Launcher (`APPS` / `ASCII` / `CLIP` + calculadora `= <expr>`), Quick Panel (Wi-Fi, Bluetooth, DND, Caffeine, Night Light, perfiles de energía), historial de notificaciones anclado, captura/grabación de pantalla, chips de privacidad `MIC`/`CAM`, gestores de monitores/atajos y 12 idiomas integrados (`es`, `en`, `pt`, `fr`, `de`, `it`, `ru`, `pl`, `nl`, `tr`, `ja`, `zh`).
- **Bloqueo, Greeter, Gaming Mode y Polkit:** pantalla de bloqueo PAM nativa, Greeter TUI fullscreen (Pac-Man / Snake / minimal), `evoker ctl gaming` (DND, widgets ocultos, live wallpaper pausado y perfil `performance`) y agente Polkit TUI opt-in (`evoker polkit-agent` con redacción de contraseñas en memoria).
- **Temas reversibles de apps y `9: EXTRAS`:** 11 integraciones opt-in con aislamiento multi-shell estricto (`evoker ctl apps`, respaldos de una sola vez y `suspend`/`resume` automático) y gestor modular `9: EXTRAS` con manifiestos y respaldos previos (`rmpc`, tema SDDM, Spicetify, `fastfetch`, `lazy.nvim`, Apps TUI Bundle y `evoker-walls`).

---

## Galería visual

<p align="center">
  <img src="assets/preview/desktop-hero.png" alt="Escritorio TUI de Evoker Shell con paleta adaptativa, barras, widget de música con cava Unicode y letras sincronizadas" width="100%">
  <br><sub><strong>Escritorio principal</strong> — paleta adaptativa, barras TUI superior/inferior, <code>[ MUSIC ]</code> con visualizador <code>cava</code> Unicode y <code>[ LYRICS ]</code> sincronizadas</sub>
</p>

### Vistas animadas

<p align="center">
  <img src="assets/preview/bar-layouts.gif" alt="Ciclo de layouts de barra en Evoker Shell: edge, floating, islands, compact, left_rail y top_only" width="100%">
  <br><sub><strong>Layouts y estilos de barra</strong> — <code>edge</code>, <code>floating</code> + <code>segments</code>, <code>islands</code> + <code>dots</code>, <code>compact</code> classic, <code>left_rail</code> y <code>top_only</code></sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/tui-chrome.gif" alt="Ciclo de estilos unificados [tui] entre marcos, títulos, espacios entre paneles y medidores de barra">
      <p align="center"><sub><strong>Chrome TUI unificado</strong> — <code>rounded</code>/<code>tab</code>, <code>double</code>/<code>brackets</code>, <code>thick</code>/<code>inverted</code>, <code>dashed</code>/<code>inline</code> y <code>ascii</code>/<code>plain</code></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/adaptive-palettes.gif" alt="Paletas adaptativas WCAG AA alternando entre carmesí ZZZ, zafiro HSR, ámbar HSR, modo claro y monocromo">
      <p align="center"><sub><strong>Paletas adaptativas</strong> — extracción WCAG AA automática entre carmesí, zafiro, ámbar cálido, modo claro y monocromo</sub></p>
    </td>
  </tr>
</table>

### Ajustes (9 pestañas) y Extras modulares

<table>
  <tr>
    <td width="33.3%">
      <img src="assets/preview/settings-general.png" alt="Ajustes 1: GENERAL con las 9 pestañas laterales">
      <p align="center"><sub><strong><code>1: GENERAL</code></strong> — fondo, paleta, fuente y 12 idiomas</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/settings-chrome.png" alt="Ajustes 6: EFFECTS selector TUI Chrome en vivo">
      <p align="center"><sub><strong><code>6: EFFECTS</code></strong> — mini-previews en vivo de marcos y títulos <code>[tui]</code></sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/settings-extras.png" alt="Ajustes 9: EXTRAS gestor modular">
      <p align="center"><sub><strong><code>9: EXTRAS</code></strong> — instala y retira módulos opcionales con respaldo</sub></p>
    </td>
  </tr>
</table>

### Galería de fondos y `evoker-walls`

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/gallery.png" alt="Galería nativa de Evoker con filtros multimedia y favoritos">
      <p align="center"><sub><strong>Galería nativa</strong> — carrusel <code>ALL / IMAGES / GIFS / LIVE / ★ FAV</code></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/evoker-walls.png" alt="evoker-walls TUI independiente en Kitty con búsqueda SFW y vista previa de imagen">
      <p align="center"><sub><strong><code>evoker-walls</code> TUI</strong> — búsqueda SFW independiente y <code>[ PREVIEW ]</code> nativo en Kitty</sub></p>
    </td>
  </tr>
</table>

### Launcher, Greeter y Gaming Mode

<table>
  <tr>
    <td width="33.3%">
      <img src="assets/preview/launcher.png" alt="Launcher de Evoker con pestañas APPS, ASCII, CLIP y calculadora inline">
      <p align="center"><sub><strong>Launcher</strong> — <code>APPS / ASCII / CLIP</code> + <code>= CALC</code></sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/greeter.png" alt="Greeter TUI nativo a pantalla completa con intro de laberinto e info del sistema">
      <p align="center"><sub><strong>Greeter TUI nativo</strong> — intro laberinto e info del sistema en vivo</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/gaming-mode.png" alt="Gaming Mode activo con DND, widgets ocultos y OSD de perfil de rendimiento">
      <p align="center"><sub><strong>Gaming Mode</strong> — <code>[ GAME ]</code> + <code>[ DND ]</code> + OSD <code>[ PRF ]</code></sub></p>
    </td>
  </tr>
</table>

### Temas reversibles de apps y SDDM

Cada integración en **`[ THEMED APPS ]`** (`evoker ctl apps`) está **desactivada por defecto** bajo una regla estricta de **aislamiento multi-shell**: los temas de Evoker solo se aplican mientras Evoker está en ejecución y su toggle está en `[ON]`, guardando respaldos de una sola vez en `~/.local/state/evoker/backups/apps/` y restaurándose automáticamente al salir o cambiar de shell (`evoker apps suspend` / `resume`).

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/apps-modal.png" alt="Modal THEMED APPS de Evoker con interruptores en vivo">
      <p align="center"><sub><strong>Modal <code>[ THEMED APPS ]</code></strong> — toggles <code>[ON]</code>/<code>[OFF]</code> en vivo con respaldos reversibles</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/app-sddm.jpg" alt="Tema SDDM TUI de Evoker por LTAR">
      <p align="center"><sub><strong>Tema SDDM TUI</strong> (<code>scripts/install-sddm.sh</code>) — autoría de <strong>LTAR</strong></sub></p>
    </td>
  </tr>
</table>

<p align="center">
  <img src="assets/preview/app-rmpc.jpg" alt="rmpc con bordes dobles, portada, letras sincronizadas, 7 pestañas y cava Braille" width="100%">
  <br><sub><strong><code>rmpc</code> personalizado</strong> — bordes dobles, letras sincronizadas, 7 pestañas y <code>cava</code> Braille (editable vía <code>~/.config/evoker/rmpc/user.json</code>)</sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/app-terminal-suite.jpg" alt="Kitty con Fastfetch no destructivo y btop">
      <p align="center"><sub><strong>Kitty, Fastfetch y btop</strong> — paleta no destructiva y btop limpio <code>r = 0</code></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/app-nvim-yazi.jpg" alt="Neovim edición evoker y Yazi aislado">
      <p align="center"><sub><strong>Neovim y Yazi</strong> — recarga viva <code>SIGUSR1</code> y Yazi aislado</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/app-vesktop.jpg" alt="Vesktop Discord con tema TUI de Evoker">
      <p align="center"><sub><strong>Vesktop (Discord)</strong> — CSS TUI sin blur con restauración automática</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/app-spicetify.jpg" alt="Spotify Spicetify con tema EvokerTUI">
      <p align="center"><sub><strong>Spicetify (Spotify)</strong> — <code>EvokerTUI</code> sincronizado con <code>palette.json</code></sub></p>
    </td>
  </tr>
</table>

---

## Instalación

### 1. Release estable (`v0.4.1` — Recomendado)

El paquete incluye tanto **`evoker`** como **`evoker-walls`**. Descarga y verifica su suma SHA-256 (`fish`):

```fish
set -l tag v0.4.1
set -l base "https://github.com/Imperiumjervi/evoker-shell/releases/download/$tag"
mkdir -p /tmp/evoker-install; and cd /tmp/evoker-install
curl -fsSLO "$base/evoker-$tag-linux-x86_64.tar.gz"
curl -fsSLO "$base/SHA256SUMS.txt"
sha256sum -c --ignore-missing SHA256SUMS.txt
tar -xzf "evoker-$tag-linux-x86_64.tar.gz"
install -Dm755 "evoker-$tag-linux-x86_64/evoker" "$HOME/.local/bin/evoker"
install -Dm755 "evoker-$tag-linux-x86_64/evoker-walls" "$HOME/.local/bin/evoker-walls"
evoker --version; and evoker-walls --version
```

> **Actualizaciones (`evoker update`):** actualmente valida la integridad de descarga contra `SHA256SUMS.txt` sobre HTTPS; las firmas criptográficas y build attestations están en roadmap.

### 2. Compilar desde código fuente y desinstalación

`main` sigue las releases estables (`v0.4.1`); `pre` es la rama de staging con puertas de CI completas.

```fish
git clone https://github.com/Imperiumjervi/evoker-shell.git
cd evoker-shell
git checkout v0.4.1   # o `git checkout pre` para probar staging
sh scripts/install.sh --install-deps --setup-niri
```

Para desinstalar limpiamente a nivel de usuario, pulsa primero **`DISABLE ALL`** dentro de `evoker ctl apps` para restaurar las configuraciones respaldadas y luego ejecuta `fish scripts/uninstall.fish` (añade `--purge-config` para borrar también `~/.config/evoker/`) o `sh scripts/uninstall.sh`.

<details>
<summary><strong>Compatibilidad, protocolos Wayland y dependencias opcionales</strong></summary>

- **Distribuciones:** probado en hardware real en Arch Linux / CachyOS (`pacman`); `scripts/install.sh --install-deps` también soporta Gentoo (`emerge`), Fedora (`dnf`), Debian/Ubuntu (`apt-get`) y Void Linux (`xbps-install`).
- **Rust MSRV:** `1.85.0` (`edition = "2024"`).
- **Dependencias de compilación:** `pkg-config`/`pkgconf` y cabeceras de `libpam`, `libwayland`, `libxkbcommon` y `libpulse` (opcional con `--no-default-features`).
- **Requisitos en ejecución:** `niri` (`NIRI_SOCKET`), `libpam` (`/etc/pam.d/evoker` o fallback `/etc/pam.d/login`), D-Bus de sesión y sistema, y una fuente monoespaciada (`JetBrains Mono` recomendada).
- **Protocolos Wayland:**
  - *Obligatorios:* `wl_compositor`, `wl_shm`, `wl_output`, `wl_seat`, `wl_data_device_manager`, `zwlr_layer_shell_v1`.
  - *Opcionales (degradación limpia):* `ext_session_lock_manager_v1` (bloqueo PAM), `zwlr_gamma_control_manager_v1` (Night Light), `wp_fractional_scale_manager_v1` + `wp_viewporter`, `ext_data_control_manager_v1` / `zwlr_data_control_manager_v1` (portapapeles), `zwp_relative_pointer_manager_v1` (arrastre de widgets), `ext_idle_notifier_v1` (pausa tras 60 s en live wallpapers).
- **Herramientas opcionales en ejecución:** `pipewire-pulse`/`libpulse` (volumen), `brightnessctl` (brillo), `mpvpaper` (backend GPU para live wallpapers, preferido sobre `ffmpeg`), `ffmpeg` (live wallpapers integrados/posters/remux), `cava` (visualizador lazy), `wf-recorder` + `pactl` (grabación de pantalla), `swayidle` (temporizadores de inactividad), `power-profiles-daemon` (`PWR`/`BAL`/`PRF`), `tar` / `sha256sum` (perfiles y actualizador).

</details>

<details>
<summary><strong>11 temas de apps opt-in (archivos gestionados y restauración)</strong></summary>

Todos desactivados por defecto; los respaldos de una sola vez se guardan en `~/.local/state/evoker/backups/apps/`. Pulsa **`DISABLE ALL`** en `evoker ctl apps` antes de desinstalar.

| # | App | Archivos gestionados | Comportamiento al restaurar |
|---|---|---|---|
| 1 | **Fastfetch** | `~/.config/evoker/fastfetch/{config.jsonc,user.json}`, `~/.local/bin/evoker-fastfetch` | Elimina marcador, wrapper y config generada (conserva `user.json` y config global) |
| 2 | **Neovim / LazyVim** | `~/.local/state/evoker/apps/nvim` + recarga viva `SIGUSR1` (`colors/evoker.lua` + `lua/plugins/evoker.lua` con respaldo) | Elimina marcador, envía `SIGUSR1` (vuelve a `neutral` en vivo) y restaura respaldo |
| 3 | **rmpc** | `~/.config/evoker/rmpc/{config.ron,user.json,themes/evoker.ron}`, `~/.local/bin/evoker-rmpc` | Elimina marcador, config/tema aislados y wrapper (conserva `user.json`) |
| 4 | **Lazygit** | `~/.config/evoker/lazygit/config.yml`, `~/.local/bin/evoker-lazygit` | Elimina marcador, config aislada y wrapper |
| 5 | **Yazi** | `~/.config/evoker/yazi/theme.toml` (+ enlaces a tu config), `~/.local/bin/evoker-yazi` | Elimina marcador, enlaces, tema aislado y wrapper (nunca edita `~/.config/yazi/theme.toml`) |
| 6 | **btop** | `~/.config/btop/themes/evoker.theme`, parchea `btop.conf` + recarga `USR2` | Restaura `btop.conf`, borra tema y envía `USR2` |
| 7 | **Terminales y Fish** | `~/.local/state/evoker/themes/{terminals,fish}/`, `evoker-kitty`, `evoker-theme.fish`, más `foot`/`kitty`/`alacritty` con respaldo | Restaura respaldos automáticamente en `suspend` o `[OFF]` + recarga `USR1` |
| 8 | **GTK 3 y 4** | `~/.config/gtk-3.0/gtk.css`, `~/.config/gtk-4.0/gtk.css` | Restaura respaldos `gtk3.css` / `gtk4.css` en `suspend` o `[OFF]` |
| 9 | **Vesktop / Spicetify** | `vesktop/themes/evoker-dynamic.theme.css`, `vesktop/settings/settings.json`; `spicetify/Themes/EvokerTUI/{color.ini,user.css}` | Restaura respaldos de Vesktop y Spicetify en `suspend` o `[OFF]` |
| 10 | **Obsidian** | `~/.config/evoker/obsidian/evoker-theme.css` + `<vault>/.obsidian/snippets/evoker-theme.css` | Elimina snippet y lo retira de `appearance.json` |
| 11 | **Navegadores** | Gecko (`userChrome.css`, `userContent.css`, bloque marcado en `user.js`) y Chromium/Brave Manifest V3 + `gtk.css` Flatpak | Retira CSS/marcadores y restaura respaldos GTK Flatpak |

</details>

---

## Rendimiento (`v0.4.1`)

Medido en hardware real: **CachyOS** (`Linux 7.4.0-6-cachyos`) · **Intel(R) N100** (4 núcleos) · **`niri 26.12`** en `eDP-1` (`1366×768@60.004Hz`, escala `1.0`) · **`rustc 1.101.0`** (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`).

| Estado / Prueba | Resultado medido (`v0.4.1`) | Cómo reproducirlo |
|---|---|---|
| **Binario release `evoker`** | **`9.17 MiB`** (`9.61 MB` / `9,612,640 B`) | `cargo build --release -p evoker` |
| **Binario release `evoker-walls`** | **`3.54 MiB`** (`3.71 MB` / `3,713,432 B`, independiente) | `cargo build --release -p evoker-walls` |
| **Reposo 60 s (`evoker daemon`, mínimo)** | **`24.0 MiB` RSS / `10.7 MiB` PSS** (`0 kB` delta estable, `20` ctx switches voluntarios) | `sh scripts/measure-rss.sh` |
| **Sesión activa (4 widgets: `MUSIC`, `LYRICS`, `CLOCK`, `SYSTEM`)** | **`32.7 MiB` RSS / `20.5 MiB` PSS** estabilizado (`55.5` / `39.3 MiB` arranque en frío) | `evoker restart` + `/proc/<pid>/smaps_rollup` |
| **Pico en galería → post-galería (10 s)** | **`48.5 → 31.8 MiB` RSS** (`34.2 → 18.4 MiB` PSS) | `sh scripts/measure-rss.sh` |
| **Agente Polkit (`evoker polkit-agent`, reposo)** | **`9.8 MiB` RSS / `3.7 MiB` PSS** | `/proc/<pid>/smaps_rollup` |
| **`evoker-walls` búsqueda SFW independiente (12 resultados)** | **`7.3 MiB` RSS pico / `4.4 MiB` PSS pico** (**`0 %` / `0 kB`** en el daemon) | `evoker-walls search anime --limit 12 --json` |
| **Gaming Mode y visualizador `cava`** | `cava` no se lanza sin audio (**`0 %` CPU**); Gaming Mode reduce el daemon a **`30.6 MiB` RSS / `19.1 MiB` PSS** | `evoker ctl gaming on` + `pgrep cava` |
| **Live wallpaper — `builtin` (`ffmpeg`, `15 fps`, `75 %`)** | Activo: `evoker` **`7.8 %` CPU / `35.7 MiB` RSS** (`23.0` PSS) + `ffmpeg` **`15.4 %` CPU / `88.9 MiB` RSS** (`67.7` PSS) · **Smart Pause (`SIGSTOP`)**: **`0.0 %` CPU** | Clip H.264 `1366×768` + `evoker ctl gaming on` |
| **Live wallpaper — `mpvpaper` (`hwdec=auto-safe`, default `auto`)** | Activo: `evoker` **`0.6 %` CPU / `32.2 MiB` RSS** (`20.0` PSS) + proceso `mpvpaper` **`8.2 %` CPU / `137.3 MiB` RSS** (`82.2` PSS) · **Smart Pause (IPC)**: **`0.25 %` CPU** | `live_backend = "mpvpaper"` + `evoker ctl gaming on` |
| **Suite de tests y límite por archivo** | **`516` tests pasando** (`406` `evoker` · `92` `evoker-core` · `18` `evoker-walls`), **`<= 800` líneas/`.rs`** (`0` excepciones) | `cargo test --workspace && python3 scripts/check-line-limits.py` |

> **Tradeoff de live wallpaper:** `mpvpaper` reduce el uso combinado de CPU (`~9 %` frente a `~23 %`) a cambio de mayor uso combinado de RAM (`~170 MiB` frente a `~125 MiB` RSS) respecto a `ffmpeg` builtin.
>
> **Smart Pause** congela la reproducción automáticamente al cubrirse el monitor (`maximized_or_fullscreen` o `any_window`), activar Gaming Mode, bloquear la sesión, apagar la pantalla (DPMS), pasar `60 s` inactivo o bajar la batería a `<= 20 %`.

---

## Privacidad, créditos y licencia

<details>
<summary><strong>Accesos de red y privacidad (cero telemetría, HTTPS estricto)</strong></summary>

Evoker envía **cero telemetría** y exige **HTTPS estricto** (`ureq` + `rustls`, rechazando `http://`). Toda petición ocurre únicamente bajo demanda:

| Módulo | Endpoint | Datos enviados | Cómo desactivarlo |
|---|---|---|---|
| **`evoker-walls`** (independiente) | Wallhaven, Konachan, Safebooru, Danbooru (`https://`) | Consulta, filtros SFW y descargas únicamente al invocarlo manualmente | Binario independiente; nunca corre en segundo plano |
| **Widget AI (`ai`)** | OpenAI, Gemini, Anthropic o `[ai].base_url` `https://` | `system_prompt`, hasta 8 turnos recientes, modelo, `max_tokens` y clave API | No incluir `"ai"` en `[widgets].enabled` (default `[]`) |
| **Clima** | `https://api.open-meteo.com/v1/forecast` | `latitude` y `longitude` (4 decimales); 0 peticiones si `(0.0, 0.0)` | `[weather].enabled = false` |
| **Letras** | `https://lrclib.net/api/get` y `/api/search` | Metadatos MPRIS limpiados (solo si falta `.lrc` local y caché) | `[lyrics].lrclib = false` o `[lyrics].enabled = false` |
| **Carátulas MPRIS** | URL `https://` en `mpris:artUrl` | GET HTTPS a la carátula remota (`file://` nunca sale a red) | Solo si el reproductor emite URLs `https://` |
| **Widget Ping (`ping`)** | ICMP echo a `[widgets].ping_host` (default `1.1.1.1`) | ICMP echo mientras el widget está visible | No incluir `"ping"` en `[widgets].enabled` (default `[]`) |
| **Actualizador** | GitHub Releases API + `SHA256SUMS.txt` | GET HTTPS solo al ejecutar `evoker update` manualmente | Nunca corre automáticamente |
| **Búsqueda web (Launcher)** | `https://duckduckgo.com/?q=<consulta>` | Abre la URL en el navegador por defecto solo al buscar explícitamente | No usar búsqueda web |

</details>

- **Inspiración y ecosistema:** El chrome TUI y varios refinamientos visuales se inspiraron en **ANSi** ([`iNiR`](https://github.com/snowarch/iNiR), de `@snowarch`), incorporados con permiso de Snow — inspiración mutua de vuelta. Gracias también a [`snowarch/inir-hub`](https://github.com/snowarch/inir-hub) por la inspiración de flujo y el diseño base del `rmpc` configurable. El cambio multi-shell se integra mediante [`config/niri-shell-switcher-evoker.fish`](config/niri-shell-switcher-evoker.fish).
- **Referencias Wayland:** También inspirado en **Noctalia**, **DankMaterialShell**, **Caelestia** y **Morgan** para utilidades de escritorio Wayland (chips de privacidad, calculadora en launcher, módulos custom, modo gaming, visualizador de audio y agente Polkit).
- **Contribuciones y seguridad:** **LTAR** (autor del tema SDDM TUI en `sddm/evoker/` y correcciones de Wayland/runtime/audio/`9: EXTRAS`/Polkit `#40`, `#41`, `#43`) y **[@amdelulu](https://github.com/amdelulu)** (divulgación responsable de `GHSA-f93p-68gg-g6w5`, permisos atómicos `0600`).
- **Wallpapers y arte:** Los fondos de pantalla y carátulas visibles en las capturas y GIFs **no se distribuyen** con Evoker Shell. Los fondos de prueba utilizados (incluidos los IDs de Wallhaven `1ql7k3`, `rqw1kq` y `lyr5wp` —*ZZZ* / *HSR*— obtenidos en modo estrictamente SFW vía `evoker-walls` en **Wallhaven** / **Konachan** / **Safebooru**, junto a [`snowarch/iNiR-Walls`](https://github.com/snowarch/iNiR-Walls) de **Wallhaven** / **MoeWalls**) pertenecen a sus respectivos autores y serán acreditados o retirados a petición.
- **Tipografía y nombre:** JetBrains Mono (SIL OFL 1.1, no incluida). «Evoker» hace referencia a *Persona 3* — proyecto independiente de fans, sin afiliación ni respaldo de Atlus o SEGA.
- **Licencia:** [GNU General Public License v3.0 only (`GPL-3.0-only`)](LICENSE).
