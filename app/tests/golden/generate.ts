// Runs the original queries on an invented listening history. See README.md.
import { writeFileSync } from "fs";

import { connect as mongoConnect, disconnect, Types } from "mongoose";

import * as db from "./src/database";
import {
  getAlbumSongs,
  getFirstAndLastListenedAlbum,
  searchAlbum,
} from "./src/database/queries/album";
import {
  CollaborativeMode,
  getCollaborativeBestAlbums,
  getCollaborativeBestArtists,
  getCollaborativeBestSongs,
} from "./src/database/queries/collaborative";
import {
  AlbumModel,
  ArtistModel,
  InfosModel,
  TrackModel,
  UserModel,
} from "./src/database/Models";
import { Timesplit } from "./src/tools/types";

// Deterministic random numbers (mulberry32).
let seed = 20261222;
function random() {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const below = (n: number) => Math.floor(random() * n);

const image = (id: string) => [{ url: `https://img.test/${id}`, height: 64, width: 64 }];
const spotify = (type: string, id: string) => ({
  id,
  href: `https://api.test/${type}s/${id}`,
  uri: `spotify:${type}:${id}`,
  external_urls: { spotify: `https://open.test/${type}/${id}` },
  type,
});

export function createDataset() {
  // Mixed case on purpose: MongoDB breaks ties byte by byte.
  const artists = Array.from({ length: 14 }, (_, i) => ({
    ...spotify("artist", `${i % 2 ? "a" : "B"}rtist${i}`),
    name: `Artist (${i})`,
    genres: i % 3 ? ["pop"] : [],
    images: image(`artist${i}`),
  }));
  const releases = ["1969", "1987-03", "2001-09-11", "2015-01-30", "2023-12-31"];
  const albums = Array.from({ length: 22 }, (_, i) => ({
    ...spotify("album", `${i % 2 ? "Z" : "c"}album${i}`),
    name: `Album ${i}`,
    album_type: i % 4 ? "album" : "single",
    artists: [artists[i % 14]!.id],
    genres: [],
    copyrights: [{ text: `Label ${i}`, type: "C" }],
    images: image(`album${i}`),
    release_date: releases[i % 5]!,
    release_date_precision: ["year", "month", "day", "day", "day"][i % 5]!,
  }));
  const tracks = Array.from({ length: 60 }, (_, i) => {
    const album = albums[i % 22]!;
    const others = artists.filter((a) => a.id !== album.artists[0]);
    const extra = i % 3 ? 0 : 1 + (i % 4);
    return {
      ...spotify("track", `${i % 2 ? "T" : "t"}rack${i}`),
      name: i === 7 ? "100% (Live) [Remix]" : `Track ${i}`,
      album: album.id,
      artists: [
        album.artists[0]!,
        ...others.slice(i % 9, (i % 9) + extra).map((a) => a.id),
      ],
      disc_number: 1,
      track_number: (i % 22) + 1,
      duration_ms: 90_000 + below(300_000),
      explicit: i % 5 === 0,
      is_local: false,
      preview_url: null,
    };
  });

  const user = (i: number, settings: object, blacklistedArtists: string[]) => ({
    _id: `65a000000000000000000${String(i).padStart(3, "0")}`,
    username: `user${i}`,
    admin: i === 1,
    spotifyId: `spotify-user-${i}`,
    accessToken: `access-${i}`,
    refreshToken: `refresh-${i}`,
    expiresIn: 1_735_000_000_000,
    lastTimestamp: 1_738_000_000_000,
    publicToken: i === 1 ? "11111111-2222-4333-8444-555555555555" : null,
    settings: {
      historyLine: false,
      preferredStatsPeriod: "month",
      darkMode: "dark",
      dateFormat: "en-GB",
      blacklistedArtists,
      ...settings,
    },
  });
  const users = [
    user(1, { nbElements: 10, metricUsed: "number" }, [artists[3]!.id]),
    user(2, { nbElements: 5, metricUsed: "duration", timezone: "America/New_York" }, []),
  ];

  // Sessions of several songs, from autumn 2023 to February 2025: two changes
  // of year and of daylight saving time.
  const plays: [number, string, number][] = [];
  users.forEach((_, owner) => {
    let time = Date.UTC(2023, 9, 20, 6);
    while (time < Date.UTC(2025, 1, 10)) {
      const songs = 1 + below(8);
      for (let i = 0; i < songs; i += 1) {
        // Prefers low numbers, so that rankings have clear winners.
        const track = tracks[Math.floor(random() ** 2 * tracks.length)]!;
        plays.push([owner, track.id, time]);
        time += track.duration_ms + below(4) * 1000 + (below(12) ? 0 : 700_000);
      }
      time += 3_600_000 * (3 + below(90)) + below(3_600_000);
    }
  });
  return { users, artists, albums, tracks, plays };
}

type Dataset = ReturnType<typeof createDataset>;

export async function store({ users, artists, albums, tracks, plays }: Dataset) {
  const tracksById = new Map(tracks.map((t) => [t.id, t]));
  await ArtistModel.insertMany(artists);
  await AlbumModel.insertMany(albums);
  await TrackModel.insertMany(tracks as any[]);
  await UserModel.insertMany(users as any[]);
  await InfosModel.insertMany(
    plays.map(([owner, id, time]) => {
      const track = tracksById.get(id)!;
      const user = users[owner]!;
      const banned = user.settings.blacklistedArtists.includes(track.artists[0]!);
      return {
        owner: new Types.ObjectId(user._id),
        id,
        albumId: track.album,
        primaryArtistId: track.artists[0],
        artistIds: track.artists,
        durationMs: track.duration_ms,
        played_at: new Date(time),
        ...(banned ? { blacklistedBy: ["artist"] } : {}),
      };
    }) as any[],
  );
}

type Pair = [string, number];

/**
 * For rankings where the original leaves the order of ties open: all counts,
 * and the items above the last count, with ties sorted by id.
 */
function openTies(pairs: Pair[]) {
  const last = pairs.at(-1)?.[1];
  return {
    counts: pairs.map(([, count]) => count),
    items: pairs
      .filter(([, count]) => count !== last)
      .sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1)),
  };
}

