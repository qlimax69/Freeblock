//! Actualizaciones desde las Releases de GitHub. Solo se ejecuta lo firmado con la clave de `publicar.ps1`.
use crate::lang::t;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use windows::Win32::Security::Cryptography::*;

const RELEASES: &str = "https://github.com/qlimax69/Freeblock/releases";
/// Clave pública ECDSA P-256 (BCRYPT_ECCPUBLIC_BLOB). La privada no está en el repositorio.
const PUBLIC_KEY: &str = "45435331200000004c9535eaa2cad350d288041dcf618efda4a130c65de5a2f01027636dcad7d3b331a7512b17322b8bf69c4dcd7ed01862bdc52c7747d674692cb944c9020dec6d";

fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks(2).filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
}

/// "1.2.3" como números; nada más vale, porque acaba en una URL y en un nombre de archivo.
pub(crate) fn parse(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim().split('.').map(|p| p.parse().ok());
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

fn newer(found: &str, current: &str) -> Option<String> {
    let v = parse(found)?;
    (v > parse(current)?).then(|| format!("{}.{}.{}", v[0], v[1], v[2]))
}

pub(crate) fn download(url: &str) -> Option<Vec<u8>> {
    // Con la ruta completa: un curl.exe dejado junto a la aplicación no cuenta.
    let curl = PathBuf::from(std::env::var_os("SystemRoot")?).join(r"System32\curl.exe");
    let out = Command::new(curl)
        .args(["-fsSL", "--proto", "=https", "--max-time", "120", "--max-filesize", "50000000", url])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

/// La versión publicada, si es posterior a esta. `Err` si no se ha podido preguntar.
pub fn check() -> Result<Option<String>, ()> {
    let text = download(&format!("{RELEASES}/latest/download/version.txt")).ok_or(())?;
    Ok(newer(std::str::from_utf8(&text).map_err(|_| ())?, env!("CARGO_PKG_VERSION")))
}

fn signed(key: &[u8], data: &[u8], signature: &[u8]) -> bool {
    unsafe {
        let mut hash = [0u8; 32];
        if BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash).is_err() {
            return false;
        }
        let mut handle = BCRYPT_KEY_HANDLE::default();
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut handle, key, 0).is_err() {
            return false;
        }
        let valid = BCryptVerifySignature(handle, None, &hash, signature, BCRYPT_FLAGS(0)).is_ok();
        let _ = BCryptDestroyKey(handle);
        valid
    }
}

/// Lo que firma `publicar.ps1`: la versión y el instalador juntos.
fn message(version: &str, file: &[u8]) -> Vec<u8> {
    [format!("{version}\n").as_bytes(), file].concat()
}

/// Baja el instalador de `version`, comprueba la firma y lo abre.
pub fn install(version: &str) -> Result<(), &'static str> {
    let base = format!("{RELEASES}/download/v{version}/Freeblock-Setup.exe");
    let (Some(file), Some(signature)) = (download(&base), download(&format!("{base}.sig"))) else {
        return Err(t("No se pudo descargar la actualización.", "The update could not be downloaded."));
    };
    if !signed(&unhex(PUBLIC_KEY), &message(version, &file), &signature) {
        return Err(t("La firma de la actualización no es válida: no se ha instalado.", "The update signature is not valid: it was not installed."));
    }
    let path = std::env::temp_dir().join(format!("Freeblock-Setup-{version}.exe"));
    std::fs::write(&path, &file).map_err(|_| t("No se pudo guardar la actualización.", "The update could not be saved."))?;
    Command::new(&path).spawn().map_err(|_| t("Windows no ha dejado abrir el instalador.", "Windows did not let the installer open."))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_versiones_posteriores() {
        assert_eq!(newer("0.10.0\n", "0.9.9").as_deref(), Some("0.10.0"));
        assert_eq!(newer("0.2.0", "0.2.0"), None);
        assert_eq!(newer("0.1.0", "0.2.0"), None);
        assert_eq!(newer("1.0", "0.2.0"), None);
        assert_eq!(newer("<html>", "0.2.0"), None);
    }

    // Firmado desde PowerShell, como hace publicar.ps1, con una clave desechable.
    #[test]
    fn firma() {
        let key = unhex("4543533120000000d69a262f9cd0123a0c7b9d25013348254a3090ad352e343fab1954ae4aeb5c871c69f3354547c55babf1bfaf51f2534abaa3b9ac9e745b1c801dffe6e8042dfb");
        let signature = unhex("301330aecf6caf51f673bd67eec5ae08e31f70cc9582df2bf0c0f6f1e80be22446cb49a3d2e8a38ddf81b06cbd6f752e4a2188018d1d31738d7721b1f8941874");
        assert!(signed(&key, &message("1.2.3", b"hola"), &signature));
        assert!(!signed(&key, &message("1.2.4", b"hola"), &signature));
        assert!(!signed(&key, &message("1.2.3", b"holb"), &signature));
        assert!(!signed(&unhex(PUBLIC_KEY), &message("1.2.3", b"hola"), &signature));
        assert_eq!(unhex(PUBLIC_KEY).len(), 72);
    }
}
