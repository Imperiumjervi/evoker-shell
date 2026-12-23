[English](README.md) | **Español**

<div align="center">

# Evoker Shell

Shell de escritorio Wayland ligera, autocontenida y de estética TUI para [Niri](https://github.com/YaLTeR/niri), escrita en Rust puro.

![Rust](https://img.shields.io/badge/Rust-2024_edition-orange?style=flat-square)
![Wayland / Niri](https://img.shields.io/badge/Wayland-Niri-blue?style=flat-square)
![Licencia: GPL-3.0](https://img.shields.io/badge/Licencia-GPL--3.0-green?style=flat-square)
![Release](https://img.shields.io/badge/release-v0.2.2-informational?style=flat-square)

</div>

https://github.com/user-attachments/assets/5eeb9902-6eff-4f16-b3a7-c0166e4a7118

---

## Lo principal

- **Pantalla de bloqueo nativa.** `ext-session-lock-v1` integrado con autenticación PAM, reinicio automático de `pam_faillock` al desbloquear, detección de bloqueo PAM del sistema, refresco del reloj al despertar, bloqueo opcional al iniciar (`general.lock_on_startup`) y tiempos de inactividad configurables (`[idle]` / pestaña `5:ENERGÍA` vía `swayidle`).
- **Shell totalmente autocontenida.** Daemon propio, superficies `evoker:*`, atajos aislados y archivos en espacio de usuario diseñados para no interferir con otras shells. Cambia limpio entre Evoker, iNiR o Noctalia con [niri-shell-switcher](https://github.com/Imperiumjervi/niri-shell-switcher).
- **Modo claro/oscuro adaptativo y temas aislados para apps.** Paleta WCAG AA extraída de tu wallpaper con selector `auto`/`dark`/`light` (`palette.scheme`, botón rápido en el Panel Rápido y superficies claras tintadas desde el fondo). Puede tematizar opcionalmente Kitty, Foot, Alacritty, `btop`, `rmpc`, GTK 3/4, Qt 5/6, Vesktop y Spicetify con respaldos automáticos y restauración limpia.
- **Bajo consumo de memoria.** `~20.6 MiB` PSS (`~10.1 MiB` private dirty) en sesión activa ([detalles](#uso-de-recursos)).
- **Todo en un solo binario de `9.5 MiB`.** Barras, lanzador (`APPS` con soporte Flatpak y `$XDG_DATA_DIRS`, `ASCII`, `CLIP`), galería de wallpapers, notificaciones, OSD, bandeja del sistema, panel rápido, MPRIS y letras sincronizadas, calendario y clima, widgets arrastrables, grabación de pantalla y ajustes GUI. Sin webview, sin Electron y sin QML.

## Inicio rápido

```sh
git clone https://github.com/Imperiumjervi/evoker-shell
cd evoker-shell
sh scripts/install.sh
```

Luego añade los atajos desde [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl). Revisa antes los [Requisitos](#instalación).

## Componentes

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
<td align="center"><img src="assets/preview/components/wallpaper-gallery.png" width="280"><br><sub><b>Galería de wallpapers y paleta WCAG AA</b></sub></td>
<td align="center"><img src="assets/preview/components/settings-gui.png" width="280"><br><sub><b>Panel de ajustes GUI</b></sub></td>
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
<td align="center"><img src="assets/preview/widgets/widget-now-playing.png" width="320"><br><sub><b>Widget Now Playing</b></sub></td>
</tr>
</table>

<sub>Arrastrables 1:1 en el escritorio, ajustados dentro de las barras y persistentes entre reinicios.</sub>

### Temas Opcionales y Aislados para Apps

<table>
<tr>
<td align="center"><img src="assets/preview/themes/theme-kitty-fish.png" width="280"><br><sub><b>Terminal Kitty y prompt Fish</b></sub></td>
<td align="center"><img src="assets/preview/themes/theme-spicetify.png" width="280"><br><sub><b>Spicetify (EvokerTUI)</b></sub></td>
<td align="center"><img src="assets/preview/themes/theme-vesktop.png" width="280"><br><sub><b>Vesktop (CSS dinámico)</b></sub></td>
</tr>
</table>

## Uso de recursos

Medido en CachyOS / Arch Linux (`x86_64`, Intel N100) con el binario release `v0.2.2` (`opt-level = 3`, `lto = "thin"`, `strip = "debuginfo"` para conservar backtraces legibles en `crash.log`).

| Métrica | Valor |
| --- | --- |
| Binario release | `9.5 MiB` |
| Sesión activa (`smaps_rollup`: barras, wallpaper, tray, MPRIS) | `~20.6 MiB` PSS / `~29.9 MiB` RSS / `~10.1 MiB` Private Dirty |
| Tras abrir y cerrar la galería (`~250` wallpapers, ventana `±6` + `malloc_trim`, 5 s post-cierre) | `~24.0 MiB` PSS / `~32.7 MiB` RSS / `~12.3 MiB` Private Dirty |
| Pruebas automatizadas (`evoker` + `evoker-core`) | `281` pasando (`236` + `45`) |
| Modularidad del workspace (gate CI) | `0` archivos `.rs` > 800 líneas |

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
- **Opcionales (el módulo se oculta limpio si faltan):** `pipewire-pulse` / `wpctl` / `pactl`, `brightnessctl`, `networkmanager`, `bluez`, `power-profiles-daemon`, `upower`, `wf-recorder`, `ffmpeg` (auto-remux `.mkv` a `.mp4`), `swayidle`, `btop`, `python3` (hooks de tematización).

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

**Configuración:** `~/.config/evoker/config.toml` ([plantilla](config/config.example.toml)) y `~/.config/evoker/swayidle.conf` ([plantilla](config/swayidle-evoker.example)).

## CLI / IPC

Controla el daemon activo con `evoker ctl <comando>` (`status`, `reload`, `launcher`, `gallery`, `wallpaper set`, `quick`, `media`, `lyrics`, `settings`, `widget`, `rec`, `lock`, …). Los atajos de ejemplo están en [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl).

<details>
<summary><b>Referencia completa de comandos</b></summary>

| Comando | Descripción |
| --- | --- |
| `evoker --version` / `-V` | Imprime la versión del binario |
| `evoker ctl status \| ping \| reload \| quit` | Estado JSON del daemon, ping, recarga de config y cierre limpio |
| `evoker ctl launcher toggle [apps\|ascii\|clip]` | Alterna el lanzador en una pestaña (`launcher close` para cerrar) |
| `evoker ctl gallery toggle` | Alterna la galería de wallpapers |
| `evoker ctl wallpaper set <ruta>` | Aplica un wallpaper y recalcula la paleta adaptativa |
| `evoker ctl palette [auto\|dark\|light\|toggle\|refresh]` | Cambia el esquema claro/oscuro/auto o recalcula la paleta (`palette scheme status` consulta el estado) |
| `evoker ctl bar toggle [top\|bottom]` | Alterna barra superior, inferior o ambas |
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
- **Construido con** [Niri](https://github.com/YaLTeR/niri), `smithay-client-toolkit`, `tiny-skia`, `cosmic-text`, `calloop` y `zbus`.
