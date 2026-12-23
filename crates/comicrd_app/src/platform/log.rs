//! The log: on stderr and in a file next to the database, so that someone
//! without a terminal can send it along with a bug report.

use std::{
    fs::File,
    io::{self, Write},
    path::Path,
    sync::{Arc, Mutex},
};

/// What is logged unless `RUST_LOG` says otherwise. The renderer's own line
/// names the GPU and the graphics API it picked.
const DEFAULT_FILTER: &str = "warn,comicrd=info,comicrd_core=info,gpui_renderer_wgpu=info";

/// The log of the current run; the one before it is kept as `comicrd.old.log`.
const FILE: &str = "comicrd.log";
const PREVIOUS: &str = "comicrd.old.log";

/// Writes to stderr and, when there is one, to the log file.
struct Tee(Option<Arc<Mutex<File>>>);

impl Write for Tee {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // Nobody may be reading stderr (a windowed app on Windows).
        let _ = io::stderr().write_all(bytes);
        if let Some(file) = &self.0
            && let Ok(mut file) = file.lock()
        {
            let _ = file.write_all(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = &self.0
            && let Ok(mut file) = file.lock()
        {
            file.flush()?;
        }
        io::stderr().flush()
    }
}

pub fn init(folder: &Path) {
    let path = folder.join(FILE);
    let file = std::fs::create_dir_all(folder)
        .and_then(|()| {
            // The first run has nothing to keep.
            let _ = std::fs::rename(&path, folder.join(PREVIOUS));
            File::create(&path)
        })
        .ok()
        .map(|file| Arc::new(Mutex::new(file)));
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(DEFAULT_FILTER))
        .target(env_logger::Target::Pipe(Box::new(Tee(file))))
        .init();
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        log::error!("{panic}");
        report(panic);
    }));
}
