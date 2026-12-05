//! Where the official installer put BOINC on Windows.
//!
//! Its default folders are `Program Files\BOINC` and `ProgramData\BOINC` on
//! the system drive, which need not be `C:`, and the user may choose others.
//! The installer records the folders it used in the registry. The `C:`
//! defaults are only the fallback for when it recorded none.

const CLIENT_EXE_NAME: &str = "boinc.exe";
const DEFAULT_CLIENT_EXE: &str = r"C:\Program Files\BOINC\boinc.exe";
const INSTALL_DIR_VALUE: &str = "INSTALLDIR";
const DATA_DIR_VALUE: &str = "DATADIR";

/// Where to look for the client, in order. Meaningful on Windows only.
pub(crate) fn client_exe_candidates() -> Vec<String> {
    client_exe_candidates_for(recorded_value(INSTALL_DIR_VALUE).as_deref())
}

/// The data folder the installer recorded; `None` elsewhere than Windows.
pub(crate) fn data_dir() -> Option<String> {
    recorded_value(DATA_DIR_VALUE).map(|data_dir| without_trailing_separator(&data_dir))
}

/// Fails when the installer's record exists but can't be read. Discovery
/// can only take that for a missing record, which must not let Fresco
/// install over a BOINC it can't see.
#[cfg(target_os = "windows")]
pub(crate) fn check_record_readable() -> Result<(), String> {
    read_setup_value(INSTALL_DIR_VALUE)
        .map(|_| ())
        .map_err(|error| format!("Failed to check for an existing BOINC installation: {error}"))
}

/// A value the installer recorded; an unreadable one counts as missing.
fn recorded_value(name: &str) -> Option<String> {
    read_setup_value(name).ok().flatten()
}

fn client_exe_candidates_for(install_dir: Option<&str>) -> Vec<String> {
    let default_exe = DEFAULT_CLIENT_EXE.to_string();
    let Some(install_dir) = install_dir else {
        return vec![default_exe];
    };
    let recorded_exe = format!(r"{}\{CLIENT_EXE_NAME}", install_dir.trim_end_matches('\\'));
    if recorded_exe.eq_ignore_ascii_case(&default_exe) {
        return vec![default_exe];
    }
    vec![recorded_exe, default_exe]
}

/// Windows Installer ends folder paths with a backslash. Without it the
/// folder reads like the default Fresco shows and saves with connections;
/// a drive root keeps it.
fn without_trailing_separator(dir: &str) -> String {
    let trimmed = dir.trim_end_matches('\\');
    if trimmed.ends_with(':') {
        format!(r"{trimmed}\")
    } else {
        trimmed.to_string()
    }
}

/// `Ok(None)` when nothing is recorded.
#[cfg(target_os = "windows")]
fn read_setup_value(name: &str) -> std::io::Result<Option<String>> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

    const SETUP_KEY: &str = r"SOFTWARE\Space Sciences Laboratory, U.C. Berkeley\BOINC Setup";

    match RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(SETUP_KEY)
        .and_then(|key| key.get_value::<String, _>(name))
    {
        Ok(value) => Ok(Some(value).filter(|value| !value.is_empty())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(not(target_os = "windows"))]
fn read_setup_value(_name: &str) -> std::io::Result<Option<String>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_in_the_recorded_folder_first() {
        assert_eq!(
            client_exe_candidates_for(Some(r"D:\Program Files\BOINC\")),
            [r"D:\Program Files\BOINC\boinc.exe", DEFAULT_CLIENT_EXE]
        );
        assert_eq!(
            client_exe_candidates_for(Some(r"E:\Apps\BOINC")),
            [r"E:\Apps\BOINC\boinc.exe", DEFAULT_CLIENT_EXE]
        );
    }

    #[test]
    fn finds_the_client_in_a_recorded_drive_root() {
        assert_eq!(
            client_exe_candidates_for(Some(r"D:\")),
            [r"D:\boinc.exe", DEFAULT_CLIENT_EXE]
        );
    }

    #[test]
    fn falls_back_to_the_default_folder_on_c() {
        assert_eq!(client_exe_candidates_for(None), [DEFAULT_CLIENT_EXE]);
    }

    #[test]
    fn tries_the_default_folder_once_when_it_was_recorded() {
        assert_eq!(
            client_exe_candidates_for(Some(r"c:\program files\boinc\")),
            [DEFAULT_CLIENT_EXE]
        );
    }

    #[test]
    fn data_folder_drops_the_installer_trailing_backslash() {
        assert_eq!(
            without_trailing_separator(r"D:\ProgramData\BOINC\"),
            r"D:\ProgramData\BOINC"
        );
        assert_eq!(
            without_trailing_separator(r"C:\ProgramData\BOINC"),
            r"C:\ProgramData\BOINC"
        );
    }

    #[test]
    fn data_folder_in_a_drive_root_keeps_its_backslash() {
        assert_eq!(without_trailing_separator(r"D:\"), r"D:\");
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn records_nothing_outside_windows() {
        assert_eq!(client_exe_candidates(), [DEFAULT_CLIENT_EXE]);
        assert_eq!(data_dir(), None);
    }
}
