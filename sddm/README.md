# Evoker Shell — Tema SDDM

Tema SDDM TUI 100 % opaco (`r = 0`, borde `1 px`, `JetBrains Mono`) adaptado directamente de la pantalla de bloqueo nativa de Evoker Shell (`crates/evoker/src/modules/lock.rs`), escrito en `QtQuick 2.15` puro (compatible con SDDM Qt6 y Qt5 sin dependencias externas de QML).

<p align="center">
  <img src="evoker/preview.png" alt="Evoker SDDM preview" width="680">
</p>

## Estructura

```text
sddm/
├── evoker/                  # Tema instalable en /usr/share/sddm/themes/evoker
│   ├── Main.qml             # Interfaz TUI completa (6 estados, faillock, multimonitor, energía)
│   ├── metadata.desktop     # Metadatos SDDM (QtVersion=6)
│   ├── theme.conf           # Paleta WCAG AA base
│   └── preview.png          # Miniatura oficial para selectores SDDM
└── preview/                 # Herramientas locales de prueba y vista previa Qt6
    ├── Preview.qml          # Vista previa interactiva (clave demo: "evoker")
    └── tst_evoker_sddm.qml  # Suite automatizada QtTest (offscreen)
```

## Sincronización dinámica de paleta

- SDDM corre como usuario `sddm` y no puede leer `~/.cache/evoker/palette.json`.
- Al instalar con `sh scripts/install-sddm.sh`, el tema (`Main.qml`, `metadata.desktop`, `theme.conf`) queda en `root:root 0644` y únicamente `/usr/share/sddm/themes/evoker/theme.conf.user` se asigna a tu usuario (`0644`).
- El hook `config/hooks/render-themes.py` actualiza `theme.conf.user` automáticamente cada vez que cambias de wallpaper en Evoker **sin pedir `sudo`**.

## Atajos de teclado

| Atajo | Acción |
| --- | --- |
| `Enter` | Iniciar sesión (o confirmar acción de energía pendiente) |
| `F2` / `Alt+U` | Cambiar usuario |
| `F3` / `Alt+S` | Cambiar sesión (`niri` preferida por defecto) |
| `Ctrl+U` / `Esc` | Limpiar contraseña (o cancelar confirmación de energía) |
| `F5` / `F6` / `F7` | Suspender / Reiniciar / Apagar (con confirmación inline `ENTER` / `ESC`) |

## Comandos

```sh
sh scripts/install-sddm.sh                  # instala tema, drop-in /etc/sddm.conf.d/10-evoker.conf y sync
sh scripts/install-sddm.sh --enable-service # instala y habilita sddm.service como gestor predeterminado (systemd)
sh scripts/install-sddm.sh --preview        # vista previa interactiva (sddm-greeter-qt6 o qml6)
sh scripts/install-sddm.sh --sync-only      # sincroniza paleta actual manualmente (sin sudo)
sh scripts/install-sddm.sh --test           # ejecuta pruebas automatizadas QtTest offscreen
sh scripts/install-sddm.sh --uninstall      # desinstala drop-in y tema limpiamente
```
