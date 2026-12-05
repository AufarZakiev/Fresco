//! System-wide BOINC on Windows, installed from the official package.
//!
//! BOINC publishes only setup programs for Windows. Each one is a launcher
//! with the real Windows Installer package embedded as a resource: it
//! unpacks the package, hands it to `msiexec` and exits at once with code 0,
//! so waiting for it says nothing about the installation. Fresco therefore
//! verifies the downloaded setup program, takes the package out of it and
//! runs `msiexec` itself — elevated, silently and without BOINC Manager —
//! and waits for the installer's own result.
//!
//! Everything else follows the official installer's defaults: the client
//! runs under the signed-in user's account rather than as a service, with
//! its program in `C:\Program Files\BOINC` and its data in
//! `C:\ProgramData\BOINC`.

use std::path::Path;

struct SetupProgram {
    url: &'static str,
    sha256: &'static str,
}

// Update the URLs and the checksums together when moving to a newer client.
static X86_64_SETUP: SetupProgram = SetupProgram {
    url: "https://boinc.berkeley.edu/dl/boinc_8.2.11_windows_x86_64.exe",
    sha256: "3c9992cd3eafd90a65d45fdc8bd411abd574e657710384966672ac0e264d92cb",
};
static ARM64_SETUP: SetupProgram = SetupProgram {
    url: "https://boinc.berkeley.edu/dl/boinc_8.2.11_windows_arm64.exe",
    sha256: "c53fee1661d73937c8b5689b7646c42dc0b94d4bcd752524ed007502acdbc881",
};

/// Where BOINC's setup program keeps its package (`IDB_MSI` in
/// `installer/installer_setup` of the BOINC sources).
const PACKAGE_RESOURCE_TYPE: &str = "BINARY";
const PACKAGE_RESOURCE_ID: u16 = 103;
/// Every Windows Installer package is an OLE compound file.
const COMPOUND_FILE_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Windows Installer properties of the official package.
const PACKAGE_PROPERTIES: &[&str] = &[
    // Every feature except BOINC Manager, which Fresco replaces, and the
    // Manager's translations and autostart.
    "ADDLOCAL=ALL",
    "REMOVE=BOINCManager,BOINCManagerGlobalization,BOINCManagerStartup",
    // The screen saver always comes with the client; keep the user's own.
    "ENABLESCREENSAVER=0",
    // The installer's default: as a service the client could not use the GPU.
    "ENABLEPROTECTEDAPPLICATIONEXECUTION3=0",
];

// msiexec exit codes (Win32 error codes).
const ERROR_SUCCESS: u32 = 0;
const ERROR_INSTALL_USEREXIT: u32 = 1602;
const ERROR_INSTALL_ALREADY_RUNNING: u32 = 1618;
const ERROR_SUCCESS_REBOOT_INITIATED: u32 = 1641;
const ERROR_SUCCESS_REBOOT_REQUIRED: u32 = 3010;
/// The user declined the administrator prompt.
const ERROR_CANCELLED: u32 = 1223;

/// Picks the setup program for the machine's `PROCESSOR_ARCHITECTURE`.
fn setup_program_for(processor_architecture: &str) -> Option<&'static SetupProgram> {
    match processor_architecture.to_ascii_uppercase().as_str() {
        "AMD64" => Some(&X86_64_SETUP),
        "ARM64" => Some(&ARM64_SETUP),
        _ => None,
    }
}

fn extract_package(setup_program: &[u8]) -> Result<&[u8], String> {
    crate::pe_resource::find_resource(setup_program, PACKAGE_RESOURCE_TYPE, PACKAGE_RESOURCE_ID)
        .filter(|package| package.starts_with(&COMPOUND_FILE_SIGNATURE))
        .ok_or_else(|| "The BOINC setup program does not contain the BOINC package".to_string())
}

/// Silent install without a restart. No log: msiexec runs with administrator
/// rights, and Fresco has nowhere to point it that the user's own programs
/// could not redirect.
fn msiexec_parameters(package: &Path) -> String {
    format!(
        "/i \"{}\" /qn /norestart {}",
        package.display(),
        PACKAGE_PROPERTIES.join(" ")
    )
}

fn check_msiexec_exit_code(exit_code: u32) -> Result<(), String> {
    match exit_code {
        ERROR_SUCCESS | ERROR_SUCCESS_REBOOT_REQUIRED | ERROR_SUCCESS_REBOOT_INITIATED => Ok(()),
        ERROR_INSTALL_USEREXIT => Err("The BOINC installation was cancelled".to_string()),
        ERROR_INSTALL_ALREADY_RUNNING => Err(
            "Another installation is in progress. Wait for it to finish, then try again"
                .to_string(),
        ),
        code => Err(format!("The BOINC installer failed with code {code}")),
    }
}

