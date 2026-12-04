use rusqlite::{Connection, OpenFlags};

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| r"C:\Users\thaqi\.local\share\opencode\opencode.db".into());
    let c = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open");
    c.pragma_update(None, "query_only", true).ok();
    let sql = "SELECT COUNT(*), COUNT(DISTINCT project_id),
        COALESCE(SUM(tokens_input),0), COALESCE(SUM(tokens_output),0),
        COALESCE(SUM(tokens_reasoning),0), COALESCE(SUM(tokens_cache_read),0),
        COALESCE(SUM(tokens_cache_write),0), COALESCE(SUM(cost),0.0)
        FROM session_v2";
    let mut st = c.prepare(sql).unwrap();
    let row = st
        .query_row([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, f64>(7)?,
            ))
        })
        .unwrap();
    println!("chats={} projects={}", row.0, row.1);
    println!(
        "in={} out={} reason={} cache_r={} cache_w={} cost={}",
        row.2, row.3, row.4, row.5, row.6, row.7
    );
    let total = row.2 + row.3 + row.4 + row.5 + row.6;
    println!("total={}", total);
    let mut st2 = c.prepare("SELECT COUNT(*) FROM project").unwrap();
    println!(
        "project_rows={}",
        st2.query_row([], |r| r.get::<_, i64>(0)).unwrap()
    );
}
