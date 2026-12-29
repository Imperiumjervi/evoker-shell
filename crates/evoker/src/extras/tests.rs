//! Isolated unit tests for the Evoker Extras manager (never touches real `$HOME`).

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn temp_extras_paths(tag: &str) -> (PathBuf, ExtrasPaths) {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "evoker-extras-test-{tag}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create temp root");
    let paths = ExtrasPaths::from_temp_root(&root);
    (root, paths)
}

#[test]
fn extras_install_reinstall_remove_and_restore_backup_in_temp_dir() {
    let (root, paths) = temp_extras_paths("lifecycle");
    let palette = Palette::default_fixed();

    // Seed pre-existing user nvim colorscheme so we can verify backup + restore.
    let nvim_colors = paths.themed_paths().nvim_colors();
    fs::create_dir_all(nvim_colors.parent().unwrap()).expect("create nvim colors dir");
    fs::write(&nvim_colors, "-- user custom theme\n").expect("seed user file");

    // 1. Install Neovim extra.
    let msg = install_extra(&paths, ExtraId::Neovim, &palette, false).expect("install nvim");
    assert!(msg.contains("lazy.nvim"));
    assert_eq!(
        probe_extra(&paths, ExtraId::Neovim).status,
        ExtraStatus::Installed
    );
    assert!(paths.manifest_path(ExtraId::Neovim).is_file());
    let installed_content = fs::read_to_string(&nvim_colors).expect("read installed");
    assert_ne!(installed_content, "-- user custom theme\n");

    // 2. Reinstall refreshes files while preserving the original user backup.
    install_extra(&paths, ExtraId::Neovim, &palette, true).expect("reinstall nvim");
    assert_eq!(
        probe_extra(&paths, ExtraId::Neovim).status,
        ExtraStatus::Installed
    );

    // 3. Remove cleans managed files and restores the user's original file intact.
    remove_extra(&paths, ExtraId::Neovim).expect("remove nvim");
    assert!(!paths.manifest_path(ExtraId::Neovim).is_file());
    let restored = fs::read_to_string(&nvim_colors).expect("read restored");
    assert_eq!(restored, "-- user custom theme\n");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rmpc_extra_and_on_song_change_toggle_preserve_clean_install_and_remove() {
    let (root, paths) = temp_extras_paths("rmpc");
    let palette = Palette::default_fixed();

    install_extra(&paths, ExtraId::Rmpc, &palette, false).expect("install rmpc");
    assert_eq!(
        probe_extra(&paths, ExtraId::Rmpc).status,
        ExtraStatus::Installed
    );
    assert!(!probe_extra(&paths, ExtraId::Rmpc).rmpc_on_song_change);

    set_rmpc_on_song_change(&paths, &palette, true).expect("enable on_song_change");
    assert!(paths.rmpc_hook_path().is_file());
    assert!(probe_extra(&paths, ExtraId::Rmpc).rmpc_on_song_change);
    let conf = fs::read_to_string(paths.themed_paths().rmpc_conf()).expect("read rmpc config");
    assert!(conf.contains("on_song_change: ["));

    set_rmpc_on_song_change(&paths, &palette, false).expect("disable on_song_change");
    assert!(!paths.rmpc_hook_path().is_file());
    let conf_off = fs::read_to_string(paths.themed_paths().rmpc_conf()).expect("read rmpc config");
    assert!(!conf_off.contains("on_song_change: ["));

    remove_extra(&paths, ExtraId::Rmpc).expect("remove rmpc");
    assert!(!paths.manifest_path(ExtraId::Rmpc).is_file());
    assert!(!paths.themed_paths().rmpc_conf().is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn sddm_extra_installs_and_removes_cleanly_in_temp_dir_and_greeter_is_not_an_extra() {
    let (root, paths) = temp_extras_paths("sddm");
    let palette = Palette::default_fixed();

    // Greeter is built-in by default and must never appear in Extras.
    assert!(ExtraId::ALL.iter().all(|id| !id.slug().contains("greeter")));
    assert!(evoker_core::config::Config::default().greeter.enabled);

    install_extra(&paths, ExtraId::Sddm, &palette, false).expect("install sddm");
    assert!(paths.sddm_theme_dir.join("Main.qml").is_file());
    assert!(paths.sddm_dropin_file.is_file());
    assert_eq!(
        probe_extra(&paths, ExtraId::Sddm).status,
        ExtraStatus::Installed
    );

    remove_extra(&paths, ExtraId::Sddm).expect("remove sddm");
    assert!(!paths.sddm_theme_dir.join("Main.qml").is_file());
    assert!(!paths.sddm_dropin_file.is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn toggling_rmpc_hook_before_install_fails_without_creating_manifest() {
    let (root, paths) = temp_extras_paths("rmpc-hook-not-installed");
    let palette = Palette::default_fixed();

    assert!(set_rmpc_on_song_change(&paths, &palette, true).is_err());
    assert!(!paths.manifest_path(ExtraId::Rmpc).is_file());
    assert_ne!(
        probe_extra(&paths, ExtraId::Rmpc).status,
        ExtraStatus::Installed
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn walls_extra_install_and_remove_preserves_user_wallpapers_and_collections() {
    let (root, paths) = temp_extras_paths("walls");
    let palette = Palette::default_fixed();

    // Stage a stub executable inside the extra's data dir (no cargo invocation during unit test).
    let staged = paths.extra_dir(ExtraId::Walls).join("evoker-walls");
    fs::create_dir_all(staged.parent().unwrap()).expect("stage dir");
    fs::write(&staged, "#!/bin/sh\necho 'evoker-walls 0.3.1'\n").expect("stage stub");

    // Seed user wallpaper + collection that uninstall MUST NEVER delete.
    let wall_file = root.join("Pictures/Wallpapers/keep-me.png");
    let col_file = paths.config_home.join("evoker/walls/collections/favs.toml");
    fs::create_dir_all(wall_file.parent().unwrap()).unwrap();
    fs::create_dir_all(col_file.parent().unwrap()).unwrap();
    fs::write(&wall_file, "png-data").unwrap();
    fs::write(&col_file, "name = \"favs\"\n").unwrap();

    assert_eq!(
        probe_extra(&paths, ExtraId::Walls).status,
        ExtraStatus::NotInstalled
    );

    let msg = install_extra(&paths, ExtraId::Walls, &palette, false).expect("install walls");
    assert!(msg.contains("evoker-walls"));
    assert_eq!(
        probe_extra(&paths, ExtraId::Walls).status,
        ExtraStatus::Installed
    );
    assert!(paths.bin_dir.join("evoker-walls").is_file());
    assert!(
        paths
            .data_home
            .join("applications/evoker-walls.desktop")
            .is_file()
    );
    assert!(paths.manifest_path(ExtraId::Walls).is_file());

    remove_extra(&paths, ExtraId::Walls).expect("remove walls");
    assert_eq!(
        probe_extra(&paths, ExtraId::Walls).status,
        ExtraStatus::NotInstalled
    );
    assert!(!paths.bin_dir.join("evoker-walls").is_file());
    assert!(
        !paths
            .data_home
            .join("applications/evoker-walls.desktop")
            .is_file()
    );
    assert!(!paths.manifest_path(ExtraId::Walls).is_file());
    // User wallpapers & collections stay untouched!
    assert!(wall_file.is_file());
    assert!(col_file.is_file());

    let _ = fs::remove_dir_all(&root);
}
