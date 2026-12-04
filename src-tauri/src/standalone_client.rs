//! Per-user BOINC client on macOS.
//!
//! Fresco installs the official command-line build of the BOINC client into
//! the user's own data directory: no installer, no BOINC Manager and no
//! administrator password. The price is BOINC's app sandbox — it relies on
//! the dedicated `boinc_master` / `boinc_project` accounts that only an
//! administrator can create, so this client has to run with `--insecure`
//! and science apps run under the current user's account.

use std::path::{Path, PathBuf};

const CLIENT_EXE_NAME: &str = "boinc";
/// Mirrors the system-wide `/Library/Application Support/BOINC Data` of the
/// official installer, but inside the user's home directory.
const USER_DATA_DIR_IN_HOME: &str = "Library/Application Support/BOINC Data";
const INSECURE_FLAG: &str = "--insecure";

// Update the URL and the checksum together when moving to a newer client.
#[cfg(target_os = "macos")]
const CLIENT_DMG_URL: &str =
    "https://boinc.berkeley.edu/dl/boinc_8.2.11_universal-apple-darwin.dmg";
/// Pinned so that a tampered or swapped download is rejected before it is mounted.
#[cfg(target_os = "macos")]
const CLIENT_DMG_SHA256: &str =
    "0792f72d6670af2cb35de4c29ec1d8a501bbf233e7e608d24bb90643df14d73d";
/// Folder inside the DMG whose contents belong in the BOINC data directory.
#[cfg(target_os = "macos")]
const DMG_PAYLOAD_DIR: &str = "move_to_boinc_dir";
/// Lives inside the data directory so the final moves stay on one volume.
#[cfg(target_os = "macos")]
const STAGING_DIR_NAME: &str = ".fresco-client-install";
#[cfg(target_os = "macos")]
const CLIENT_DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

fn user_data_dir_in(home: &Path) -> PathBuf {
    home.join(USER_DATA_DIR_IN_HOME)
}

/// Data directory of the per-user client; `None` on platforms where Fresco
/// doesn't install one.
pub(crate) fn user_data_dir() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| user_data_dir_in(Path::new(&home)))
}

pub(crate) fn client_exe() -> Option<PathBuf> {
    user_data_dir().map(|data_dir| data_dir.join(CLIENT_EXE_NAME))
}

pub(crate) fn is_standalone_client(exe: &Path) -> bool {
    client_exe().is_some_and(|client| client == exe)
}

/// Extra arguments the client at `exe` needs in order to start.
pub(crate) fn launch_args(exe: &Path) -> &'static [&'static str] {
    if is_standalone_client(exe) {
        &[INSECURE_FLAG]
    } else {
        &[]
    }
}

// Windows has its own installer (`windows_installer`).
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) async fn install() -> Result<(), String> {
    Err("macOS-only".to_string())
}

#[cfg(target_os = "macos")]
pub(crate) async fn install() -> Result<(), String> {
    let data_dir =
        user_data_dir().ok_or_else(|| "Cannot locate the home directory".to_string())?;
    // Never overwrite a client that may be running.
    if data_dir.join(CLIENT_EXE_NAME).exists() {
        return Ok(());
    }

    let dmg = std::env::temp_dir().join("fresco_boinc_client.dmg");
    let _ = std::fs::remove_file(&dmg);

    let install_result = download_and_install(&dmg, &data_dir).await;
    let _ = std::fs::remove_file(&dmg);
    install_result
}

#[cfg(target_os = "macos")]
async fn download_and_install(dmg: &Path, data_dir: &Path) -> Result<(), String> {
    let dmg_bytes = crate::verified_download::download(
        CLIENT_DMG_URL,
        CLIENT_DMG_SHA256,
        CLIENT_DOWNLOAD_TIMEOUT,
    )
    .await?;
    std::fs::write(dmg, dmg_bytes).map_err(|e| format!("Failed to save the BOINC download: {e}"))?;

    let mount = crate::updater::hdiutil_attach(dmg)?;
    let copy_result = copy_payload(&Path::new(&mount).join(DMG_PAYLOAD_DIR), data_dir);
    let _ = crate::updater::hdiutil_detach(&mount);
    copy_result
}

#[cfg(target_os = "macos")]
fn copy_payload(payload_dir: &Path, data_dir: &Path) -> Result<(), String> {
    if !payload_dir.join(CLIENT_EXE_NAME).exists() {
        return Err("The BOINC download does not contain the client".to_string());
    }

    let staging_dir = data_dir.join(STAGING_DIR_NAME);
    let _ = std::fs::remove_dir_all(&staging_dir);
    crate::updater::ditto(payload_dir, &staging_dir)?;

    let publish_result = publish_staged_files(&staging_dir, data_dir);
    let _ = std::fs::remove_dir_all(&staging_dir);
    publish_result
}