const zip = (items: any[], counts: number[]): Pair[] =>
  items.map((item, i) => [item.id, counts[i]!]);
// Fixed field order, and nothing but the period.
const period = (id: any) =>
  id && Object.fromEntries(
    ["year", "month", "week", "day", "hour"].filter((k) => k in id).map((k) => [k, id[k]]),
  );
const round = (n: number) => Math.round(n * 1e9) / 1e9;
const kinds = ["track", "album", "artist"] as const;

async function statistics(user: any, start: Date, end: Date) {
  const splits: Record<string, any> = {};
  for (const split of Object.values(Timesplit)) {
    // Hours would make the file large. Days group the same way.
    if (split === Timesplit.hour && end.getTime() - start.getTime() > 40 * 86_400_000) {
      continue;
    }
    const per = async (rows: Promise<any[]>, value: (row: any) => any) =>
      (await rows).map((row) => [period(row._id), value(row)]);
    splits[split] = {
      most_listened_songs: await per(
        db.getMostListenedSongs(user, start, end, split),
        (r) => zip(r.tracks, r.counts),
      ),
      most_listened_artists: await per(
        db.getMostListenedArtist(user, start, end, split),
        (r) => zip(r.artists, r.counts),
      ),
      best_artists: await per(
        db.getBestArtistsPer(user, start, end, split),
        (r) => zip(r.artists, r.counts),
      ),
      different_artists: await per(
        db.differentArtistsPer(user, start, end, split),
        (r) => zip(r.artists, r.counts),
      ),
      songs: await per(db.getSongsPer(user, start, end, split), (r) => [r.count, r.differents]),
      time: await per(db.getTimePer(user, start, end, split), (r) => r.count),
      release_year: await per(db.albumDateRatio(user, start, end, split), (r) => [
        round(r.totalYear),
        r.count,
      ]),
      featurings: await per(db.featRatio(user, start, end, split), (r) => [
        [r[1], r[2], r[3], r[4], r[5]],
        r.totalPeople,
        r.count,
        round(r.average),
      ]),
    };
  }
  const tops: Record<string, any> = {};
  const hours: Record<string, any> = {};
  for (const kind of kinds) {
    tops[kind] = (await db.getBest(db.ItemType[kind], user, start, end, 8, 3)).map((r: any) => [
      r._id,
      r.count,
      r.duration_ms,
      r.differents,
      r.total_count,
      r.total_duration_ms,
    ]);
    hours[kind] = (await db.getBestOfHour(db.ItemType[kind], user, start, end)).map((r: any) => [
      r.hour,
      r.total,
      openTies(r.items.map((i: any) => [i.itemId, i.total])),
    ]);
  }
  return {
    splits,
    tops,
    hours,
    by_hour: (await db.getDayRepartition(user, start, end)).map((r) => [r._id, r.count]),
    history: (await db.getSongs(user._id.toString(), 5, 20, { start, end })).map((r) => [
      r.id,
      r.played_at.getTime(),
      r.track.full_album.id,
      r.track.full_artists.map((a: any) => a.id).sort(),
    ]),
    sessions: (await db.getLongestListeningSession(user._id.toString(), start, end)).map((s) => [
      s.sessionLength,
      s.distanceToLast.distance.map((d: any) => [d.info.id, d.info.played_at.getTime()]),
    ]),
  };
}

