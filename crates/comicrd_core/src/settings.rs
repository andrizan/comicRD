//! The app's settings, stored as JSON by key.

use rusqlite::{Connection, params};

use crate::ComicRdCore;
use crate::db::now_ts;
use crate::model::SettingEntry;

impl ComicRdCore {
    pub fn list_settings(&self) -> Result<Vec<SettingEntry>, String> {
        let conn = self.db()?;
        list_settings_conn(&conn)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.db()?;
        get_setting_conn(&conn, key)
    }

    pub fn set_setting(&self, key: &str, value_json: &str) -> Result<(), String> {
        let conn = self.db()?;
        let library_before = get_library_source_setting(&conn).ok();
        set_setting_conn(&conn, key, value_json)?;
        let library_changed = get_library_source_setting(&conn).ok() != library_before;
        drop(conn);
        if library_changed {
            // The chapters read so far are other files now.
            self.page_cache.clear();
        }
        if key == "library_source_input" {
            // A folder that cannot be watched (gone, a network share) is not
            // an error for the setting; Refresh still works there.
            let _ = self.restart_library_watch();
        }
        Ok(())
    }
}

pub(crate) fn list_settings_conn(conn: &Connection) -> Result<Vec<SettingEntry>, String> {
    let mut stmt = conn
        .prepare("SELECT key, value_json FROM app_settings ORDER BY key")
        .map_err(|e| format!("failed preparing settings query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SettingEntry {
                key: row.get(0)?,
                value_json: row.get(1)?,
            })
        })
        .map_err(|e| format!("failed querying settings: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed collecting settings: {e}"))
}

pub(crate) fn get_setting_conn(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    let mut stmt = conn
        .prepare("SELECT value_json FROM app_settings WHERE key = ?1")
        .map_err(|e| format!("failed preparing setting query: {e}"))?;
    let mut rows = stmt
        .query(params![key])
        .map_err(|e| format!("failed querying setting: {e}"))?;
    if let Some(row) = rows
        .next()
        .map_err(|e| format!("failed loading setting row: {e}"))?
    {
        return row
            .get::<_, String>(0)
            .map(Some)
            .map_err(|e| format!("invalid setting value: {e}"));
    }
    Ok(None)
}

pub(crate) fn set_setting_conn(
    conn: &Connection,
    key: &str,
    value_json: &str,
) -> Result<(), String> {
    conn.execute(
        r#"
      INSERT INTO app_settings (key, value_json, updated_at)
      VALUES (?1, ?2, ?3)
      ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, updated_at=excluded.updated_at
      "#,
        params![key, value_json, now_ts()],
    )
    .map_err(|e| format!("failed upserting setting: {e}"))?;
    Ok(())
}

pub(crate) fn get_library_source_setting(conn: &Connection) -> Result<String, String> {
    let raw = get_setting_conn(conn, "library_source_input")?;
    let Some(raw_value) = raw else {
        return Err("library_source_input is not set".to_string());
    };
    serde_json::from_str::<String>(&raw_value)
        .map(|v| v.trim().to_string())
        .map_err(|e| format!("library_source_input invalid: {e}"))
        .and_then(|v| {
            if v.is_empty() {
                Err("library_source_input is empty".to_string())
            } else {
                Ok(v)
            }
        })
}
