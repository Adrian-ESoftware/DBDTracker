use dbd_core::{AppPaths, Database, MatchQuery, UserConfig};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let paths = AppPaths::resolve()?;
    println!("Using isolated data dir: {}", paths.data_dir().display());

    let cfg = UserConfig::load(&paths.config_path());
    println!(
        "Loaded config: theme={}, user_email={:?}, has_auth_store={}, interval={}s",
        cfg.theme,
        cfg.user_email,
        cfg.auth_store.is_some(),
        cfg.collector_interval_sec
    );

    let t0 = Instant::now();
    let mut db = Database::open(&paths.db_path(), cfg.user_email.clone())?;
    println!("Opened + migrated DB in {:?}", t0.elapsed());

    let stats = db.get_db_stats(&paths)?;
    println!(
        "DB Stats before compaction: db={} bytes, wal={} bytes, matches={}, participants={}, raw_json={} bytes",
        stats.db_size_bytes,
        stats.wal_size_bytes,
        stats.matches_count,
        stats.participants_count,
        stats.raw_json_bytes
    );

    let ov = db.get_overview()?;
    println!(
        "Overview: total={}, surv={} ({}%, {}), killer={} ({}%, {}), avg_score={}",
        ov.total_matches,
        ov.survivor_matches,
        ov.survivor_winrate,
        ov.survivor_stats,
        ov.killer_matches,
        ov.killer_winrate,
        ov.killer_stats,
        ov.average_score
    );

    let t_fts = Instant::now();
    let page = db.query_matches(&MatchQuery {
        search: Some("Rotten".into()),
        limit: 20,
        offset: 0,
        ..Default::default()
    })?;
    println!(
        "FTS5 search 'Rotten': {} total matches in {:?}",
        page.total_count,
        t_fts.elapsed()
    );

    let kills_dist = db.get_kill_distribution()?;
    println!("Kill distribution buckets: {:?}", kills_dist);

    let builds = db.get_builds("all", 2)?;
    println!("Repeated builds count: {}", builds.len());

    let matchups = db.get_matchups("killer_x_map", 2)?;
    println!("Repeated matchups count: {}", matchups.len());

    let report = db.compact_database()?;
    println!(
        "Compaction report: before={} bytes, after={} bytes, compressed_rows={}, pruned_snapshots={}",
        report.before_bytes, report.after_bytes, report.compressed_rows, report.pruned_snapshots
    );

    let ov_after = db.get_overview()?;
    assert_eq!(ov.total_matches, ov_after.total_matches);
    println!("Post-compaction integrity check PASSED!");
    Ok(())
}
