//! Fetching the Windows installer, making sure it is the one that was
//! published, and running it.

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read, Write as _},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use sha2::{Digest as _, Sha256};

use super::Release;
use crate::platform::install;

/// Installs a release over the running copy.
pub trait Installer: Send + Sync {
    /// Whether this copy can be updated that way.
    fn is_supported(&self) -> bool;

    /// Fetches the installer and checks it. Reports progress from 0 to 1.
    fn download(&self, release: &Release, progress: &dyn Fn(f32)) -> Result<PathBuf, String>;

    /// Starts the installer. It works without questions, closes the app if it
    /// still runs, and opens it again when it is done.
    fn launch(&self, installer: &Path) -> Result<(), String>;
}

pub struct WindowsInstaller {
    supported: bool,
    /// Emptied before every download, so that old installers do not pile up.
    folder: PathBuf,
    /// How long the server may stay silent.
    patience: Duration,
}

impl WindowsInstaller {
    pub fn for_this_copy() -> Self {
        Self {
            supported: install::was_installed(),
            folder: std::env::temp_dir().join("comicrd-update"),
            patience: super::SILENCE_LIMIT,
        }
    }
}

impl Installer for WindowsInstaller {
    fn is_supported(&self) -> bool {
        self.supported
    }

    fn download(&self, release: &Release, progress: &dyn Fn(f32)) -> Result<PathBuf, String> {
        let expected = release
            .sha256
            .as_deref()
            .ok_or("the release has no checksum")?;
        // The name comes from the network; it must not lead out of the folder.
        let name = Path::new(&release.installer_name)
            .file_name()
            .ok_or("the installer has no name")?;
        // An installer that is still open stays; it is written over.
        let _ = fs::remove_dir_all(&self.folder);
        fs::create_dir_all(&self.folder).map_err(|error| error.to_string())?;
        let path = self.folder.join(name);
        let fetched = fetch(release, &path, self.patience, progress).and_then(|found| {
            if found == expected {
                Ok(())
            } else {
                Err("checksum mismatch".to_string())
            }
        });
        match fetched {
            Ok(()) => Ok(path),
            Err(error) => {
                // Bytes that were not checked must not lie around to be run.
                let _ = fs::remove_file(&path);
                Err(error)
            }
        }
    }

