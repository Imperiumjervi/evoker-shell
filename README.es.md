[English](README.md) | **Español**

# Evoker Shell

![Rust](https://img.shields.io/badge/Rust-edici%C3%B3n_2024-orange?style=flat-square)
![Wayland / Niri](https://img.shields.io/badge/Wayland-Niri-blue?style=flat-square)
![Licencia: GPL-3.0](https://img.shields.io/badge/Licencia-GPL--3.0-green?style=flat-square)
![Lanzamiento](https://img.shields.io/badge/release-v0.1.0-informational?style=flat-square)

Shell de escritorio Wayland ultraligera en un único binario escrita en Rust puro (`smithay-client-toolkit`, `tiny-skia`, `cosmic-text`), diseñada específicamente para el compositor [Niri](https://github.com/YaLTeR/niri).  
Autocontenida a nivel de usuario con paletas adaptativas WCAG AA, cero sobrecarga de webview/Electron y control IPC instantáneo mediante `evoker ctl`.

---

## Consumo de Recursos Verificado

Medido en Arch Linux / CachyOS (`x86_64`) con el binario release optimizado y sin símbolos (`lto = "fat"`, `opt-level = "s"`, `codegen-units = 1`):

| Métrica | Valor | Notas |
| --- | --- | --- |
| **Binario Release** | **7.18 MiB** (`7,530,384 B`) | Único binario ELF optimizado (`target/release/evoker`) |
| **Daemon en vivo (tras reinicio)** | **~15.6 MiB PSS** / **~24.8 MiB RSS** | Sesión activa con barras, wallpaper, MPRIS, D-Bus y tray (`4.9 MiB` Private Dirty) |
| **Auditoría aislada (`measure-rss.fish`)** | **~11.4 MiB PSS** / **~16.6 MiB RSS** | **0 kB** de deriva en ventana de 60 s en reposo |
| **Suite de pruebas** | **237 tests unitarios** | Todos en verde (`cargo test --workspace`) |

![Consumo real en vivo](assets/preview/02-real-metrics.png)

---

## Componentes y Previews

### Barras de Escritorio y Wallpaper (`evoker:bar-top`, `evoker:bar-bottom`, `evoker:wallpaper`)
Barra superior (workspaces, apps activas, reloj, batería, bandeja del sistema, perfil de energía, panel rápido y energía) y barra inferior (telemetría CPU/RAM, lanzador, ticker MPRIS, `CAP`/`REC`, volumen), sobre fondo Wayland nativo compatible con backdrop de Niri.

![Barras de escritorio y wallpaper](assets/preview/01-desktop-bars.png)

### Lanzador (`evoker:launcher` — `APPS` / `ASCII` / `CLIP`)
Lanzador rápido orientado a teclado con tres pestañas: aplicaciones `.desktop`, emoticonos ASCII e historial nativo del portapapeles Wayland (`wlr-data-control`).

![Lanzador](assets/preview/03-launcher.png)

### Galería de Wallpapers y Paleta WCAG AA (`evoker:gallery`)
Galería en cascada con extracción automática de paleta con contraste WCAG AA verificado y muestras en vivo.

![Galería de wallpapers](assets/preview/04-gallery.png)

### Panel Rápido (`evoker:quick`)
Panel unificado para No Molestar (DND), Caffeine (inhibidor de bloqueo), perfil de energía, Wi-Fi (`NetworkManager`) y Bluetooth (`BlueZ`).

![Panel rápido](assets/preview/05-quick-panel.png)

### Calendario y Clima (`evoker:calendar`)
Calendario mensual interactivo con pronóstico Open-Meteo y caché acotada en disco (`8 MiB` máximo).

![Calendario y clima](assets/preview/06-calendar-weather.png)

### Reproductor MPRIS y Letras (`evoker:media`, `evoker:lyrics`)
Popup interactivo Now Playing con carátula, barra de progreso, controles de reproducción y visor de letras sincronizadas `.lrc` / LRCLIB.

![Reproductor MPRIS](assets/preview/07-media-lyrics.png)

### Popups de Audio y Métricas (`evoker:audio`, `evoker:metrics`)
Control de volumen, silencio, selector de salida de audio, brillo de pantalla y desglose en vivo de CPU/RAM/temperatura.

![Popup de audio y brillo](assets/preview/08-audio-metrics.png)

### Menú de Energía y Sesión (`evoker:power`)
Modal con confirmación para Bloquear, Cerrar sesión (`niri`), Suspender, Reiniciar y Apagar, más acceso directo a `btop`.

![Menú de energía](assets/preview/09-power-menu.png)

### Componentes Adicionales Integrados
- **Notificaciones y OSD (`org.freedesktop.Notifications`)**: Pila de notificaciones con filtro DND y avisos OSD de volumen, brillo y perfil.
- **Bandeja del sistema (SNI)**: Soporte StatusNotifierWatcher/Item con menú desplegable (`evoker:tray`).
- **Pantalla de bloqueo PAM nativa**: Superficie Wayland `ext-session-lock-v1` con autenticación PAM directa (no capturable por diseño).
- **Captura y grabación (`CAP` / `REC`)**: Capturas interactivas/pantalla/ventana mediante `niri msg` y grabación de pantalla con `wf-recorder`.

---

## Distros Compatibles y Paquetes Necesarios

### Dependencias de compilación
`rust` (edición 2024 / Cargo), `pkg-config`, cabeceras de `pam`, `libpulse` (opcional con `--no-default-features`) y `libxkbcommon`.

### Dependencias en ejecución
- **Obligatorias**: `niri`, `fish` (para scripts de instalación/desinstalación), fuente `JetBrains Mono`.
- **Opcionales (degradación limpia si faltan)**: `pipewire-pulse` (audio), `networkmanager` (Wi-Fi), `bluez` (Bluetooth), `power-profiles-daemon` (perfiles de energía), `upower` (batería), `wf-recorder` (grabación), `swayidle` (autobloqueo/DPMS), `mpd-mpris` (MPD), `btop` (monitor en terminal).

| Distribución | Estado | Paquetes de compilación | Paquetes en ejecución y opcionales |
| --- | --- | --- | --- |
| **Arch Linux / CachyOS** | Verificado | `rust pkgconf pam libpulse libxkbcommon` | `niri fish ttf-jetbrains-mono` + opcionales: `pipewire-pulse networkmanager bluez power-profiles-daemon upower wf-recorder swayidle btop` |
| **Fedora (41+)** | Compatible | `rust cargo pkgconf-pkg-config pam-devel pulseaudio-libs-devel libxkbcommon-devel` | `niri fish jetbrains-mono-fonts` + opcionales: `pipewire-pulseaudio NetworkManager bluez power-profiles-daemon upower wf-recorder swayidle btop` |
| **Debian (Testing/Sid) / Ubuntu (24.04+)** | Compatible | `rustc cargo pkg-config libpam0g-dev libpulse-dev libxkbcommon-dev` | `niri fish fonts-jetbrains-mono` + opcionales: `pipewire-pulse network-manager bluez power-profiles-daemon upower wf-recorder swayidle btop` |
| **openSUSE Tumbleweed** | Compatible | `rust cargo pkgconf pam-devel libpulse-devel libxkbcommon-devel` | `niri fish jetbrains-mono-fonts` + opcionales: `pipewire-pulseaudio NetworkManager bluez power-profiles-daemon upower wf-recorder swayidle btop` |

> **Compilar sin PulseAudio / `libpulse`:** usa `cargo build --release -p evoker --no-default-features` para desactivar limpiamente la feature `audio`.

---

## Instalación y Desinstalación

Instalación a nivel de usuario (sin `sudo` y guiada por manifiesto):

```fish
# Compila el binario release e instala en ~/.local/bin/evoker
./scripts/install.fish

# Omite la compilación si target/release/evoker ya existe
./scripts/install.fish --skip-build

# Desinstalación limpia (conserva ~/.config/evoker por defecto)
./scripts/uninstall.fish

# Desinstalación completa incluyendo archivos de configuración
./scripts/uninstall.fish --purge-config
```

- **Rutas de configuración**:
  - `~/.config/evoker/config.toml` (plantilla: [`config/config.example.toml`](config/config.example.toml))
  - `~/.config/evoker/swayidle.conf` (plantilla: [`config/swayidle-evoker.example`](config/swayidle-evoker.example))
- **Integración con `niri-shell-switcher`**: `install.fish` instala automáticamente el adaptador [`evoker.fish`](config/niri-shell-switcher-evoker.fish) si detecta `niri-shell-switcher` bajo `$HOME`, sin modificar `config.kdl` ni otras shells.

---

## CLI / IPC (`evoker ctl`) y Atajos

Controla el daemon en ejecución a través de `$XDG_RUNTIME_DIR/evoker/ipc.sock`:

| Comando | Descripción |
| --- | --- |
| `evoker ctl status \| ping \| reload \| quit` | Estado JSON del daemon, ping, recarga de config y cierre limpio |
| `evoker ctl launcher toggle [apps\|ascii\|clip]` | Alterna el lanzador en una pestaña (`launcher close` para cerrar) |
| `evoker ctl gallery toggle` | Alterna la galería de wallpapers |
| `evoker ctl wallpaper set <ruta>` | Aplica un wallpaper y recalcula la paleta adaptativa |
| `evoker ctl bar toggle [top\|bottom]` | Alterna barra superior, inferior o ambas |
| `evoker ctl quick toggle` | Alterna el Panel Rápido (`dnd`, `caffeine`, `wifi`, `bluetooth` aceptan `on\|off\|toggle\|status`) |
| `evoker ctl calendar toggle` / `weather refresh` | Alterna calendario/clima o fuerza actualización del clima |
| `evoker ctl media [toggle\|play-pause\|next\|prev]` | Alterna Now Playing o controla MPRIS (`lyrics toggle` para letras) |
| `evoker ctl audio toggle` / `metrics toggle` | Alterna popup de Audio/Brillo o de Métricas |
| `evoker ctl power toggle` / `power-profile toggle` | Alterna menú de Energía o rota el perfil de energía |
| `evoker ctl cap [ui\|screen\|window]` | Toma captura de pantalla vía Niri |
| `evoker ctl rec [toggle\|start\|stop\|status]` | Controla grabación de pantalla con `wf-recorder` |
| `evoker ctl lock` | Bloquea la sesión con `ext-session-lock-v1` + PAM nativo |

Consulta [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl) para ejemplos de atajos y reglas de capa en Niri.

---

## Licencia

Distribuido bajo licencia **GNU General Public License v3.0 (GPL-3.0-only)**. Consulta el texto completo en [`LICENSE`](LICENSE).
