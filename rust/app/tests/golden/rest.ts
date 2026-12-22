// Records what the original server answers over HTTP. See README.md.
import { writeFileSync } from "fs";

import { connect as mongoConnect, disconnect } from "mongoose";

import { createDataset, store } from "./generate";
import { app } from "./src/app";
import { GlobalPreferencesModel, PrivateDataModel } from "./src/database/Models";

const token = "11111111-2222-4333-8444-555555555555";
const long = "start=2023-01-01&end=2026-01-01";
const short = "start=2024-10-20T13:30:00.000Z&end=2024-10-24T03:00:00.000Z";
const guest = (path: string) =>
  `${path}${path.includes("?") ? "&" : "?"}token=${token}`;

const paths = [
  "/me",
  "/global/preferences",
  "/accounts",
  "/spotify/gethistory?number=5&offset=2",
  `/spotify/gethistory?number=20&offset=0&${short}`,
  ...["most_listened", "most_listened_artist", "best_artists_per", "songs_per", "time_per"]
    .concat(["album_date_ratio", "feat_ratio", "different_artists_per"])
    .flatMap((name) => [
      `/spotify/${name}?${long}&timeSplit=all`,
      `/spotify/${name}?${short}&timeSplit=hour`,
      `/spotify/${name}?${short}`,
      ...(name.includes("artist") || name === "most_listened" ? [] : [`/spotify/${name}?${long}&timeSplit=week`]),
    ]),
  `/spotify/time_per_hour_of_day?${long}`,
  ...["songs", "albums", "artists"].flatMap((name) => [
    `/spotify/top/${name}?${long}&nb=5&offset=2`,
    `/spotify/top/${name}?${short}&nb=30`,
    `/spotify/top/hour-repartition/${name}?${short}`,
  ]),
  `/spotify/top/sessions?${long}`,
  "/artist/artist1,Brtist2,nobody",
  "/artist/artist1/stats",
  "/artist/artist1/rank",
  "/artist/search/ARTIST",
  "/album/Zalbum1,calbum2",
  "/album/Zalbum1/stats",
  "/album/Zalbum1/rank",
  "/track/Track1,track2",
  "/track/Track1/stats",
  "/track/Track1/rank",
  "/search/lbum 2",
  "/search/rack 1",
  // Errors
  "/artist/nobody",
  "/artist/nobody/stats",
  "/album/nothing",
  "/album/nothing/rank",
  "/track/nothing/stats",
  "/search/ab",
  "/spotify/songs_per",
  "/spotify/songs_per?start=yesterday",
  `/spotify/songs_per?${long}&timeSplit=decade`,
  `/spotify/top/songs?${long}&nb=31`,
  `/spotify/top/songs?${long}`,
  "/spotify/gethistory?number=21&offset=0",
  // Not open to guests, although the token is valid
  "/imports",
  "/spotify/playlists",
  `/spotify/collaborative/top/songs?${long}&mode=average&otherIds=1`,
].map(guest);
// Without any token
paths.push("/me", "/accounts", "/artist/artist1", "/me?token=wrong", "/spotify/songs_per?token=wrong");

/** Hides MongoDB's own ids and removes its version numbers. */
function clean(value: any): any {
  if (Array.isArray(value)) {
    return value.map(clean);
  }
  if (value === null || typeof value !== "object") {
    return value;
  }
  const isObjectId = (v: any) => typeof v === "string" && /^[0-9a-f]{24}$/.test(v);
  return Object.fromEntries(
    Object.entries(value)
      .filter(([key]) => key !== "__v")
      .map(([key, v]) => [key, isObjectId(v) ? "<object id>" : clean(v)]),
  );
}

async function main() {
  const connection = await mongoConnect(process.env.MONGO_ENDPOINT!);
  if (connection.connection.db!.databaseName !== "golden") {
    throw new Error("MONGO_ENDPOINT must name the `golden` database, which is wiped");
  }
  await connection.connection.dropDatabase();
  await store(createDataset());
  await GlobalPreferencesModel.create({});
  await PrivateDataModel.create({ jwtPrivateKey: "test" });

  const server = app.listen(0);
  await new Promise((resolve) => server.once("listening", resolve));
  const { port } = server.address() as { port: number };
  const answers = [];
  for (const path of paths) {
    const response = await fetch(`http://127.0.0.1:${port}${path}`);
    const text = await response.text();
    answers.push({
      path,
      status: response.status,
      type: response.headers.get("content-type"),
      body: text === "" ? null : clean(JSON.parse(text)),
    });
  }
  writeFileSync("rest.json", JSON.stringify(answers));
  server.close();
  await disconnect();
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
