//! The certificate of a server that is asked for `https`.

use super::wire::Wire;
use std::io;
use std::net::TcpStream;
use std::path::{Path, PathBuf};

#[cfg(feature = "https")]
pub(super) use real::Certificate;

/// Without `https` there is none.
#[cfg(not(feature = "https"))]
pub(super) enum Certificate {}

#[cfg(not(feature = "https"))]
impl Certificate {
    pub fn read(_: PathBuf, _: PathBuf) -> Result<Certificate, String> {
        Err("this Ghost was built without `https`".into())
    }

    pub fn secure(&self, _: TcpStream) -> io::Result<Wire> {
        match *self {}
    }
}

#[cfg(feature = "https")]
mod real {
    use super::*;
    use rustls::pki_types::pem::{Error as PemError, PemObject};
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use rustls::{Error, ServerConfig, ServerConnection};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant, SystemTime};

    /// How often to look whether there is a new one. They last for some weeks, and a server for
    /// longer.
    const LOOK: Duration = Duration::from_secs(60);

    pub(in super::super) struct Certificate {
        certificate: PathBuf,
        key: PathBuf,
        state: Mutex<State>,
    }

    struct State {
        config: Arc<ServerConfig>,
        /// When the files were last changed, and when that was last looked at.
        changed: [Option<SystemTime>; 2],
        looked: Instant,
    }

    impl Certificate {
        /// Reads the files. The error is the end of a sentence.
        pub fn read(certificate: PathBuf, key: PathBuf) -> Result<Certificate, String> {
            let changed = [&certificate, &key].map(|path| changed(path));
            let config = make(&certificate, &key)?;
            let state = Mutex::new(State { config, changed, looked: Instant::now() });
            Ok(Certificate { certificate, key, state })
        }

        /// Agrees with a client on how to keep a connection secret.
        pub fn secure(&self, stream: TcpStream) -> io::Result<Wire> {
            let line = ServerConnection::new(self.config()).map_err(io::Error::other)?;
            Wire::secret(stream, line)
        }

        fn config(&self) -> Arc<ServerConfig> {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            if state.looked.elapsed() >= LOOK {
                state.looked = Instant::now();
                self.renew(&mut state);
            }
            state.config.clone()
        }

        /// Takes a new certificate, if there is one. While only one of the files is new they
        /// don't belong together, and the old ones still do.
        fn renew(&self, state: &mut State) {
            let changed = [&self.certificate, &self.key].map(|path| changed(path));
            if changed != state.changed
                && let Ok(config) = make(&self.certificate, &self.key)
            {
                state.config = config;
                state.changed = changed;
            }
        }
    }

    fn changed(path: &Path) -> Option<SystemTime> {
        path.metadata().and_then(|about| about.modified()).ok()
    }

    fn make(certificate: &Path, key: &Path) -> Result<Arc<ServerConfig>, String> {
        let wrong = |path: &Path, why: PemError, what: &str| match why {
            PemError::Io(why) => {
                format!("read {}: {}", path.display(), crate::machine::import::reason(&why))
            }
            _ => format!("{} has no {what}", path.display()),
        };
        let none = |why| wrong(certificate, why, "certificate");
        let chain: Vec<_> = CertificateDer::pem_file_iter(certificate)
            .and_then(|found| found.collect())
            .map_err(none)?;
        if chain.is_empty() {
            return Err(none(PemError::NoItemsFound));
        }
        let key =
            PrivateKeyDer::from_pem_file(key).map_err(|why| wrong(key, why, "private key"))?;
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|why| why.to_string())?
            .with_no_client_auth()
            .with_single_cert(chain, key);
        let mut config = config.map_err(|why| match why {
            Error::InconsistentKeys(_) => "the private key belongs to another certificate".into(),
            _ => why.to_string(),
        })?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use std::fs;

        #[test]
        fn a_new_certificate_is_taken_once_it_is_whole() {
            let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ghost-cli/tests/https");
            let folder = std::env::temp_dir().join(format!("ghost-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            let [certificate, key] = ["certificate.pem", "key.pem"].map(|name| {
                fs::copy(from.join(name), folder.join(name)).unwrap();
                folder.join(name)
            });
            let found = Certificate::read(certificate, key.clone()).unwrap();
            let first = found.config();
            let renewed = || {
                let mut state = found.state.lock().unwrap();
                found.renew(&mut state);
                state.config.clone()
            };
            assert!(Arc::ptr_eq(&first, &renewed()));

            let whole = fs::read(&key).unwrap();
            fs::write(&key, "half of a").unwrap();
            assert!(Arc::ptr_eq(&first, &renewed()));

            fs::write(&key, whole).unwrap();
            let later = SystemTime::now() + LOOK;
            fs::File::options().write(true).open(&key).unwrap().set_modified(later).unwrap();
            assert!(!Arc::ptr_eq(&first, &renewed()));
            fs::remove_dir_all(folder).unwrap();
        }
    }
}