async function details(user: any, dataset: Dataset) {
  const ends = (r: any) => r && [r.first.played_at.getTime(), r.last.played_at.getTime()];
  const months = (rows: any[]) =>
    openTies(rows.map((r) => [`${r._id.year}-${r._id.month}`, r.count]));
  const rank = (r: any) => r && [r.index, r.isMax, r.isMin, r.results.map((i: any) => [i.id, i.count])];
  const counted = (rows: any[], item: string) =>
    openTies(rows.map((r) => [r[item].id, r.count]));

  const result: Record<string, any> = { artist: {}, album: {}, track: {} };
  for (const { id } of dataset.artists) {
    const total = await db.getTotalListeningOfArtist(user, id);
    result.artist[id] = {
      total: total ? [total.count, total.differents] : [0, 0],
      ends: ends(await db.getFirstAndLastListened(user, id)) ?? null,
      months: months(await db.bestPeriodOfArtist(user, id)),
      songs: counted(await db.getMostListenedSongOfArtist(user, id, 10), "track"),
      albums: counted(await db.getMostListenedAlbumOfArtist(user, id), "album"),
      hours: (await db.getDayRepartitionOfArtist(user, id)).map((r: any) => [
        r._id,
        r.count,
        r.duration,
      ]),
      rank: rank(await db.getRankOf(db.ItemType.artist, user, id)),
    };
  }
  for (const { id } of dataset.albums) {
    result.album[id] = {
      ends: ends(await getFirstAndLastListenedAlbum(user, id)) ?? null,
      songs: counted(await getAlbumSongs(user, id), "track"),
      rank: rank(await db.getRankOf(db.ItemType.album, user, id)),
    };
  }
  for (const { id } of dataset.tracks) {
    result.track[id] = {
      total: await db.getTrackListenedCount(user, id),
      ends: ends(await db.getTrackFirstAndLastListened(user, id)) ?? null,
      months: months(await db.bestPeriodOfTrack(user, id)),
      recent: (await db.getTrackRecentHistory(user, id)).map((p) => p.played_at.getTime()),
      rank: rank(await db.getRankOf(db.ItemType.track, user, id)),
    };
  }
  return result;
}

async function affinities(users: any[], start: Date, end: Date) {
  const ids = users.map((u) => u._id.toString());
  const result: Record<string, any> = {};
  for (const mode of Object.values(CollaborativeMode)) {
    const score = mode === CollaborativeMode.AVERAGE ? "average_percents" : "minima";
    const ranking = async (rows: Promise<any[]>) =>
      openTies((await rows).map((r) => [r._id, round(r[score])]));
    result[mode] = {
      track: await ranking(getCollaborativeBestSongs(ids, start, end, mode, 30)),
      album: await ranking(getCollaborativeBestAlbums(ids, start, end, mode)),
      artist: await ranking(getCollaborativeBestArtists(ids, start, end, mode)),
    };
  }
  return result;
}

async function main() {
  const connection = await mongoConnect(process.env.MONGO_ENDPOINT!);
  if (connection.connection.db!.databaseName !== "golden") {
    throw new Error("MONGO_ENDPOINT must name the `golden` database, which is wiped");
  }
  await connection.connection.dropDatabase();
  const dataset = createDataset();
  await store(dataset);

  const users = await UserModel.find().sort({ _id: 1 });
  const intervals = [
    [Date.UTC(2023, 0, 1), Date.UTC(2026, 0, 1)],
    [Date.UTC(2024, 9, 20, 13, 30), Date.UTC(2024, 10, 10, 3)],
  ];
  const expected = {
    intervals: await Promise.all(
      intervals.map(async ([start, end]) => ({
        start,
        end,
        users: await Promise.all(
          users.map((user) => statistics(user, new Date(start!), new Date(end!))),
        ),
        affinity: await affinities(users, new Date(start!), new Date(end!)),
      })),
    ),
    details: await Promise.all(users.map((user) => details(user, dataset))),
    search: {
      artist: (await db.searchArtist("ARTIST")).map((a) => a.id).sort(),
      track: (await db.searchTrack("track 1")).map((t) => t.id).sort(),
      album: (await searchAlbum("album 2")).map((a) => a.id).sort(),
    },
  };
  writeFileSync("dataset.json", JSON.stringify(dataset));
  writeFileSync("expected.json", JSON.stringify(expected));
  console.log(`${dataset.plays.length} plays`);
  await disconnect();
}

if (process.argv[1]?.endsWith("generate.ts")) {
  main().catch((error) => {
    console.error(error);
    process.exit(1);
  });
}
