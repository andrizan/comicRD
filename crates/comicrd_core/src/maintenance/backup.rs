//! Exporting the database, and importing it on this or another PC.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use rusqlite::Connection;

use crate::ComicRdCore;
use crate::db::key_migration::migrate_to_keys;
use crate::db::schema::run_migrations;
use crate::db::{now_ts, open_database_file, remove_sqlite_sidecars, write_log_to_file};
use crate::library::add_library_conn;
use crate::settings::{get_library_source_setting, set_setting_conn};

impl ComicRdCore {
    pub fn export_database_backup(&self, output_path: impl AsRef<Path>) -> Result<(), String> {
        let output_path = output_path.as_ref();
        if output_path.as_os_str().is_empty() {
            return Err("output path is empty".to_string());
        }

        {
            let conn = self.db()?;
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(FULL);");
        }

        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating backup directory: {e}"))?;
        }
        if output_path.exists() {
            fs::remove_file(output_path)
                .map_err(|e| format!("failed replacing existing backup file: {e}"))?;
        }

        let db_bytes =
            fs::read(&self.db_path).map_err(|e| format!("failed reading database file: {e}"))?;
        let zip_file =
            fs::File::create(output_path).map_err(|e| format!("failed creating zip file: {e}"))?;
        let mut zip = zip::ZipWriter::new(zip_file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("comicrd.db", options)
            .map_err(|e| format!("failed starting zip entry: {e}"))?;
        zip.write_all(&db_bytes)
            .map_err(|e| format!("failed writing db to zip: {e}"))?;
        zip.finish()
            .map_err(|e| format!("failed finishing zip: {e}"))?;
        Ok(())
    }

    pub fn import_database_backup(&self, input_path: impl AsRef<Path>) -> Result<(), String> {
        let input_path = input_path.as_ref();
        if input_path.as_os_str().is_empty() {
            return Err("input path is empty".to_string());
        }
        if !input_path.exists() || !input_path.is_file() {
            return Err("backup file not found".to_string());
        }

        let db_bytes = if is_zip_file(input_path) {
            extract_db_from_zip(input_path)?
        } else {
            fs::read(input_path).map_err(|e| format!("failed reading backup file: {e}"))?
        };
        let local_library = {
            let conn = self.db()?;
            get_library_source_setting(&conn).ok()
        };
        // A backup that cannot be read or brought up to date fails on a copy
        // next to the database, before the database itself is touched.
        let staged_path = self.db_path.with_extension("db.importing");
        remove_sqlite_sidecars(&staged_path);
        let imported = fs::write(&staged_path, &db_bytes)
            .map_err(|e| format!("failed writing temp db: {e}"))
            .and_then(|()| prepare_imported_database(&staged_path, local_library.as_deref()))
            .and_then(|()| self.replace_database(&staged_path));
        if imported.is_err() {
            remove_sqlite_sidecars(&staged_path);
            let _ = fs::remove_file(&staged_path);
        }
        imported?;

        // Everything in memory is about the database from before: its chapter
        // ids, and its library folder.
        self.clear_library_list_cache();
        self.clear_chapter_discovery_cache();
        self.page_cache.clear();
        let _ = self.restart_library_watch();
        Ok(())
    }

    /// Puts another database file in the place of the one in use, which is
    /// kept as `comicrd.db.pre-import-<time>`.
    pub(crate) fn replace_database(&self, new_db_path: &Path) -> Result<(), String> {
        let mut conn_guard = self.db()?;
        let backup_path = self
            .db_path
            .with_extension(format!("db.pre-import-{}", now_ts()));
        if self.db_path.exists() {
            let _ = conn_guard.execute_batch("PRAGMA wal_checkpoint(FULL);");
            fs::copy(&self.db_path, &backup_path)
                .map_err(|e| format!("failed creating pre-import backup: {e}"))?;
        }

        let replacement_conn = Connection::open_in_memory()
            .map_err(|e| format!("failed opening temporary db: {e}"))?;
        let old_conn = std::mem::replace(&mut *conn_guard, replacement_conn);
        drop(old_conn);

        remove_sqlite_sidecars(&self.db_path);
        let replaced = fs::rename(new_db_path, &self.db_path)
            .map_err(|e| format!("failed importing backup file: {e}"));
        // The new file, or the one from before if it could not be replaced.
        *conn_guard = open_database_file(&self.db_path)
            .map_err(|e| format!("failed opening imported db: {e}"))?;
        replaced
    }
}

/// Brings the database of a backup up to date, wherever it was made: the
/// tables, the change from absolute paths to keys, and the library folder.
fn prepare_imported_database(db_path: &Path, local_library: Option<&str>) -> Result<(), String> {
    let mut conn =
        open_database_file(db_path).map_err(|e| format!("failed opening imported db: {e}"))?;
    run_migrations(&conn)?;
    // No copy from before the change: the backup itself still is one.
    migrate_to_keys(&mut conn, None)?;
    // A backup from another PC names a folder of that PC. The library used
    // here so far takes its place, with a row of its own so that a scan finds
    // it; the comics in it match by key.
    let has_library =
        get_library_source_setting(&conn).is_ok_and(|folder| Path::new(&folder).is_dir());
    if let Some(local) = local_library.filter(|local| !has_library && Path::new(local).is_dir()) {
        let value = serde_json::to_string(local)
            .map_err(|e| format!("failed writing library_source_input: {e}"))?;
        set_setting_conn(&conn, "library_source_input", &value)?;
        add_library_conn(&conn, local)?;
    }
    // Only the file itself is kept, not the log next to it.
    write_log_to_file(&conn)?;
    conn.close()
        .map_err(|(_, e)| format!("failed closing imported db: {e}"))
}

fn is_zip_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    ext == "zip"
}

fn extract_db_from_zip(zip_path: &Path) -> Result<Vec<u8>, String> {
    let file = fs::File::open(zip_path).map_err(|e| format!("failed opening zip file: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("failed reading zip archive: {e}"))?;
    let mut entry = archive
        .by_name("comicrd.db")
        .map_err(|_| "comicrd.db not found in zip archive".to_string())?;
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|e| format!("failed reading db from zip: {e}"))?;
    Ok(bytes)
}
