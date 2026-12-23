# Golden results

`expected.json` holds results of the **original TypeScript queries** on `dataset.json`, a small
invented listening history. `tests/golden.rs` imports the same data from a MongoDB backup into PostgreSQL and
checks that the Rust queries return the same numbers.

To regenerate both files, with a MongoDB to use at `MONGO_ENDPOINT` (its `golden` database is wiped):

```sh
# In an empty folder, with the repository at $REPO
cp -r $REPO/old/apps/server/src src && cp $REPO/app/tests/golden/generate.ts .
npm init -y && npm install mongoose@9.7.1 zod@4.4.3 tsx
MONGO_ENDPOINT=mongodb://localhost:27017/golden npx tsx generate.ts
```

## REST answers

`rest.json` holds the HTTP answers of the **original server** for the same data, asked with the public
token of the first user. `tests/rest.rs` compares the Rust routes with them. MongoDB ids are replaced
by `<object id>`, because they become other ids in PostgreSQL.

To regenerate it, after the steps above and in the same folder:

```sh
cp $REPO/old/apps/server/package.json server.json && cp $REPO/app/tests/golden/rest.ts .
npm install $(node -p "Object.entries(require('./server.json').dependencies).map(d => d.join('@')).join(' ')")
npm pkg set type=commonjs
MONGO_ENDPOINT=mongodb://localhost:27017/golden CLIENT_ENDPOINT=http://localhost:3000 \
  API_ENDPOINT=http://localhost:8080 SPOTIFY_PUBLIC=x SPOTIFY_SECRET=x npx tsx rest.ts
```
