//! One atomic publication for the resident, generated world, journal and retry receipts.
//! Never open an empty replacement on a read or migration failure.
use rusqlite::{params, Connection, OptionalExtension};
use tauri::{AppHandle, Manager};

fn database(app: &AppHandle) -> Result<Connection, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db = Connection::open(dir.join("companion.sqlite3")).map_err(|e| e.to_string())?;
    db.execute_batch(
        "PRAGMA secure_delete = ON;
         CREATE TABLE IF NOT EXISTS companion(
             id INTEGER PRIMARY KEY CHECK(id = 1),
             revision INTEGER NOT NULL, publication TEXT NOT NULL
         );",
    )
    .map_err(|e| e.to_string())?;
    Ok(db)
}

#[tauri::command]
pub fn load_companion(app: AppHandle) -> Result<Option<String>, String> {
    database(&app)?
        .query_row("SELECT publication FROM companion WHERE id = 1", [], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_companion(app: AppHandle, base: i64, publication: String) -> Result<(), String> {
    let data: serde_json::Value = serde_json::from_str(&publication).map_err(|e| e.to_string())?;
    let next = base.checked_add(1).ok_or("invalid revision")?;
    if base < 0 || data["revision"].as_i64() != Some(next) {
        return Err("invalid revision".into());
    }
    let db = database(&app)?;
    let changed = if base == 0 {
        db.execute(
            "INSERT OR IGNORE INTO companion VALUES(1, ?1, ?2)",
            params![next, publication],
        )
    } else {
        db.execute(
            "UPDATE companion SET revision=?1, publication=?2 WHERE id=1 AND revision=?3",
            params![next, publication, base],
        )
    }
    .map_err(|e| e.to_string())?;
    if changed == 1 {
        Ok(())
    } else {
        Err("STALE_REVISION".into())
    }
}

// The desktop can be used for weeks before the first world publication.
// Keep small independent checkpoints, including for this initial visitor.
// Advancing a habit must never invalidate a pending world proposal.
fn life_database(app: &AppHandle) -> Result<Connection, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_daily(&dir.join("life.sqlite3"))
}

fn open_daily(path: &std::path::Path) -> Result<Connection, String> {
    let db = Connection::open(path).map_err(|e| e.to_string())?;
    db.execute_batch(
        "PRAGMA secure_delete = ON;
         CREATE TABLE IF NOT EXISTS daily(
             profile TEXT PRIMARY KEY, revision INTEGER NOT NULL, memory TEXT NOT NULL
         );",
    )
    .map_err(|e| e.to_string())?;
    Ok(db)
}

#[tauri::command]
pub fn load_life(app: AppHandle, profile: String) -> Result<Option<(i64, String)>, String> {
    read_daily(&life_database(&app)?, &profile)
}

fn read_daily(db: &Connection, profile: &str) -> Result<Option<(i64, String)>, String> {
    db.query_row(
        "SELECT revision,memory FROM daily WHERE profile=?1",
        [profile],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_life(app: AppHandle, profile: String, base: i64, memory: String) -> Result<(), String> {
    write_daily(&life_database(&app)?, &profile, base, &memory)
}

fn write_daily(db: &Connection, profile: &str, base: i64, memory: &str) -> Result<(), String> {
    let changed = if base == 0 {
        db.execute(
            "INSERT OR IGNORE INTO daily VALUES(?1,1,?2)",
            params![profile, memory],
        )
    } else {
        db.execute(
            "UPDATE daily SET revision=revision+1,memory=?1 WHERE profile=?2 AND revision=?3",
            params![memory, profile, base],
        )
    }
    .map_err(|e| e.to_string())?;
    if changed == 1 {
        Ok(())
    } else {
        Err("STALE_LIFE".into())
    }
}

#[test]
fn daily_reopen_keeps_distinct_profiles_and_rejects_stale_snapshots() {
    let path = std::env::temp_dir().join(format!("voxlet-daily-{}.sqlite3", uuid::Uuid::new_v4()));
    let db = open_daily(&path).unwrap();
    assert_eq!(read_daily(&db, "lamplighter").unwrap(), None);
    write_daily(&db, "lamplighter", 0, "first").unwrap();
    write_daily(&db, "resident.demo", 0, "other").unwrap();
    drop(db);
    let db = open_daily(&path).unwrap();
    assert_eq!(
        read_daily(&db, "lamplighter").unwrap(),
        Some((1, "first".into()))
    );
    write_daily(&db, "lamplighter", 1, "second").unwrap();
    for stale in [0, 1] {
        assert_eq!(
            write_daily(&db, "lamplighter", stale, "stale").unwrap_err(),
            "STALE_LIFE"
        );
    }
    assert_eq!(
        read_daily(&db, "lamplighter").unwrap(),
        Some((2, "second".into()))
    );
    assert_eq!(
        read_daily(&db, "resident.demo").unwrap(),
        Some((1, "other".into()))
    );
    drop(db);
    std::fs::remove_file(path).unwrap();
}
