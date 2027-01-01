//! D68: follower counts are stored per entity (latest + a snapshot), and search can be narrowed
//! by a follower floor and a category at the same time as by text.

use orbital::models::MemberStat;
use orbital::store::SearchOpts;

fn opts(min: Option<i64>, category: Option<&'static str>) -> SearchOpts<'static> {
    SearchOpts { min_followers: min, category, order: None, countries: None }
}
use sqlx::PgPool;
use uuid::Uuid;

async fn member_with_entity(
    pool: &PgPool,
    handle: &str,
    category: &str,
    followers: Option<i32>,
) -> Uuid {
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (handle, display_name, trust_level) VALUES ($1, $1, 0) RETURNING id",
    )
    .bind(handle)
    .fetch_one(pool)
    .await
    .expect("user");
    sqlx::query("INSERT INTO verticals (slug, label, description, icon, nsfw, sort) VALUES ($1, $1, '', 'dot', false, 1) ON CONFLICT (slug) DO NOTHING")
        .bind(category)
        .execute(pool)
        .await
        .expect("vertical");
    sqlx::query("INSERT INTO user_verticals (user_id, vertical_slug, role) VALUES ($1, $2, 'primary')")
        .bind(user_id)
        .bind(category)
        .execute(pool)
        .await
        .expect("primary");
    sqlx::query("INSERT INTO categories (slug, label, sort, nsfw) VALUES ($1, $1, 1, false) ON CONFLICT (slug) DO NOTHING")
        .bind(category)
        .execute(pool)
        .await
        .expect("category");
    let entity_id: Uuid = sqlx::query_scalar(
        "INSERT INTO entities (slug, kind, canonical_key, title, category_slug, followers)
         VALUES ($1, 'person', $2, $1, $3, $4) RETURNING id",
    )
    .bind(handle)
    .bind(format!("https://example.test/{handle}"))
    .bind(category)
    .bind(followers)
    .fetch_one(pool)
    .await
    .expect("entity");
    sqlx::query("INSERT INTO entity_people (entity_id, user_id, role) VALUES ($1, $2, 'subject')")
        .bind(entity_id)
        .bind(user_id)
        .execute(pool)
        .await
        .expect("subject");
    entity_id
}

#[sqlx::test]
async fn a_follower_floor_and_a_category_narrow_the_same_search(pool: PgPool) {
    let big = member_with_entity(&pool, "big-one", "youtube", Some(50_000)).await;
    let mid = member_with_entity(&pool, "mid-one", "youtube", Some(2_500)).await;
    let small = member_with_entity(&pool, "small-one", "youtube", Some(100)).await;
    let unknown = member_with_entity(&pool, "unknown-one", "youtube", None).await;
    let other = member_with_entity(&pool, "other-one-cat", "gaming", Some(80_000)).await;
    let _ = (big, mid, small, unknown, other);

    let handles = |rows: Vec<MemberStat>| -> Vec<String> {
        rows.into_iter().map(|m| m.handle).collect()
    };

    // Above 2k, category youtube: the two who clear the floor, in handle order.
    let (rows, _) = orbital::store::search_filtered(&pool, "one", true, opts(Some(2_000), Some("youtube")))
        .await
        .expect("filtered search");
    assert_eq!(handles(rows), vec!["big-one", "mid-one"], "small and unknown are below the floor");

    // A threshold excludes the unknown one rather than treating NULL as 0 (which would still pass 0
    // only) — and a zero threshold excludes nobody.
    let (rows, _) = orbital::store::search_filtered(&pool, "one", true, opts(Some(1), Some("youtube")))
        .await
        .expect("min 1");
    assert_eq!(handles(rows), vec!["big-one", "mid-one", "small-one"]);
    let (rows, _) = orbital::store::search_filtered(&pool, "one", true, opts(None, Some("youtube")))
        .await
        .expect("category only");
    assert_eq!(handles(rows).len(), 4, "no floor: the unknown one is included");
    let (rows, _) = orbital::store::search_filtered(&pool, "one", true, opts(None, None))
        .await
        .expect("no filters");
    assert_eq!(handles(rows).len(), 5, "no category: gaming is included too");
    let (rows, _) = orbital::store::search_filtered(&pool, "one", true, opts(Some(10_000), None))
        .await
        .expect("floor only");
    assert_eq!(handles(rows), vec!["big-one", "other-one-cat"], "the floor crosses categories");

    // The member row carries the count so the card can print it.
    let (rows, _) = orbital::store::search_filtered(&pool, "big-one", true, opts(None, None))
        .await
        .expect("by name");
    assert_eq!(rows[0].followers, Some(50_000));
}