fn describe_launch_failure(error_code: u32) -> String {
    if error_code == ERROR_CANCELLED {
        return "Administrator permission wasn't granted, so BOINC wasn't installed".to_string();
    }
    let error = i32::try_from(error_code)
        .map(std::io::Error::from_raw_os_error)
        .map_or_else(|_| format!("error {error_code}"), |error| error.to_string());
    format!("Failed to start the BOINC installer: {error}")
}

#[cfg(target_os = "windows")]
mod system {
    use super::*;
    use std::path::PathBuf;

    const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);
    const PACKAGE_FILE_NAME: &str = "BOINC.msi";
    const CLIENT_EXE_NAME: &str = "boinc.exe";
    /// Where the official installer records its settings, `INSTALLDIR` among them.
    const BOINC_SETUP_KEY: &str = r"SOFTWARE\Space Sciences Laboratory, U.C. Berkeley\BOINC Setup";
    const SYSTEM_ENVIRONMENT_KEY: &str =
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    /// Lets others read a file but neither change nor delete it.
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    /// Set on links such as junctions, which could send msiexec elsewhere.
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

    /// `owner_window` is the window the administrator prompt belongs to.
    pub(crate) async fn install(owner_window: Option<isize>) -> Result<(), String> {
        reject_install_elsewhere()?;
        let architecture = native_processor_architecture();
        let setup_program = setup_program_for(&architecture)
            .ok_or_else(|| format!("BOINC isn't available for {architecture} processors"))?;

        let setup_bytes = crate::verified_download::download(
            setup_program.url,
            setup_program.sha256,
            DOWNLOAD_TIMEOUT,
        )
        .await?;
        let package = extract_package(&setup_bytes)?.to_vec();
        tokio::task::spawn_blocking(move || install_package(&package, owner_window))
            .await
            .map_err(|e| format!("BOINC installation failed: {e}"))?
    }

    /// Installing over a BOINC that Fresco can't see would strip its Manager.
    fn reject_install_elsewhere() -> Result<(), String> {
        use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

        let install_dir: String = match RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(BOINC_SETUP_KEY)
            .and_then(|key| key.get_value("INSTALLDIR"))
        {
            Ok(install_dir) => install_dir,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(format!(
                    "Failed to check for an existing BOINC installation: {error}"
                ))
            }
        };
        if Path::new(&install_dir).join(CLIENT_EXE_NAME).exists() {
            return Err(format!(
                "BOINC is already installed in {install_dir}. Skip this step and choose that folder on the connection screen"
            ));
        }
        Ok(())
    }

    /// The registry holds the machine's own architecture even when Fresco
    /// runs emulated, e.g. the x64 build on an ARM64 PC.
    fn native_processor_architecture() -> String {
        use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

        RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(SYSTEM_ENVIRONMENT_KEY)
            .and_then(|key| key.get_value("PROCESSOR_ARCHITECTURE"))
            .unwrap_or_else(|_| {
                let build_architecture = if cfg!(target_arch = "aarch64") {
                    "ARM64"
                } else {
                    "AMD64"
                };
                build_architecture.to_string()
            })
    }

    fn install_package(package: &[u8], owner_window: Option<isize>) -> Result<(), String> {
        let work_dir = create_work_dir()?;
        let package_path = work_dir.join(PACKAGE_FILE_NAME);

        let result = write_locked_package(&package_path, package).and_then(|_locked_package| {
            reject_linked_work_dir(&work_dir)?;
            // BOINC may have been installed while the package was downloading.
            reject_install_elsewhere()?;
            let exit_code = run_elevated_and_wait(
                &msiexec_path()?,
                &msiexec_parameters(&package_path),
                owner_window,
            )?;
            check_msiexec_exit_code(exit_code)
        });

        // Removes a link itself, never what it points to.
        let _ = std::fs::remove_dir_all(&work_dir);
        result
    }

    /// The work directory sits in the user's temporary folder, so the user's
    /// own programs could have turned it into a link while it was still
    /// empty. Checked once the locked package is inside: from then on the
    /// directory can be neither replaced nor turned into a link.
    fn reject_linked_work_dir(work_dir: &Path) -> Result<(), String> {
        use std::os::windows::fs::MetadataExt;

        let metadata = std::fs::symlink_metadata(work_dir)
            .map_err(|e| format!("Failed to prepare the BOINC installation: {e}"))?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(
                "The folder prepared for the BOINC installation was tampered with".to_string(),
            );
        }
        Ok(())
    }

    /// A new directory for this attempt only, so nothing can be planted in
    /// it beforehand.
    fn create_work_dir() -> Result<PathBuf, String> {
        let attempt = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or_default();
        let work_dir = std::env::temp_dir().join(format!(
            "fresco-boinc-install-{}-{attempt}",
            std::process::id()
        ));
        std::fs::create_dir(&work_dir)
            .map_err(|e| format!("Failed to prepare the BOINC installation: {e}"))?;
        Ok(work_dir)
    }

    /// Writes the package and keeps it open so that no one can change it
    /// until msiexec, running with administrator rights, has finished.
    fn write_locked_package(path: &Path, package: &[u8]) -> Result<std::fs::File, String> {
        use std::io::{Read, Write};
        use std::os::windows::fs::OpenOptionsExt;

        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut file| file.write_all(package))
            .map_err(|e| format!("Failed to save the BOINC package: {e}"))?;

        let mut locked_package = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)
            .map_err(|e| format!("Failed to open the BOINC package: {e}"))?;
        let mut saved_package = Vec::with_capacity(package.len());
        locked_package
            .read_to_end(&mut saved_package)
            .map_err(|e| format!("Failed to read the BOINC package: {e}"))?;
        if saved_package != package {
            return Err("The BOINC package changed before it could be installed".to_string());
        }
        Ok(locked_package)
    }

    /// From the system rather than from Fresco's environment, which decides
    /// nothing about what runs with administrator rights.
    fn msiexec_path() -> Result<PathBuf, String> {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

        const MAX_PATH: usize = 260;
        let mut buffer = [0u16; MAX_PATH];
        // SAFETY: the buffer holds MAX_PATH UTF-16 units, as the call is told.
        let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), MAX_PATH as u32) } as usize;
        // A zero length is a failure; a length past the buffer, a path too long for it.
        if length == 0 || length >= MAX_PATH {
            return Err("Failed to locate Windows Installer".to_string());
        }
        let system_dir = std::ffi::OsString::from_wide(&buffer[..length]);
        Ok(PathBuf::from(system_dir).join("msiexec.exe"))
    }

    /// Starts `program` through the administrator prompt and returns its exit
    /// code. There is no time limit: a silent msiexec never waits for the
    /// user, and giving up early would unlock the package while it still runs.
    fn run_elevated_and_wait(
        program: &Path,
        parameters: &str,
        owner_window: Option<isize>,
    ) -> Result<u32, String> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        };
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, WaitForSingleObject, INFINITE,
        };
        use windows_sys::Win32::UI::Shell::{
            ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

        fn to_wide(text: &OsStr) -> Vec<u16> {
            text.encode_wide().chain(std::iter::once(0)).collect()
        }
        let verb = to_wide(OsStr::new("runas"));
        let file = to_wide(program.as_os_str());
        let parameters = to_wide(OsStr::new(parameters));

        let mut execute_info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            hwnd: owner_window.map_or(std::ptr::null_mut(), |hwnd| hwnd as _),
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: parameters.as_ptr(),
            nShow: SW_HIDE,
            ..Default::default()
        };

        // SAFETY: every pointer in `execute_info` refers to a live,
        // NUL-terminated buffer above. ShellExecuteEx may hand the request
        // to shell extensions, so COM is initialized around the call as
        // its documentation asks.
        let (launched, launch_error) = unsafe {
            let com_initialized = CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            ) >= 0;
            let launched = ShellExecuteExW(&mut execute_info) != 0;
            let launch_error = if launched { 0 } else { GetLastError() };
            if com_initialized {
                CoUninitialize();
            }
            (launched, launch_error)
        };
        if !launched {
            return Err(describe_launch_failure(launch_error));
        }
        let process = execute_info.hProcess;
        if process.is_null() {
            return Err("Failed to follow the BOINC installer".to_string());
        }

        // SAFETY: `process` is the handle ShellExecuteEx opened for us
        // (SEE_MASK_NOCLOSEPROCESS); it is closed exactly once below.
        let exit_code = unsafe {
            let mut exit_code = 0u32;
            let has_exit_code = WaitForSingleObject(process, INFINITE) == WAIT_OBJECT_0
                && GetExitCodeProcess(process, &mut exit_code) != 0;
            CloseHandle(process);
            has_exit_code.then_some(exit_code)
        };
        exit_code.ok_or_else(|| "Failed to follow the BOINC installer".to_string())
    }
}

