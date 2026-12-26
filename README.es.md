[English](README.md) | **Español**

<div align="center">

<img src="assets/branding/banner-evoker-gh.jpeg" alt="Banner de Evoker Shell" width="100%">

<br>

<img src="assets/branding/evoker-icon.jpeg" alt="Icono de Evoker Shell" width="96">

# Evoker Shell

Shell de escritorio Wayland ligera, autocontenida y de estética TUI para [Niri](https://github.com/YaLTeR/niri), escrita en Rust puro.

![Rust](https://img.shields.io/badge/Rust-2024_edition-orange?style=flat-square)
![Wayland / Niri](https://img.shields.io/badge/Wayland-Niri-blue?style=flat-square)
![Licencia: GPL-3.0](https://img.shields.io/badge/Licencia-GPL--3.0-green?style=flat-square)
![Release](https://img.shields.io/badge/release-v0.3.0-informational?style=flat-square)
![Binario](https://img.shields.io/badge/binario-8.31_MiB_(8.71_MB)-brightgreen?style=flat-square)
![RSS en reposo](https://img.shields.io/badge/RSS_reposo-19.0_MiB-brightgreen?style=flat-square)

</div>

<div align="center">

[![Demo de Evoker Shell v0.3.0](assets/preview/v0.3/bar-floating-modern.jpg)](assets/preview/v0.3/demo-v0.3.mp4)

**[▶ Ver Demo v0.3.0 (sin audio)](assets/preview/v0.3/demo-v0.3.mp4)**

</div>

---

## Lo principal

- **Un solo binario de `8.71 MB` (`8.31 MiB`), `19.0 MiB` RSS en reposo (techo `<= 70 MiB`).** Canvas BGRA nativo (sin `tiny-skia`, sin `chrono`, sin webview, sin Electron ni QML): barras, lanzador (`APPS` con Flatpak y `$XDG_DATA_DIRS`, `ASCII`, `CLIP`), galería con filtros y vista previa en vivo, notificaciones, OSD, bandeja, panel rápido, MPRIS y letras sincronizadas, calendario y clima, 11 widgets arrastrables (incluyendo `AI` multiproveedor y `Lyrics`), gestores de monitores y atajos de Niri, grabación de pantalla y panel de ajustes GUI rediseñado de 8 pestañas.
- **Barras modulares, estilos persistentes y zonas libres.** 8 layouts (`edge`, `floating`, `compact`, `top_only`, `bottom_only`, `left_rail`, `right_rail`, `custom`), estilos `modern`/`classic` con presets guardados automáticamente por layout (`bars.layout_presets`), colocación libre de módulos en zonas (`LEFT / CENTER / RIGHT` en barras horizontales o `TOP / CENTER / BOTTOM` en rails laterales) con reordenamiento en vivo, 11 módulos configurables (incluyendo `pinned_apps`), opacidad real SHM opt-in y blur gestionado en Niri (`[effects]` -> `niri-effects.kdl`).
- **Panel de Ajustes rediseñado (`evoker:settings`).** Sidebar vertical `1–8` + panel derecho scrolleable, selectores bidireccionales `< valor >` (clic izquierdo/derecho y teclado `Izquierda`/`Derecha`), atenuación según layout activo y línea fija de ayuda contextual en 12 idiomas.
- **Perfiles / Temas guardados (`8: PROFILES` y `evoker profile`).** Guarda, aplica, actualiza, elimina, exporta (`.toml` o `.evoker-rice.tar.gz` con `--with-wallpaper` opcional) e importa rices visuales directamente desde `8: PROFILES` o la CLI. Sanitización garantizada por tipo en Rust (`[ai]` `api_key`, coordenadas de `[weather]`, `[capture]`, `[lyrics]`, `[idle]`, `[system]` y rutas personales nunca se exportan y siempre se preservan al aplicar) con escritura atómica `0600`.
- **Galería y live wallpapers inteligentes.** Filtros por tipo (`ALL / IMAGES / GIFS / LIVE / ★ FAV`, atajos `Tab` / `1–5`), favoritos persistidos (`F` / `[ ★ ]`), vista previa en vivo *latest-wins* con preview provisional instantáneo desde miniatura, pausa por oclusión por monitor en Niri (`never` / `maximized_or_fullscreen` / `any_window`), congelado del último fotograma (`SIGSTOP`/`SIGCONT`) en `power-saver`, batería baja (`<= 20%`), DPMS/bloqueo o inactividad (`ext-idle-notify-v1`) con histéresis de `1.5 s`, más backend GPU zero-copy opcional `mpvpaper` (`wallpaper.live_backend`) junto al fallback `ffmpeg` de 1 hilo.
- **Widgets, música y endurecimiento de seguridad.** Drag fluido vía `zwp_relative_pointer_v1` (subpíxel `f64`, acotado a los 4 bordes de barras/rails), portada cuadrada `48×48` (`aspect-fill`) en `[ MUSIC ]` (`CoverArtLru` `8` entradas / `2 MiB`) + mini widget `[ LYRICS ]`, perfil `PaletteProfile::Neon` + acento WCAG AA (`palette.accent`) + `accent_border` unificado, permisos `0600` en `config.toml`/`state.toml`/perfiles (CWE-732 / `GHSA-f93p-68gg-g6w5`), `evoker update` endurecido, `i18n` completo en 12 idiomas, bloqueo nativo `ext-session-lock-v1` + PAM y 11 temas aislados opt-in en Rust puro (sin tocar `foot/inir-colors.ini` ni iNiR/Noctalia).

## Inicio rápido (compilar desde `main`)

```sh
git clone https://github.com/Imperiumjervi/evoker-shell
cd evoker-shell
cargo build --release -p evoker
sh scripts/install.sh --skip-build
```

O con Fish (incluye adaptador para `niri-shell-switcher`):

```fish
git clone https://github.com/Imperiumjervi/evoker-shell
cd evoker-shell
cargo build --release -p evoker
./scripts/install.fish --skip-build
```

Luego añade los atajos desde [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl). Revisa antes los [Requisitos](#instalación).

## Perfiles / Temas guardados (Rices)

Evoker separa la **estética visual** (tipografía, animaciones, paleta/acento/snapshot, barras y presets, `[effects]` opacidad/blur, widgets habilitados) de los **datos privados del equipo** (`[ai]` API keys, coordenadas de `[weather]`, rutas locales, `[idle]`, `[system]`).

```fish
evoker profile list
evoker profile save neon-glass --author "tu" --desc "Barra flotante neón + blur"
evoker profile apply neon-glass
evoker profile export neon-glass ./neon-glass.evoker-rice.tar.gz --with-wallpaper
evoker profile import ./neon-glass.evoker-rice.tar.gz --apply
evoker profile delete neon-glass
```

- **Cero fuga de secretos:** `RiceProfile` no puede serializar `api_key` ni secciones privadas; nunca se empaqueta `config.toml` crudo.
- **Importación endurecida:** valida slugs (`[a-zA-Z0-9_-]`), cota de tamaño (`256 KiB` TOML / `32 MiB` archivo), `tar --no-same-owner --no-same-permissions`, y bloquea symlinks, archivos especiales y path traversal antes de instalar (`0600`).
- **Aplicación segura:** crea respaldo privado `0600` en `~/.config/evoker/backups/`, valida con `Config::validate()`, guarda `config.toml` atómicamente (`0600`), sincroniza `niri-effects.kdl` y recarga el daemon en vivo.
- **Interfaz GUI:** guarda, aplica en vivo, actualiza, exporta (`~/.config/evoker/exports/<slug>.evoker-rice.tar.gz`) o elimina perfiles directamente desde `evoker:settings` -> `8: PROFILES`.

## Componentes

### Estilos de barra (`v0.3.0`)

<table>
<tr>
<td align="center"><img src="assets/preview/v0.3/bar-floating-modern.jpg" width="430"><br><sub><b>Barra flotante — Modern</b></sub></td>
<td align="center"><img src="assets/preview/v0.3/bar-edge-modern.jpg" width="430"><br><sub><b>Barra edge — Modern</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/v0.3/bar-left-rail.jpg" width="430"><br><sub><b>Rail lateral izquierdo</b></sub></td>
<td align="center"><img src="assets/preview/v0.3/bar-compact-classic.jpg" width="430"><br><sub><b>Barra compacta — Classic</b></sub></td>
</tr>
</table>

### Ajustes v0.3, Zonas libres y Perfiles

<table>
<tr>
<td align="center"><img src="assets/preview/v0.3/settings-sidebar-v03.jpg" width="430"><br><sub><b>Panel de Ajustes — Sidebar vertical (1–8) y selectores bidireccionales</b></sub></td>
<td align="center"><img src="assets/preview/v0.3/settings-bars-zones.jpg" width="430"><br><sub><b>2: BARS — Zonas libres (LEFT / CENTER / RIGHT) y presets</b></sub></td>
</tr>
<tr>
<td colspan="2" align="center"><img src="assets/preview/v0.3/settings-profiles.jpg" width="430"><br><sub><b>8: PROFILES — Guardar, aplicar, exportar y eliminar rices sanitizados</b></sub></td>
</tr>
</table>

### Galería (filtros + favoritos) y Widgets (`[ MUSIC ]` + `[ LYRICS ]`)

<table>
<tr>
<td align="center"><img src="assets/preview/v0.3/gallery-filters-favs.jpg" width="430"><br><sub><b>Galería de wallpapers — Filtros por tipo y ★ favoritos</b></sub></td>
<td align="center"><img src="assets/preview/v0.3/widgets-music-lyrics.jpg" width="430"><br><sub><b>Widgets <code>[ MUSIC ]</code> (carátula 48×48) + <code>[ LYRICS ]</code></b></sub></td>
</tr>
</table>

### Escritorio y Vista General

<table>
<tr>
<td align="center"><img src="assets/preview/desktop/desktop-preview.png" width="280"><br><sub><b>Escritorio completo (modo oscuro)</b></sub></td>
<td align="center"><img src="assets/preview/desktop/preview-light-mode.png" width="280"><br><sub><b>Modo claro adaptativo</b></sub></td>
<td align="center"><img src="assets/preview/desktop/overview-wallpaper.png" width="280"><br><sub><b>Overview de Niri y fondo</b></sub></td>
</tr>
</table>

### Lanzador, Galería, Ajustes y Energía

<table>
<tr>
<td align="center"><img src="assets/preview/components/launcher-apps.png" width="280"><br><sub><b>Lanzador — APPS</b></sub></td>
<td align="center"><img src="assets/preview/components/launcher-ascii.png" width="280"><br><sub><b>Lanzador — Emoticones ASCII</b></sub></td>
<td align="center"><img src="assets/preview/components/launcher-clipboard.png" width="280"><br><sub><b>Lanzador — Portapapeles</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/components/wallpaper-gallery.png" width="280"><br><sub><b>Galería (filtros, ★ favoritos y vista previa en vivo)</b></sub></td>
<td align="center"><img src="assets/preview/components/settings-gui.png" width="280"><br><sub><b>Panel de ajustes GUI (8 pestañas, sidebar 1–8, 12 idiomas)</b></sub></td>
<td align="center"><img src="assets/preview/components/power-menu.png" width="280"><br><sub><b>Menú de energía y sesión</b></sub></td>
</tr>
</table>

### Popups, Notificaciones y OSD

<table>
<tr>
<td align="center"><img src="assets/preview/components/quick-panel.png" width="280"><br><sub><b>Panel rápido</b></sub></td>
<td align="center"><img src="assets/preview/components/calendar-weather.png" width="280"><br><sub><b>Calendario y clima</b></sub></td>
<td align="center"><img src="assets/preview/components/now-playing-popup.png" width="280"><br><sub><b>Reproducción actual (MPRIS)</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/components/audio-brightness-popup.png" width="280"><br><sub><b>Control de audio y brillo</b></sub></td>
<td align="center"><img src="assets/preview/components/power-profiles-popup.png" width="280"><br><sub><b>Perfiles de energía</b></sub></td>
<td align="center"><img src="assets/preview/components/notifications.png" width="280"><br><sub><b>Notificaciones TUI</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/components/osd-volume.png" width="280"><br><sub><b>OSD — Volumen</b></sub></td>
<td align="center"><img src="assets/preview/components/osd-brightness.png" width="280"><br><sub><b>OSD — Brillo</b></sub></td>
<td align="center"><img src="assets/preview/components/osd-power-profile.png" width="280"><br><sub><b>OSD — Perfil de energía</b></sub></td>
</tr>
</table>

### Widgets TUI de Escritorio

<table>
<tr>
<td align="center"><img src="assets/preview/widgets/widget-pomodoro.png" width="320"><br><sub><b>Pomodoro</b></sub></td>
<td align="center"><img src="assets/preview/widgets/widget-notes.png" width="320"><br><sub><b>Notas / Tareas</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/widgets/widget-ping.png" width="320"><br><sub><b>Ping / Latencia</b></sub></td>
<td align="center"><img src="assets/preview/widgets/widget-now-playing.png" width="320"><br><sub><b>Widget <code>[ MUSIC ]</code> (carátula 48×48) + <code>[ LYRICS ]</code></b></sub></td>
</tr>
</table>

<sub>11 widgets arrastrables (`pomodoro`, `notes`, `ping`, `now_playing`, `lyrics`, `clock`, `system`, `weather`, `calendar`, `clipboard`, `ai`), ajustados dentro de las barras y persistentes entre reinicios.</sub>

### Temas Opcionales y Aislados para Apps

<table>
<tr>
<td align="center"><img src="assets/preview/themes/theme-kitty-fish.png" width="280"><br><sub><b>Terminal Kitty y prompt Fish</b></sub></td>
<td align="center"><img src="assets/preview/themes/theme-spicetify.png" width="280"><br><sub><b>Spicetify (EvokerTUI)</b></sub></td>
<td align="center"><img src="assets/preview/themes/theme-vesktop.png" width="280"><br><sub><b>Vesktop (CSS dinámico)</b></sub></td>
</tr>
</table>

## Uso de recursos y benchmarks

Perfil release: `opt-level = "s"`, `lto = "fat"`, `strip = "symbols"`, `panic = "abort"`.

| Escenario / Métrica | Valor medido | Notas |
| --- | --- | --- |
| Binario release (`target/release/evoker`) | **`8.71 MB` (`8.31 MiB`)** | Techo estricto `< 10 MB` (`8,710,584 B`, renderer BGRA nativo sin `tiny-skia`, sin `zbus/object-manager`) |
| Reposo estable (60 s, Intel N100) | **`19.0 MiB` RSS / `11.9 MiB` PSS** | `IDLE_STEADY_DELTA = 0 kB`, `5` context switches voluntarios / `0` no voluntarios; verificado con `scripts/measure-rss.sh` (`PASS`) |
| Pico galería abierta (`evoker:gallery` activa) | **`38.7 MiB` RSS / `29.9 MiB` PSS** | `GalleryPreviewLru` `2` entradas / `12 MiB`, `thumbs <= 6 MiB` |
| Post-galería (10 s tras cerrar) | **`27.7 MiB` RSS / `20.1 MiB` PSS** | Buffers de workers y `SlotPool` liberados/compactados; verificado bajo el techo estricto **`<= 70 MiB` RSS / `<= 60 MiB` PSS** (`scripts/measure-rss.sh`) |
| Live wallpaper (`mpvpaper` vs `ffmpeg` 1 hilo) | **`0 %` CPU congelado (`SIGSTOP`)** | `mpvpaper` recomendado por reproducción GPU zero-copy; `ffmpeg` integrado limitado a 1 hilo (`-threads 1 -filter_threads 1`) con histéresis de `1.5 s`; VAAPI readback midió `+62%` CPU frente a SW (`0.709 s` vs `0.473 s` en 60 frames), por lo que permanece desactivado por defecto |
| Widgets musicales (`[ MUSIC ]` + `[ LYRICS ]`) | **`<= 2 MiB` `CoverArtLru` (`8` entradas)** | Carátula cuadrada `48×48` (`aspect-fill`) + temporizador único one-shot `.lrc` (`0` timers ociosos) |
| Gates CI de calidad, seguridad y presupuesto | **`0` archivos `.rs` > 800 L · doble `clippy -D warnings`** | Permisos `0600` en config/estado/perfiles (CWE-732 / `GHSA-f93p-68gg-g6w5`), aserciones deterministas `<= 70 MiB` en CI y verificación real en Niri vía `sh scripts/measure-rss.sh` (`PASS`) |

<table>
<tr>
<td align="center"><img src="assets/preview/metrics/btop-footprint.png" width="430"><br><sub><b>Consumo en vivo de `evoker` en `btop`</b></sub></td>
<td align="center"><img src="assets/preview/metrics/post-reboot-metrics.png" width="430"><br><sub><b>Métricas limpias tras reinicio</b></sub></td>
</tr>
</table>

## Instalación

<details>
<summary><b>Requisitos y paquetes por distribución</b></summary>

- **Compilación:** Rust (`edition = "2024"`), `pkg-config`, cabeceras PAM, cabeceras `libxkbcommon`, cabeceras `libpulse` (opcional, ver abajo).
- **Obligatorios en ejecución:** `niri` y `JetBrains Mono` (respaldos fijos multi-distro automáticos a `JetBrainsMonoNL`, Nerd Font o `DejaVu Sans Mono` sin escaneo global de fuentes). `fish` solo hace falta para `install.fish` y el adaptador de `niri-shell-switcher`.
- **Opcionales (el módulo se oculta limpio si faltan):** `pipewire-pulse` / `wpctl` / `pactl`, `brightnessctl`, `networkmanager`, `bluez`, `power-profiles-daemon`, `upower`, `wf-recorder`, `mpvpaper` (backend GPU zero-copy recomendado para live wallpapers), `ffmpeg` (fallback integrado de live wallpapers, miniaturas de video y remux `.mkv`), `tar` (paquetes `.evoker-rice.tar.gz`), `swayidle`, `btop`.

| Distribución | Estado | Paquetes de compilación |
| --- | --- | --- |
| Arch Linux / CachyOS | Verificada | `rust pkgconf pam libpulse libxkbcommon ttf-jetbrains-mono` |
| Gentoo | Compatible (POSIX `sh`) | `dev-lang/rust sys-libs/pam media-libs/libpulse x11-libs/libxkbcommon virtual/pkgconfig media-fonts/jetbrains-mono` |
| Fedora 41+ | Compatible | `rust cargo pkgconf-pkg-config pam-devel pulseaudio-libs-devel libxkbcommon-devel jetbrains-mono-fonts` |
| Debian / Ubuntu 24.04+ | Compatible | `rustc cargo pkg-config libpam0g-dev libpulse-dev libxkbcommon-dev fonts-jetbrains-mono` |
| openSUSE Tumbleweed | Compatible | `rust cargo pkgconf pam-devel libpulse-devel libxkbcommon-devel jetbrains-mono-fonts` |

Sin PulseAudio: `cargo build --release -p evoker --no-default-features`.

</details>

### Instalador POSIX (sin depender de `fish`)

Funciona en Arch/CachyOS, Gentoo, Fedora, Debian/Ubuntu y Void. A nivel de usuario, sin `sudo`.

```sh
sh scripts/install.sh                     # compila, pregunta por temas opcionales e instala en ~/.local/bin/evoker
sh scripts/install.sh --skip-build        # instala un target/release/evoker ya compilado
sh scripts/install.sh --prefix DIR        # prefijo personalizado
sh scripts/install.sh --with-app-themes   # instala temas aislados sin pregunta interactiva
sh scripts/install.sh --no-app-themes     # omite los hooks de tematización
sh scripts/install.sh --with-sddm         # instala además el tema SDDM de Evoker (pide sudo)
sh scripts/install.sh --uninstall         # restaura temas respaldados, borra binario y hooks, conserva config.toml
```

### Tema SDDM (pantalla de inicio sincronizada con la paleta de Evoker)

Tema TUI 100 % opaco ([`sddm/evoker/`](sddm/README.md)) adaptado directamente de la pantalla de bloqueo de Evoker (`QtQuick` puro, compatible con SDDM Qt6/Qt5). Al instalarlo crea `/usr/share/sddm/themes/evoker/theme.conf.user` con permisos del usuario para que cada cambio de wallpaper actualice los colores de SDDM automáticamente sin `sudo`.

<p align="center"><img src="sddm/evoker/preview.png" alt="Evoker SDDM" width="520"></p>

```sh
sh scripts/install-sddm.sh                  # instala el tema, lo activa en /etc/sddm.conf.d/10-evoker.conf y sincroniza paleta
sh scripts/install-sddm.sh --enable-service # instala y además habilita sddm.service como gestor de inicio (systemd)
sh scripts/install-sddm.sh --preview        # vista previa interactiva (sddm-greeter-qt6 o qml6) con tu paleta actual
sh scripts/install-sddm.sh --sync-only      # sincroniza manualmente la paleta activa (sin sudo)
sh scripts/install-sddm.sh --test           # ejecuta pruebas automatizadas QtTest en modo offscreen
sh scripts/install-sddm.sh --uninstall      # elimina /etc/sddm.conf.d/10-evoker.conf y /usr/share/sddm/themes/evoker
```

### Instalador en Fish

`./scripts/install.fish [--skip-build] [--no-switcher] [--with-app-themes | --no-app-themes]` y `./scripts/uninstall.fish [--purge-config] [--dry-run]` (guiado por manifiesto; también instala el adaptador de `niri-shell-switcher` si lo detecta).

**Configuración:** `~/.config/evoker/config.toml` (`0600`, [plantilla](config/config.example.toml)), `~/.config/evoker/profiles/*.toml` (`0600`) y `~/.config/evoker/swayidle.conf` ([plantilla](config/swayidle-evoker.example)).

## CLI / IPC

Controla el daemon activo con `evoker ctl <comando>`, gestiona rices con `evoker profile <subcomando>`, o usa los asistentes de mantenimiento (`evoker restart`, `evoker update`, `evoker fixer`). Los atajos de ejemplo están en [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl).

<details>
<summary><b>Referencia completa de comandos</b></summary>

| Comando | Descripción |
| --- | --- |
| `evoker --version` / `-V` | Imprime la versión del binario |
| `evoker profile list\|save\|apply\|export\|import\|delete` | Gestiona, empaqueta (`.evoker-rice.tar.gz`) e importa perfiles visuales seguros |
| `evoker restart [--force]` / `update [--check]` / `fixer [--json]` | Reinicio limpio, actualizador verificado de GitHub Releases y diagnóstico |
| `evoker ctl status \| ping \| reload \| quit` | Estado JSON del daemon, ping, recarga de config y cierre limpio |
| `evoker ctl launcher toggle [apps\|ascii\|clip]` | Alterna el lanzador en una pestaña (`launcher close` para cerrar) |
| `evoker ctl gallery toggle` | Alterna la galería de wallpapers (vista previa en vivo + caché LRU) |
| `evoker ctl wallpaper set <ruta>` | Aplica wallpaper estático o animado y recalcula la paleta adaptativa |
| `evoker ctl palette [auto\|dark\|light\|toggle\|refresh]` | Cambia el esquema claro/oscuro/auto o recalcula la paleta |
| `evoker ctl bar toggle [top\|bottom]` | Alterna barra superior, inferior o ambas |
| `evoker ctl settings toggle` | Alterna el panel de ajustes GUI de 8 pestañas (`1–8`) |
| `evoker ctl widget toggle <tipo>` | Alterna cualquiera de los 11 widgets (`pomodoro`, `notes`, `ping`, `now_playing`, `lyrics`, `clock`, `system`, `weather`, `calendar`, `clipboard`, `ai`) |
| `evoker ctl quick toggle` | Alterna el Panel Rápido (`dnd`, `caffeine`, `wifi`, `bluetooth` aceptan `on\|off\|toggle\|status`) |
| `evoker ctl calendar toggle` / `weather refresh` | Alterna calendario/clima o fuerza actualización del clima |
| `evoker ctl media [toggle\|play-pause\|next\|prev]` | Alterna Now Playing o controla MPRIS (`lyrics toggle` para letras) |
| `evoker ctl audio toggle` / `metrics toggle` | Alterna popup de Audio/Brillo o de Métricas |
| `evoker ctl power toggle` / `power-profile toggle` | Alterna menú de Energía o rota el perfil de energía |
| `evoker ctl cap [ui\|screen\|window]` | Toma captura de pantalla vía Niri |
| `evoker ctl rec [toggle\|start\|stop\|status]` | Controla grabación de pantalla con `wf-recorder` |
| `evoker ctl lock` | Bloquea la sesión con `ext-session-lock-v1` + PAM nativo |

</details>

## Licencia

GPL-3.0-only. Consulta [`LICENSE`](LICENSE).

---

## Créditos y derechos de autor

- **Wallpapers.** Las capturas y el video de demostración muestran wallpapers de terceros, algunos procedentes de Wallhaven y Moe Walls e instalados mediante [iNiR-Walls](https://github.com/snowarch/iNiR-Walls). Evoker Shell no incluye ni redistribuye ningún wallpaper. Todo el arte pertenece a sus respectivos autores; si eres autor y deseas retirar alguna imagen de las vistas previas, abre un issue.
- **Música.** El video de demostración incluye *"Luminestorm"* de **まんぼう二等兵** ([OpenTracks](https://opentracks.com/bgm/detail/24170), BGM libre de derechos).
- **Tipografía.** [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (SIL OFL 1.1), no incluida en el binario.
- **Nombre.** "Evoker" es una referencia a *Persona 3*. Proyecto independiente hecho por fans, sin afiliación ni respaldo de Atlus o SEGA.
- **Seguridad.** Gracias a [@amdelulu](https://github.com/amdelulu) por reportar responsablemente `GHSA-f93p-68gg-g6w5` (CWE-732, permisos `0600` en `config.toml` / estado / perfiles).
- **Construido con** [Niri](https://github.com/YaLTeR/niri), `smithay-client-toolkit`, `cosmic-text`, `calloop` y `zbus`.
