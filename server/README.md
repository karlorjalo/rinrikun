# rinrikun server

The program `rinrikun` in Rust: the server of the app (the API, and the address of the page), the
weekly rebuild of the catalog, and the offline test of the recommendations.

## Build

```sh
cargo build --release
```

The program is `target/release/rinrikun.exe`. The PC of the server has no Rust: build on a
different computer, and copy the program and `DirectML.dll` (also in `target/release`) to
`server\target\release\` on the PC (the scripts look for the program there). The build of the
program downloads ONNX Runtime one time (the crate `ort` 2.0.0-rc.13: the newer versions need Rust
1.92) and links it into the program. That build of ONNX Runtime has the DirectML provider; it needs
`DirectML.dll` next to the program at run time.

## The code

`src/` is in layers. A file uses its own layer and the layers below it in this table:

| Folder | What it has |
|---|---|
| `commands/`, `controllers/` | The commands of the program (`serve`, `build`, `evaluate`, `timing`), and the HTTP handlers of the server with the router. |
| `app/` | What the handlers share while the server runs: the state, the kept answers, the load and the watch of the database. |
| `views/` | The JSON shapes of the answers of the API. |
| `models/`, `services/` | The model (the engine with its formulas, the lists, the changes of the data, the database), and the requests to AniList. |
| `support/` | Small tools without knowledge of the app. |

One request of the API goes through three files. For `GET /api/ratings`: the router in
`controllers/mod.rs` has the address, `views/lists.rs` makes the JSON, and `models/engine/` has
the data and the match. The model knows no JSON answer and no HTTP. The tests of `src/layers.rs`
check the layers, and they check that no file of the serving code (`models`, `views`,
`controllers`, `app`) has more than 300 lines.

## The server

```sh
rinrikun serve <database> [--listen 127.0.0.1:8775]... [--root <project folder>] [--web <page server>] [--read-only]
```

The server answers the API (`/api/...`, `src/controllers/` and `src/views/`) and passes each other GET
request on to the page server (`web/`, `node web/build`), thus the browser sees one address. The
address of the page server is `--web`, or the environment variable `RINRIKUN_WEB`, or
`http://127.0.0.1:8780`. An address below `/next` (the address of the page while it was new) gets
a permanent redirect to the same address without `/next`. `--listen` can be given more than one
time. The project folder has `anilist_cache/`; by default it is the folder of the database.

The server changes the data of the user (`src/models/changes.rs`):

- `POST /api/weights` and `DELETE /api/weights`: the tier of a show and of its counterparts.
- `POST /api/watched`: a show marked as watched by hand.
- `POST /api/dismissed`: a show removed from the recommendations.
- `POST /api/interest`: an answer of the Discover deck or of a page. The database keeps the match
  that the deck showed for the card.
- A list of recommendations without a seed goes into the log of the lists.

One change runs at a time, and no request reads the data during a change. Let only one server
change a database. With `--read-only` the server only reads: a change gets the answer 405, and a
list does not go into the log (for a test on a copy of the database).

More:

- When a different program (the build) changes the database, the server loads the data again (in
  about 1 second). Its own changes do not start a load.
- The pictures of the Discover deck (`/api/frames`): the server asks AniList for a show without a
  good file, and it keeps the answer in `anilist_cache/frames`. A file with frames is good for 30
  days; a file without frames, or of a show that is not finished, for 7 days.
- The poster of a library show without an AniList entry (`/api/poster/{id}`): the server passes it
  on from Jellyfin, as a small picture.
- The server keeps its results in memory until the data changes: the engine keeps the match and
  the tier guess, and `src/app/answers.rs` keeps the lists without a seed and the answers for
  the map and the titles (with gzip bytes and an ETag). The engine also keeps the text
  similarity of each show to each liked show (`src/models/simcache.rs`, about
  85 KB for each liked show): the vectors change only with a new load of the data. After a change
  of the user, the match takes about 50 ms (the first match after the start: about 330 ms).

## The weekly rebuild

```sh
rinrikun build [--root <project folder>] [--db <file>] [--refresh-anilist] [--pool-only]
```

The steps (`src/commands/build/`):

1. The shows of the Jellyfin library (`secrets.json` in the project folder, or `JELLYFIN_API_KEY`
   and `JELLYFIN_USER_ID`).
