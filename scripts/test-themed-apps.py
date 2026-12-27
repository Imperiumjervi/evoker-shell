#!/usr/bin/env python3
"""Pruebas unitarias e integración aislada para las apps tematizadas (opt-in)."""
import json
import os
import pathlib
import stat
import subprocess
import sys
import tempfile

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
INSTALLER = REPO_ROOT / "scripts/install-apps.sh"
RENDER_HOOK = REPO_ROOT / "config/hooks/render-themes.py"


def make_mock_bin(bin_dir: pathlib.Path, name: str) -> None:
    script = bin_dir / name
    script.write_text(
        "#!/bin/sh\n"
        f'printf "{name}: %s\\n" "$*"\n',
        encoding="utf-8",
    )
    script.chmod(script.stat().st_mode | stat.S_IXUSR)


def run(cmd, env):
    res = subprocess.run(cmd, env=env, text=True, capture_output=True)
    if res.returncode != 0:
        raise AssertionError(
            f"Comando falló ({res.returncode}): {cmd}\nSTDOUT:\n{res.stdout}\nSTDERR:\n{res.stderr}"
        )
    return res.stdout


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="evoker-apps-test-") as td:
        root = pathlib.Path(td)
        home = root / "home"
        runtime = root / "runtime"
        mock_bin = root / "mock-bin"
        prefix = home / ".local"
        home.mkdir()
        runtime.mkdir()
        mock_bin.mkdir()
        make_mock_bin(mock_bin, "fastfetch")
        make_mock_bin(mock_bin, "rmpc")

        env = os.environ.copy()
        env["HOME"] = str(home)
        env["XDG_CONFIG_HOME"] = str(home / ".config")
        env["XDG_CACHE_HOME"] = str(home / ".cache")
        env["XDG_STATE_HOME"] = str(home / ".local/state")
        env["XDG_RUNTIME_DIR"] = str(runtime)
        env["PREFIX"] = str(prefix)
        env["PATH"] = f"{prefix / 'bin'}:{mock_bin}:{env.get('PATH', '')}"

        # Paleta clara sintética para validar contraste WCAG en rmpc + colores en fastfetch
        cache_dir = home / ".cache/evoker"
        cache_dir.mkdir(parents=True)
        light_pal = {
            "bg": "#F2E7EC",
            "surface": "#E8D4DE",
            "chip_bg": "#E1C3D1",
            "border": "#B895A5",
            "fg": "#1E1720",
            "muted": "#665564",
            "accent1": "#F4D03F",
            "accent2": "#2E86AB",
        }
        (cache_dir / "palette.json").write_text(json.dumps(light_pal), encoding="utf-8")

        # Crear archivo previo de nvim para verificar respaldo y restauración
        nvim_colors = home / ".config/nvim/colors/evoker.lua"
        nvim_colors.parent.mkdir(parents=True)
        nvim_colors.write_text("-- original user theme\n", encoding="utf-8")

        # 1. Instalar las 3 apps (opt-in)
        run(["sh", str(INSTALLER), "--all"], env)

        # 2. Verificar fastfetch config: solo logo de distro (type=auto), colores de palette.json
        ff_cfg_path = home / ".config/evoker/fastfetch/config.jsonc"
        ff_user_path = home / ".config/evoker/fastfetch/user.json"
        assert ff_cfg_path.is_file(), "falta config.jsonc de fastfetch"
        assert ff_user_path.is_file(), "falta user.json editable de fastfetch"
        ff_cfg = json.loads(ff_cfg_path.read_text(encoding="utf-8"))
        assert ff_cfg["logo"]["type"] == "auto", ff_cfg["logo"]
        assert "source" not in ff_cfg["logo"], "no debe fijar imagen/source por defecto"
        assert ff_cfg["logo"]["color"]["1"] == "#F4D03F"
        assert ff_cfg["logo"]["color"]["2"] == "#2E86AB"
        assert ff_cfg["display"]["color"]["keys"] == "#F4D03F"
        assert ff_cfg["display"]["color"]["title"] == "#2E86AB"
        assert "output" not in ff_cfg["display"]["color"]

        # 3. Verificar customización en user.json preservada tras recarga de paleta
        ff_user_path.write_text(
            json.dumps(
                {
                    "logo_type": "small",
                    "separator": " │ ",
                    "key_width": 6,
                    "padding": {"top": 0, "left": 1, "right": 2},
                    "modules": ["title", "os", "wm", {"type": "battery", "key": "PWR"}],
                }
            ),
            encoding="utf-8",
        )
        run(["python3", str(RENDER_HOOK), "--only-fastfetch"], env)
        ff_cfg_custom = json.loads(ff_cfg_path.read_text(encoding="utf-8"))
        assert ff_cfg_custom["logo"]["type"] == "small"
        assert ff_cfg_custom["display"]["separator"] == " │ "
        assert ff_cfg_custom["display"]["key"]["width"] == 6
        assert ff_cfg_custom["logo"]["padding"] == {"top": 0, "left": 1, "right": 2}
        assert len(ff_cfg_custom["modules"]) == 4
        assert ff_cfg_custom["modules"][3] == {"type": "battery", "key": "PWR"}

        # 4. Verificar rmpc theme: contraste oscuro (#11161D) sobre accent1 claro (#F4D03F) + bordes dobles
        rmpc_theme = (home / ".config/evoker/rmpc/themes/evoker.ron").read_text(encoding="utf-8")
        assert 'current_item_style: (fg: "#11161D", bg: "#F4D03F", modifiers: "Bold")' in rmpc_theme
        assert 'active_style: (fg: "#11161D", bg: "#F4D03F", modifiers: "Bold")' in rmpc_theme
        assert 'border_symbols: Double' in rmpc_theme
        assert 'bar_symbols: [\'⡀\', \'⣀\', \'⣄\', \'⣤\', \'⣦\', \'⣶\', \'⣷\', \'⣿\']' in rmpc_theme

        # 5. Verificar wrappers activos SOLO cuando Evoker está activo
        out_inactive_ff = run([str(prefix / "bin/evoker-fastfetch"), "--logo-type", "small"], env)
        assert "-c " not in out_inactive_ff, f"fastfetch no debe activarse fuera de Evoker: {out_inactive_ff}"

        out_inactive_rmpc = run([str(prefix / "bin/evoker-rmpc"), "status"], env)
        assert "--config " not in out_inactive_rmpc, f"rmpc no debe activarse fuera de Evoker: {out_inactive_rmpc}"

        # Activar bandera de Evoker activo
        state_flag = home / ".local/state/evoker/theme-active"
        state_flag.parent.mkdir(parents=True, exist_ok=True)
        state_flag.write_text("1\n", encoding="utf-8")

        out_active_ff = run([str(prefix / "bin/evoker-fastfetch")], env)
        assert f"-c {ff_cfg_path}" in out_active_ff, out_active_ff

        # Si el usuario pasa -c explícito, respetar su config aunque Evoker esté activo
        out_explicit_ff = run([str(prefix / "bin/evoker-fastfetch"), "-c", "/tmp/mio.jsonc"], env)
        assert str(ff_cfg_path) not in out_explicit_ff, out_explicit_ff

        out_active_rmpc = run([str(prefix / "bin/evoker-rmpc")], env)
        assert f"--config {home / '.config/evoker/rmpc/config.ron'}" in out_active_rmpc, out_active_rmpc

        # 6. Verificar --status
        status_out = run(["sh", str(INSTALLER), "--status"], env)
        assert "[OK] rmpc" in status_out
        assert "[OK] lazy.nvim" in status_out
        assert "[OK] fastfetch" in status_out

        # 7. Verificar --uninstall y restauración del respaldo de nvim
        run(["sh", str(INSTALLER), "--uninstall"], env)
        assert not (prefix / "bin/evoker-fastfetch").exists()
        assert not (prefix / "bin/evoker-rmpc").exists()
        assert not ff_cfg_path.exists()
        assert ff_user_path.exists(), "user.json debe conservarse al desinstalar"
        assert nvim_colors.read_text(encoding="utf-8") == "-- original user theme\n"

    print("OK: todas las pruebas de apps tematizadas (rmpc, lazy.nvim, fastfetch) pasaron.")


if __name__ == "__main__":
    main()