/// Moves the staged files into the data directory, the client last. Its
/// presence is what marks BOINC as installed, so an interrupted install must
/// never leave it behind without the files it depends on.
#[cfg(target_os = "macos")]
fn publish_staged_files(staging_dir: &Path, data_dir: &Path) -> Result<(), String> {
    let entries = std::fs::read_dir(staging_dir)
        .map_err(|e| format!("Failed to read the staged BOINC client: {e}"))?;
    for entry in entries {
        let file_name = entry
            .map_err(|e| format!("Failed to read the staged BOINC client: {e}"))?
            .file_name();
        if file_name == CLIENT_EXE_NAME {
            continue;
        }
        replace_entry(&staging_dir.join(&file_name), &data_dir.join(&file_name))?;
    }
    replace_entry(
        &staging_dir.join(CLIENT_EXE_NAME),
        &data_dir.join(CLIENT_EXE_NAME),
    )
}

#[cfg(target_os = "macos")]
fn replace_entry(source: &Path, destination: &Path) -> Result<(), String> {
    // `rename` replaces a file atomically but refuses a non-empty directory.
    if destination.is_dir() {
        std::fs::remove_dir_all(destination)
            .map_err(|e| format!("Failed to replace {}: {e}", destination.display()))?;
    }
    std::fs::rename(source, destination)
        .map_err(|e| format!("Failed to install {}: {e}", destination.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_data_dir_lives_in_the_home_library() {
        assert_eq!(
            user_data_dir_in(Path::new("/Users/alice")),
            Path::new("/Users/alice/Library/Application Support/BOINC Data")
        );
    }

    #[test]
    fn launch_args_are_empty_for_a_system_wide_client() {
        let system_client = Path::new("/Applications/BOINCManager.app/Contents/Resources/boinc");
        assert!(launch_args(system_client).is_empty());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[tokio::test]
    async fn install_errors_on_non_macos() {
        assert_eq!(install().await.unwrap_err(), "macOS-only");
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use super::*;

        const SWITCHER_DIR: &str = "switcher";

        fn create_payload() -> tempfile::TempDir {
            let payload = tempfile::tempdir().unwrap();
            std::fs::write(payload.path().join(CLIENT_EXE_NAME), "client").unwrap();
            std::fs::create_dir(payload.path().join(SWITCHER_DIR)).unwrap();
            std::fs::write(payload.path().join(SWITCHER_DIR).join("switcher"), "switcher").unwrap();
            payload
        }

        #[test]
        fn standalone_client_starts_without_the_sandbox() {
            let client = client_exe().unwrap();
            assert!(is_standalone_client(&client));
            assert_eq!(launch_args(&client), [INSECURE_FLAG]);
        }

        #[test]
        fn copy_payload_installs_the_client_into_a_new_data_dir() {
            let payload = create_payload();
            let home = tempfile::tempdir().unwrap();
            let data_dir = user_data_dir_in(home.path());

            copy_payload(payload.path(), &data_dir).unwrap();

            assert!(data_dir.join(CLIENT_EXE_NAME).exists());
            assert!(data_dir.join(SWITCHER_DIR).join("switcher").exists());
            assert!(!data_dir.join(STAGING_DIR_NAME).exists());
        }

        #[test]
        fn copy_payload_keeps_existing_boinc_data() {
            let payload = create_payload();
            let home = tempfile::tempdir().unwrap();
            let data_dir = user_data_dir_in(home.path());
            std::fs::create_dir_all(data_dir.join("projects")).unwrap();
            std::fs::write(data_dir.join("gui_rpc_auth.cfg"), "secret").unwrap();

            copy_payload(payload.path(), &data_dir).unwrap();

            assert!(data_dir.join(CLIENT_EXE_NAME).exists());
            assert!(data_dir.join("projects").is_dir());
            assert_eq!(
                std::fs::read_to_string(data_dir.join("gui_rpc_auth.cfg")).unwrap(),
                "secret"
            );
        }

        #[test]
        fn copy_payload_rejects_a_download_without_the_client() {
            let payload = tempfile::tempdir().unwrap();
            std::fs::write(payload.path().join("README"), "no client here").unwrap();
            let home = tempfile::tempdir().unwrap();
            let data_dir = user_data_dir_in(home.path());

            let err = copy_payload(payload.path(), &data_dir).unwrap_err();

            assert_eq!(err, "The BOINC download does not contain the client");
            assert!(!data_dir.exists());
        }

        #[test]
        fn interrupted_install_leaves_no_client_behind() {
            let payload = create_payload();
            let home = tempfile::tempdir().unwrap();
            let data_dir = user_data_dir_in(home.path());
            // A plain file where the `switcher` folder belongs makes that move fail.
            std::fs::create_dir_all(&data_dir).unwrap();
            std::fs::write(data_dir.join(SWITCHER_DIR), "in the way").unwrap();

            let result = copy_payload(payload.path(), &data_dir);

            assert!(result.is_err());
            assert!(!data_dir.join(CLIENT_EXE_NAME).exists());
        }
    }
}