#[sqlx::test]
async fn a_measurement_is_a_snapshot_plus_the_latest_count(pool: PgPool) {
    let entity = member_with_entity(&pool, "measured", "youtube", None).await;
    orbital::store::record_followers(&pool, entity, "bluesky", 1_234)
        .await
        .expect("first");
    orbital::store::record_followers(&pool, entity, "bluesky", 2_000)
        .await
        .expect("second");

    let (followers, platform): (Option<i32>, Option<String>) = sqlx::query_as(
        "SELECT followers, followers_platform FROM entities WHERE id = $1",
    )
    .bind(entity)
    .fetch_one(&pool)
    .await
    .expect("entity");
    assert_eq!(followers, Some(2_000), "the latest measurement is what the filter reads");
    assert_eq!(platform.as_deref(), Some("bluesky"));
    let snaps: i64 = sqlx::query_scalar("SELECT count(*) FROM follower_snapshots WHERE entity_id = $1")
        .bind(entity)
        .fetch_one(&pool)
        .await
        .expect("count");
    assert_eq!(snaps, 2, "both observations are kept");

    // A failed attempt changes nothing but the tried marker.
    orbital::store::mark_followers_tried(&pool, entity).await.expect("tried");
    let (followers, tried): (Option<i32>, bool) = sqlx::query_as(
        "SELECT followers, followers_tried_at IS NOT NULL FROM entities WHERE id = $1",
    )
    .bind(entity)
    .fetch_one(&pool)
    .await
    .expect("entity");
    assert_eq!((followers, tried), (Some(2_000), true));
}

#[sqlx::test]
async fn the_work_list_is_the_queue_and_drops_a_row_it_just_tried(pool: PgPool) {
    let entity = member_with_entity(&pool, "queued", "youtube", None).await;
    sqlx::query("INSERT INTO entity_handles (entity_id, platform, handle) VALUES ($1, 'bluesky', 'queued.test')")
        .bind(entity)
        .execute(&pool)
        .await
        .expect("handle");

    let queue = orbital::store::follower_targets_bluesky(&pool, 10).await.expect("queue");
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0], (entity, "queued.test".to_string()));

    orbital::store::mark_followers_tried(&pool, entity).await.expect("tried");
    let queue = orbital::store::follower_targets_bluesky(&pool, 10).await.expect("queue");
    assert!(queue.is_empty(), "a tried entity leaves the queue for a week");
}

#[sqlx::test]
async fn a_rank_badge_needs_a_cohort_and_reads_the_position(pool: PgPool) {
    for i in 1..=25 {
        member_with_entity(&pool, &format!("rankent-{i:02}"), "rankcat", Some(i * 100)).await;
    }
    let (mut rows, _) =
        orbital::store::search_filtered(&pool, "rankent-", true, SearchOpts::default())
            .await
            .expect("search");
    assert_eq!(rows.len(), 25, "all 25 in the category came back");
    orbital::store::attach_follower_ranks(&pool, &mut rows)
        .await
        .expect("ranks");
    let pct = |handle: &str| rows.iter().find(|m| m.handle == handle).unwrap().followers_pct;
    assert_eq!(pct("rankent-25"), Some(4), "position 1 of 25 is top 4%");
    assert_eq!(pct("rankent-24"), Some(8), "position 2 of 25 is top 8%");
    assert_eq!(pct("rankent-01"), Some(100), "last of 25 is top 100%");

    // Under the cohort floor the badge is absent rather than a lie about three people.
    for i in 1..=3 {
        member_with_entity(&pool, &format!("tinyent-{i}"), "tinycat", Some(i * 10)).await;
    }
    let (mut rows, _) =
        orbital::store::search_filtered(&pool, "tinyent-", true, SearchOpts::default())
            .await
            .expect("search");
    orbital::store::attach_follower_ranks(&pool, &mut rows)
        .await
        .expect("ranks");
    assert!(rows.iter().all(|m| m.followers_pct.is_none()), "cohort of 3: no badge");

    // The order=followers option puts the biggest count first; the default stays A–Z.
    let (by_followers, _) = orbital::store::search_filtered(
        &pool,
        "rankent-",
        true,
        SearchOpts { min_followers: None, category: Some("rankcat"), order: Some("followers"), countries: None },
    )
    .await
    .expect("ordered");
    assert_eq!(by_followers[0].handle, "rankent-25");
    assert_eq!(by_followers[24].handle, "rankent-01");
    let (plain, _) = orbital::store::search_filtered(
        &pool,
        "rankent-",
        true,
        SearchOpts { min_followers: None, category: Some("rankcat"), order: None, countries: None },
    )
    .await
    .expect("plain");
    assert_eq!(plain[0].handle, "rankent-01");
}