2. The 5000 most popular anime of AniList, the anime of the id map of Fribb/anime-lists, and the
   anime that the catalog points to. The answers stay in `anilist_cache/` and `idmap_cache/`.
3. The connection of the AniList rows to the library rows: the id map, then the titles (the ratio
   of `difflib.SequenceMatcher`, with the same algorithm).
4. The rows in the database. The tiers and the other data of the user stay.
5. The embeddings of the rows whose text changed: EmbeddingGemma 2 (ONNX) with the model files
   from the cache of Hugging Face (or a download to `model_cache/`). The model runs on the GPU
   with DirectML: about 0.04 seconds for each text on an RTX 3070 (the CPU: about 0.16 seconds).
   Without a usable GPU the build uses the CPU and tells it in the log; `RINRIKUN_EMBED=cpu`
   selects the CPU. The GPU vectors had the cosine 1.000000 to the stored vectors.
6. The map: t-SNE with the steps of sklearn, the grid of the close view, and the named areas.

`--root` is the project folder (default: the folder of now); `--db` is the database (default:
`anime_vec.db` in the project folder). `scripts\weekly_rebuild.ps1` runs the command.

The signature of the map (`layout_signature` in the table `meta`) is a hash of the ids of the rows
and of the stored embedding bytes: a build without a change of the embeddings keeps the map.

`rinrikun build-check <database> [--embed N] [--tsne]` reads a database and shows the rows whose
text hash differs, the signature of the map, and with the options the cosine of N new embeddings to
the stored embeddings and the quality of the stored map and of a new map (the part of the 10 nearest
neighbours of each show that are also its neighbours on the map).

## The offline test

```sh
rinrikun evaluate [--db anime_vec.db] [--tiers] [--recent N] [--benchmark label]
```

The hidden franchise test (`src/commands/evaluate.rs`): hide a franchise that you rated (the engine forgets
that you own and rated its shows), compute the list of new franchises, and find the place of the
hidden franchise in it. It measures if a rated S or A franchise comes back in the list. It cannot
measure interest in a show from outside the library: the answers of the Discover deck measure that
(the Profile tab). Use the two measures together for a change of a formula.

- Without an option: the S and A franchises, for the six formulas of the list.
- `--tiers`: also the mean percentile of a hidden franchise for each tier.
- `--recent N`: also hide the N S and A franchises that you added last, all at the same time.
- `--benchmark label`: the place of each show for the four formulas, the first 40 of each list,
  the data and the times, in `scratch/bench-<label>.json` next to the database. Run it before and
  after a change, and compare the two files.

The test reads only. On the real data it takes about 2 minutes.

## The time of each stage

```sh
rinrikun timing <database>
```

The time of each stage of the engine on the real data (`src/commands/timing.rs`): the load, the match, the
tier guess, the candidates, the content score, the tier model, a list, a list with more variety,
the steps of a list, and the JSON of the map and of the titles. Each value is the best of 3 runs.
The command reads only. Run it before and after a change that must make the server faster.

## History

The first version of the app was in Python. Before the switch, the Rust code gave the same results
as the Python version on copies of the real data: each answer of the API (a match differs at most by
one step of the rounding), each change of the data, the tables of the build, the embeddings (cosine
1.000000), and the output of the offline test. The map of the Rust build is a different t-SNE
result of the same quality (34.7% of the 10 nearest neighbours kept; sklearn: 34.8%). The git
history has the Python code and the comparison scripts (`server/compare/`).

## Tests

`cargo test` runs the tests:

- The unit tests: the small number functions, the picture rules, the JSON format of the build, the
  title match, the id map, the grid and the t-SNE, and the summary of the offline test.
- The golden test (`src/golden/`): it makes a database with 100 invented shows
  (`src/commands/build/fixture.rs`), sends requests to the router in the same process, and
  compares the status, the cache headers and each byte of each answer with a file in
  `tests/golden/`. It covers each address of the API, the errors, the pages through a stand-in
  page server, and each change of the data with its effect. For a change that must change an
  answer, make the files again with `GOLDEN_WRITE=1 cargo test golden`, and read their diff.
- The rules of the structure (`src/layers.rs`).

For a change that must not change an answer, `scripts\perf\compare_servers.ps1` also compares two
builds of the program on a full database: it starts them with `--read-only`, and it compares
each GET answer of the API byte for byte.
