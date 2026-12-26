use crate::db::DbConn;
use crate::models::UserSettings;
use crate::services::store::is_sensitive_key;
use anyhow::Result;
use rusqlite::params;
use serde_json::Value;

pub struct SettingsService;

impl SettingsService {
    pub fn get_user_settings(conn: &DbConn) -> Result<UserSettings> {
        let mut stmt = conn
            .conn()
            .prepare("SELECT key, value FROM settings WHERE key LIKE 'user_%'")?;

        let rows = stmt.query_map([], |row| {
            let key: String = row.get(0)?;
            let value: String = row.get(1)?;
            Ok((key, value))
        })?;

        let mut settings = UserSettings::default();

        for row in rows {
            let (key, value) = row?;
            if key == "user_agent" {
                if let Ok(agent) = serde_json::from_str::<String>(&value) {
                    settings.user_agent = agent;
                }
            } else {
                if let Ok(json_val) = serde_json::from_str::<Value>(&value) {
                    settings.extra.insert(key, json_val);
                }
            }
        }

        if settings.user_agent.is_empty() {
            settings.user_agent =
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string();
        }

        Ok(settings)
    }

    pub fn save_user_settings(conn: &DbConn, settings: &UserSettings) -> Result<()> {
        if !settings.user_agent.is_empty() {
            let value = serde_json::to_string(&settings.user_agent)?;
            conn.conn().execute(
                r#"
                INSERT INTO settings (key, value) 
                VALUES ('user_agent', ?) 
                ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP
                "#,
                [&value]
            )?;
        }

        for (key, value) in &settings.extra {
            if crate::services::store::is_sensitive_key(key) {
                continue;
            }
            let value_str = serde_json::to_string(value)?;
            conn.conn().execute(
                r#"
                INSERT INTO settings (key, value) 
                VALUES (?, ?) 
                ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP
                "#,
                params![key, value_str]
            )?;
        }

        Ok(())
    }

    pub fn get_user_agent(conn: &DbConn) -> Result<String> {
        let result = conn.conn().query_row(
            "SELECT value FROM settings WHERE key = 'user_agent'",
            [],
            |row| row.get::<_, String>(0),
        );

        match result {
            Ok(value) => {
                let agent: String = serde_json::from_str(&value).unwrap_or_else(|_| {
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string()
                });
                Ok(agent)
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                let default_agent =
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string();
                let value = serde_json::to_string(&default_agent)?;
                conn.conn().execute(
                    "INSERT INTO settings (key, value) VALUES ('user_agent', ?)",
                    [&value],
                )?;
                Ok(default_agent)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_user_agent(conn: &DbConn, user_agent: &str) -> Result<()> {
        let value = serde_json::to_string(user_agent)?;
        conn.conn().execute(
            r#"
            INSERT INTO settings (key, value) 
            VALUES ('user_agent', ?) 
            ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP
            "#,
            [&value],
        )?;
        Ok(())
    }

    pub fn set_setting<T: serde::Serialize>(conn: &DbConn, key: &str, value: &T) -> Result<()> {
        let value_str = serde_json::to_string(value)?;

        conn.conn().execute(
            r#"
            INSERT INTO settings (key, value) 
            VALUES (?, ?) 
            ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP
            "#,
            params![key, value_str],
        )?;

        Ok(())
    }

    pub fn get_all_settings_map(conn: &DbConn) -> Result<serde_json::Value> {
        let mut stmt = conn.conn().prepare("SELECT key, value FROM settings")?;

        let rows = stmt.query_map([], |row| {
            let key: String = row.get(0)?;
            let value: String = row.get(1)?;
            Ok((key, value))
        })?;

        let mut settings = serde_json::Map::new();
        for row in rows {
            let (key, value_str) = row?;
            if is_sensitive_key(&key) {
                continue;
            }
            let parsed: serde_json::Value = serde_json::from_str(&value_str)
                .unwrap_or_else(|_| serde_json::Value::String(value_str));

            let final_value = if key == "user_agent" {
                match parsed {
                    serde_json::Value::Array(arr) => arr
                        .first()
                        .and_then(|v| v.as_str())
                        .map(|s| serde_json::Value::String(s.to_string()))
                        .unwrap_or(serde_json::Value::String(
                            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36"
                                .to_string(),
                        )),
                    serde_json::Value::String(s) => serde_json::Value::String(s),
                    _ => serde_json::Value::String(
                        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string(),
                    ),
                }
            } else {
                parsed
            };

            settings.insert(key, final_value);
        }

        Ok(serde_json::Value::Object(settings))
    }

    pub fn delete_setting(conn: &DbConn, key: &str) -> Result<()> {
        conn.conn()
            .execute("DELETE FROM settings WHERE key = ?", params![key])?;
        Ok(())
    }

    pub fn get_setting<T: serde::de::DeserializeOwned>(
        conn: &DbConn,
        key: &str,
    ) -> Result<Option<T>> {
        let result =
            conn.conn()
                .query_row("SELECT value FROM settings WHERE key = ?", [key], |row| {
                    row.get::<_, String>(0)
                });

        match result {
            Ok(value) => {
                let parsed: T = serde_json::from_str(&value)?;
                Ok(Some(parsed))
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
