//! Rankings that combine the taste of several users.

use shared::{
    catalog::Artist,
    stats::{Affinity, AffinityAlbum, AffinityMode, AffinityTrack, Interval, ItemKind, UserShare},
};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use super::catalog;

/// Item ids with the share each user gives them, best first. A user without
/// plays in the interval has a share of 0.
async fn shares(
    db: impl PgExecutor<'_>,
    kind: ItemKind,
    user_ids: &[Uuid],
    interval: Interval,
    mode: AffinityMode,
    limit: i64,
) -> sqlx::Result<Vec<Affinity<String>>> {
    let rows = sqlx::query!(
        r#"WITH listeners AS (
             SELECT DISTINCT user_id FROM unnest($1::uuid[]) AS wanted (user_id)
         ), counts AS (
             SELECT user_id,
                    CASE $2 WHEN 'track' THEN track_id WHEN 'album' THEN album_id
                            ELSE primary_artist_id END AS item_id,
                    count(*) AS count
             FROM plays
             WHERE user_id = ANY($1) AND NOT blacklisted_by_artist
               AND played_at > $3 AND played_at < $4
             GROUP BY 1, 2
         ), totals AS (
             SELECT user_id, sum(count) AS total FROM counts GROUP BY user_id
         ), shares AS (
             SELECT item_id, user_id, coalesce(counts.count, 0) AS count,
                    coalesce(counts.count / totals.total, 0)::float8 AS share
             FROM (SELECT DISTINCT item_id FROM counts WHERE item_id IS NOT NULL) items
             CROSS JOIN listeners
             LEFT JOIN counts USING (item_id, user_id)
             LEFT JOIN totals USING (user_id)
         )
         SELECT item_id AS "item_id!", avg(share) AS "average!", min(share) AS "minima!",
                array_agg(user_id ORDER BY user_id) AS "user_ids!",
                array_agg(count ORDER BY user_id) AS "counts!",
                array_agg(share ORDER BY user_id) AS "shares!"
         FROM shares
         GROUP BY item_id
         ORDER BY CASE $5 WHEN 'average' THEN avg(share) ELSE min(share) END DESC, item_id
         LIMIT $6"#,
        user_ids,
        kind.as_str(),
        interval.start,
        interval.end,
        mode.as_str(),
        limit,
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Affinity {
            item: row.item_id,
            average: row.average,
            minima: row.minima,
            users: row
                .user_ids
                .into_iter()
                .zip(row.counts)
                .zip(row.shares)
                .map(|((user_id, count), share)| UserShare {
                    user_id,
                    count,
                    share,
                })
                .collect(),
        })
        .collect())
}

/// Replaces ids by items, and drops ids that are not stored yet.
fn resolve<T>(
    ranking: Vec<Affinity<String>>,
    item: impl Fn(&str) -> Option<T>,
) -> Vec<Affinity<T>> {
    ranking
        .into_iter()
        .filter_map(|entry| {
            Some(Affinity {
                item: item(&entry.item)?,
                average: entry.average,
                minima: entry.minima,
                users: entry.users,
            })
        })
        .collect()
}

fn ids(ranking: &[Affinity<String>]) -> Vec<String> {
    ranking.iter().map(|entry| entry.item.clone()).collect()
}

pub async fn tracks(
    db: &PgPool,
    user_ids: &[Uuid],
    interval: Interval,
    mode: AffinityMode,
    limit: i64,
) -> sqlx::Result<Vec<Affinity<AffinityTrack>>> {
    let ranking = shares(db, ItemKind::Track, user_ids, interval, mode, limit).await?;
    let details = catalog::track_details(db, &ids(&ranking)).await?;
    Ok(resolve(ranking, |id| {
        let details = details.get(id)?;
        Some(AffinityTrack {
            track: details.track.clone(),
            album: details.album.clone()?,
            artist: details.artists.first()?.clone(),
        })
    }))
}

pub async fn albums(
    db: &PgPool,
    user_ids: &[Uuid],
    interval: Interval,
    mode: AffinityMode,
    limit: i64,
) -> sqlx::Result<Vec<Affinity<AffinityAlbum>>> {
    let ranking = shares(db, ItemKind::Album, user_ids, interval, mode, limit).await?;
    let albums = catalog::albums(db, &ids(&ranking)).await?;
    let artist_ids: Vec<_> = albums
        .values()
        .filter_map(|album| album.artist_ids.first().cloned())
        .collect();
    let artists = catalog::artists(db, &artist_ids).await?;
    Ok(resolve(ranking, |id| {
        let album = albums.get(id)?;
        let artist = artists.get(album.artist_ids.first()?)?;
        Some(AffinityAlbum {
            album: album.clone(),
            artist: artist.clone(),
        })
    }))
}

pub async fn artists(
    db: &PgPool,
    user_ids: &[Uuid],
    interval: Interval,
    mode: AffinityMode,
    limit: i64,
) -> sqlx::Result<Vec<Affinity<Artist>>> {
    let ranking = shares(db, ItemKind::Artist, user_ids, interval, mode, limit).await?;
    let artists = catalog::artists(db, &ids(&ranking)).await?;
    Ok(resolve(ranking, |id| artists.get(id).cloned()))
}
