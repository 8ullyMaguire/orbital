//! D70: `orbital og --limit N` draws only cards that do not exist yet. After the Wikidata import
//! the deploy's pre-generation spent an hour in rsvg-convert drawing 45,000 cards nobody had asked
//! for; the `/og/{file}` route renders any missing card on demand, so a bounded pass is enough.

use sqlx::PgPool;

#[sqlx::test]
async fn a_limited_run_draws_only_the_cards_that_do_not_exist_yet(pool: PgPool) {
    for handle in ["ogone", "ogtwo", "ogthree"] {
        sqlx::query("INSERT INTO users (handle, display_name, trust_level) VALUES ($1, $1, 0)")
            .bind(handle)
            .execute(&pool)
            .await
            .expect("user");
    }
    let dir = std::env::temp_dir().join(format!("orbital-og-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");

    let first = orbital::ops::og(&pool, &dir, None, 1).await.expect("og");
    assert_eq!(first, 1, "a limit of one draws exactly one missing card");
    let svgs = std::fs::read_dir(&dir)
        .expect("ls")
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".svg"))
        .count();
    assert_eq!(svgs, 1, "one card (svg; plus its png when rsvg-convert is installed)");

    let second = orbital::ops::og(&pool, &dir, None, 5).await.expect("og again");
    assert_eq!(second, 2, "the two still missing, the existing one untouched");
    let third = orbital::ops::og(&pool, &dir, None, 5).await.expect("og third");
    assert_eq!(third, 0, "nothing missing: nothing drawn");

    // 0 keeps the old meaning: every card (so a stale one can be redrawn).
    let all = orbital::ops::og(&pool, &dir, None, 0).await.expect("og all");
    assert_eq!(all, 3, "limit 0 walks every card");
    let _ = std::fs::remove_dir_all(&dir);
}
