//! Downloads of the official BOINC packages that Fresco installs.
//!
//! Each package's SHA-256 is pinned next to its URL, so a tampered or
//! swapped download is rejected before it is saved, mounted or run.

use sha2::{Digest, Sha256};

/// Downloads `url` into memory and checks it against `expected_sha256`.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) async fn download(
    url: &str,
    expected_sha256: &str,
    timeout: std::time::Duration,
) -> Result<Vec<u8>, String> {
    let package = tokio::time::timeout(timeout, fetch(url))
        .await
        .map_err(|_| format!("BOINC download timed out after {}s", timeout.as_secs()))??;
    verify_sha256(&package, expected_sha256)?;
    Ok(package)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let response = reqwest::get(url)
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "Download failed with status: {}",
            response.status()
        ));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("Failed to read download: {e}"))?;
    Ok(bytes.to_vec())
}

fn verify_sha256(data: &[u8], expected_digest: &str) -> Result<(), String> {
    let actual_digest = hex::encode(Sha256::digest(data));
    if !actual_digest.eq_ignore_ascii_case(expected_digest) {
        return Err("The BOINC download failed its integrity check".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // SHA-256 of empty input.
    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn verify_sha256_accepts_matching_data() {
        assert_eq!(verify_sha256(b"", EMPTY_SHA256), Ok(()));
    }

    #[test]
    fn verify_sha256_ignores_the_case_of_the_pinned_digest() {
        assert_eq!(
            verify_sha256(b"", &EMPTY_SHA256.to_ascii_uppercase()),
            Ok(())
        );
    }

    #[test]
    fn verify_sha256_rejects_tampered_data() {
        assert_eq!(
            verify_sha256(b"tampered", EMPTY_SHA256).unwrap_err(),
            "The BOINC download failed its integrity check"
        );
    }
}