    fn launch(&self, installer: &Path) -> Result<(), String> {
        Command::new(installer)
            .args(arguments(&self.folder.join("install.log")))
            .spawn()
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

/// A silent Inno Setup run. `/RELAUNCH=1` is read by the installer script,
/// which opens the app again once the files are in place.
fn arguments(log: &Path) -> Vec<OsString> {
    let mut log_option = OsString::from("/LOG=");
    log_option.push(log);
    [
        "/SILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/CLOSEAPPLICATIONS",
        "/RELAUNCH=1",
    ]
    .into_iter()
    .map(OsString::from)
    .chain([log_option])
    .collect()
}

/// Writes the installer to `path` and answers with the SHA-256 of its bytes.
fn fetch(
    release: &Release,
    path: &Path,
    patience: Duration,
    progress: &dyn Fn(f32),
) -> Result<String, String> {
    let response = super::client(patience)
        .build()
        .new_agent()
        .get(&release.installer_url)
        .call()
        .map_err(|error| error.to_string())?;
    let body = response.into_body();
    let total = body.content_length().unwrap_or(release.installer_size);
    let mut reader = body.into_reader();
    let mut file = File::create(path).map_err(|error| error.to_string())?;
    let mut hash = Sha256::new();
    let (mut received, mut shown) = (0_u64, 0_u64);
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|error| error.to_string())?;
        hash.update(&buffer[..read]);
        received += read as u64;
        // Once per percent is all anyone sees.
        let percent = (received * 100).checked_div(total).unwrap_or_default();
        if percent > shown {
            shown = percent;
            progress((percent as f32 / 100.).min(1.));
        }
    }
    file.sync_all().map_err(|error| error.to_string())?;
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, net::TcpListener, thread, time::Instant};

    use super::*;

    /// Serves `body` once over plain HTTP and answers with the address.
    fn serve(status: &'static str, body: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = listener.local_addr().expect("the address");
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a request");
            let mut request = [0; 1024];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        });
        format!("http://{address}/setup.exe")
    }

    fn release(url: String, sha256: &str) -> Release {
        Release {
            version: "9".to_string(),
            notes: String::new(),
            page: String::new(),
            package_url: String::new(),
            installer_url: url,
            installer_name: "comicrd-9-setup.exe".to_string(),
            installer_size: 0,
            sha256: Some(sha256.to_string()),
        }
    }

    fn installer(folder: &Path) -> WindowsInstaller {
        WindowsInstaller {
            supported: true,
            folder: folder.join("update"),
            patience: Duration::from_millis(500),
        }
    }

    const BYTES: &[u8] = b"installer bytes";
    /// `printf 'installer bytes' | sha256sum`
    const SHA256: &str = "e34210a6de4f653edf588301431c3d69a633638cbf587345cc50a7fed9f38f4c";

    #[test]
    fn the_published_bytes_are_kept_and_old_files_go() {
        let temp = tempfile::tempdir().unwrap();
        let installer = installer(temp.path());
        fs::create_dir_all(&installer.folder).unwrap();
        fs::write(installer.folder.join("old-setup.exe"), b"old").unwrap();
        let last = Cell::new(0.);
        let file = installer
            .download(&release(serve("200 OK", BYTES), SHA256), &|share| {
                last.set(share)
            })
            .unwrap();
        assert_eq!(fs::read(&file).unwrap(), BYTES);
        assert_eq!(last.get(), 1.);
        assert!(!installer.folder.join("old-setup.exe").exists());
    }

    #[test]
    fn other_bytes_are_deleted_and_never_offered() {
        let temp = tempfile::tempdir().unwrap();
        let installer = installer(temp.path());
        let result = installer.download(&release(serve("200 OK", b"tampered"), SHA256), &|_| {});
        assert_eq!(result, Err("checksum mismatch".to_string()));
        assert!(!installer.folder.join("comicrd-9-setup.exe").exists());
    }

    /// The network goes away half way through.
    #[test]
    fn a_download_that_stalls_is_given_up_on_and_deleted() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/setup.exe", listener.local_addr().unwrap());
        let (finished, wait) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 1024]);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nhalf");
            // Holds the connection open, silent, until the test is over.
            let _ = wait.recv();
        });
        let temp = tempfile::tempdir().unwrap();
        let installer = installer(temp.path());
        let started = Instant::now();
        let result = installer.download(&release(url, SHA256), &|_| {});
        assert!(result.is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!installer.folder.join("comicrd-9-setup.exe").exists());
        drop(finished);
        server.join().unwrap();
    }

    #[test]
    fn a_server_error_or_a_missing_checksum_is_a_failure() {
        let temp = tempfile::tempdir().unwrap();
        let installer = installer(temp.path());
        let missing = release(serve("404 Not Found", b""), SHA256);
        assert!(installer.download(&missing, &|_| {}).is_err());
        let unchecked = Release {
            sha256: None,
            ..release("http://127.0.0.1:1/".to_string(), "")
        };
        assert!(installer.download(&unchecked, &|_| {}).is_err());
    }

    #[test]
    fn a_name_from_the_network_cannot_leave_the_folder() {
        let temp = tempfile::tempdir().unwrap();
        let installer = installer(temp.path());
        let mut sneaky = release(serve("200 OK", BYTES), SHA256);
        sneaky.installer_name = "../../outside.exe".to_string();
        let file = installer.download(&sneaky, &|_| {}).unwrap();
        assert_eq!(file, installer.folder.join("outside.exe"));
    }

    #[test]
    fn the_installer_is_asked_to_open_the_app_again() {
        let arguments = arguments(Path::new("install.log"));
        assert!(arguments.contains(&OsString::from("/RELAUNCH=1")));
        assert!(arguments.contains(&OsString::from("/LOG=install.log")));
    }
}