#[cfg(target_os = "windows")]
pub(crate) use system::install;

#[cfg(test)]
mod tests {
    use super::*;

    const PE32_PLUS_MAGIC: u16 = 0x20b;

    fn fake_package() -> Vec<u8> {
        let mut package = COMPOUND_FILE_SIGNATURE.to_vec();
        package.extend_from_slice(b"tables and streams");
        package
    }

    #[test]
    fn picks_the_setup_program_for_the_native_architecture() {
        assert_eq!(
            setup_program_for("AMD64").map(|setup| setup.url),
            Some(X86_64_SETUP.url)
        );
        assert_eq!(
            setup_program_for("ARM64").map(|setup| setup.url),
            Some(ARM64_SETUP.url)
        );
        assert_eq!(
            setup_program_for("arm64").map(|setup| setup.url),
            Some(ARM64_SETUP.url)
        );
    }

    #[test]
    fn has_no_setup_program_for_32_bit_windows() {
        assert!(setup_program_for("x86").is_none());
        assert!(setup_program_for("").is_none());
    }

    #[test]
    fn setup_programs_match_the_pinned_release() {
        for setup in [&X86_64_SETUP, &ARM64_SETUP] {
            assert!(setup
                .url
                .starts_with("https://boinc.berkeley.edu/dl/boinc_8.2.11_windows_"));
            assert_eq!(setup.sha256.len(), 64);
            assert!(setup.sha256.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn extracts_the_package_from_the_setup_program() {
        let package = fake_package();
        let setup_program = crate::pe_resource::tests::build_image(
            PE32_PLUS_MAGIC,
            PACKAGE_RESOURCE_TYPE,
            PACKAGE_RESOURCE_ID,
            &package,
        );
        assert_eq!(extract_package(&setup_program), Ok(&package[..]));
    }

    #[test]
    fn rejects_a_setup_program_without_a_windows_installer_package() {
        let setup_program = crate::pe_resource::tests::build_image(
            PE32_PLUS_MAGIC,
            PACKAGE_RESOURCE_TYPE,
            PACKAGE_RESOURCE_ID,
            b"not an installer package",
        );
        assert_eq!(
            extract_package(&setup_program).unwrap_err(),
            "The BOINC setup program does not contain the BOINC package"
        );
        assert!(extract_package(b"garbage").is_err());
    }

    #[test]
    fn msiexec_installs_silently_without_boinc_manager() {
        let parameters = msiexec_parameters(Path::new(
            r"C:\Users\Jane Doe\AppData\Local\Temp\fresco\BOINC.msi",
        ));
        assert_eq!(
            parameters,
            concat!(
                r#"/i "C:\Users\Jane Doe\AppData\Local\Temp\fresco\BOINC.msi" /qn /norestart "#,
                "ADDLOCAL=ALL REMOVE=BOINCManager,BOINCManagerGlobalization,BOINCManagerStartup ",
                "ENABLESCREENSAVER=0 ENABLEPROTECTEDAPPLICATIONEXECUTION3=0"
            )
        );
    }

    #[test]
    fn msiexec_success_codes_include_a_pending_restart() {
        assert_eq!(check_msiexec_exit_code(ERROR_SUCCESS), Ok(()));
        assert_eq!(
            check_msiexec_exit_code(ERROR_SUCCESS_REBOOT_REQUIRED),
            Ok(())
        );
        assert_eq!(
            check_msiexec_exit_code(ERROR_SUCCESS_REBOOT_INITIATED),
            Ok(())
        );
    }

    #[test]
    fn msiexec_failures_explain_what_happened() {
        assert_eq!(
            check_msiexec_exit_code(ERROR_INSTALL_USEREXIT).unwrap_err(),
            "The BOINC installation was cancelled"
        );
        assert!(check_msiexec_exit_code(ERROR_INSTALL_ALREADY_RUNNING)
            .unwrap_err()
            .starts_with("Another installation is in progress"));
        assert_eq!(
            check_msiexec_exit_code(1603).unwrap_err(),
            "The BOINC installer failed with code 1603"
        );
    }

    #[test]
    fn declining_the_administrator_prompt_is_explained() {
        assert_eq!(
            describe_launch_failure(ERROR_CANCELLED),
            "Administrator permission wasn't granted, so BOINC wasn't installed"
        );
        assert!(describe_launch_failure(2).starts_with("Failed to start the BOINC installer: "));
        assert!(
            describe_launch_failure(u32::MAX).starts_with("Failed to start the BOINC installer: ")
        );
    }
}
