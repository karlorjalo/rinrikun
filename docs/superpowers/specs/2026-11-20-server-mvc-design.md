# The server as model, view and controller: design

Date: 2026-11-20. Branch: `rewrite` (the work started on a branch `server-mvc` on top of it).

## Intent

The Rust server (`server/src`) is hard to read. Fifteen files are side by side, and some are very
long: `engine.rs` has 1 020 lines, `server.rs` 625, `lists.rs` 595. The owner wants a proper
model, view and controller structure: short files, and one clear place for each kind of code.

The change is for the reader of the code. A user of the app must see no difference.

## Goals

1. Each kind of code has one place: the data and the formulas (model), the JSON shapes of the
   answers (view), the HTTP handlers (controller).
2. The model does not know JSON answers or HTTP. Today the engine makes the JSON
   (`impl Engine { fn api_... }` in `api.rs`), holds the gzip and ETag answers, and imports
   `api.rs`. `engine.rs` and `api.rs` use each other.
3. No file of the serving code (the folders `models`, `views`, `controllers`, `app`) has more
   than about 300 lines. Tests in a file count.
4. A reader can follow one request in three steps: the handler in `controllers/`, the shape in
   `views/`, the data in `models/`.

## Non-goals

- No change of an answer, a formula, a route, a status code, a header, a log line, or a command
  line option.
- No typed structs for the JSON answers (approach C below).
- No change of the algorithms of the weekly build (`tsne.rs`, `layout.rs`, `pool.rs`,
  `matching.rs`, `idmap.rs`, `embed.rs`, `jellyfin.rs`, `pyjson.rs`). They move as whole files.
- No change of the page (`web/`), but one comment there names a server file and gets its new name.
- No new feature and no speed work.

## Anti-goals

- Folders that only have the names of MVC, with the same long files and the same mixed code.
- A structure where one request needs more than three files to follow.
- Many folders with one small file each.
- New names for things that keep their job. A function keeps its name where it can, so that the
  git history and the plan document of 2026-11-19 stay useful.

## Constraints

- Each answer of the API stays equal byte for byte, and the output of `rinrikun evaluate` stays
  equal line for line. See "How we know that nothing changed".
- The speed stays: the measurements of `scripts/perf/api_times.ps1` on the dev copy stay in the
  range of now (a list from the cache about 3 ms, a request 1 s after a change about 1 ms, the
  map answer about 2 ms).
- Rust 1.91. No new crate, with one exception: a dev-dependency for a temporary folder in the
  tests is allowed if the standard library is not enough.
- The repository is public: no address of a computer, no login name and no user folder in a
  file or in a commit message.
- Comments, doc comments and README text in Simple English. One commit for one logical step,
  each with green tests. No push without a request of the owner.
- No run of a formatter over the code (`cargo fmt`): the code has its own style with long
  lines, and a format run would change each file.

## Approaches

- **A. Folders only.** Move the files into `models/`, `views/`, `controllers/` and split only
  `server.rs`. Small and safe, but `engine.rs` and `lists.rs` stay long, and the engine still
  makes the JSON and knows HTTP. It gives the names of MVC without the separation.
- **B. Real separation with short files.** The structure below. The owner picked this one on
  2026-11-20: it is the only one that meets the reason of the change (short files, clear places)
  and the request (proper MVC). Its cost is a large move of code, with the risk of a mistake in
  the move. The checks below are there for that risk.
- **C. B with typed views.** Typed structs for each answer in place of the hand-built JSON. Not
  now: the answers copy dynamic columns of the database, the order of the keys must stay, and it
  is a new writing of each answer with little gain for the reader.

## The structure

```
server/src/
  main.rs                 the commands of the program
  commands/               one entry for each command
    serve.rs              `rinrikun serve`: the options, the start of the server
    build/                `rinrikun build` and `build-check` (the steps as now)
      mod.rs  run.rs  check.rs  writer.rs
      jellyfin.rs  pool.rs  idmap.rs  matching.rs  pyjson.rs  embed.rs  layout.rs  tsne.rs
    evaluate.rs           `rinrikun evaluate`
    timing.rs             `rinrikun timing`
  models/                 the data and the formulas
    engine/
      mod.rs              the Engine struct, the small read functions, the kept model results
      load.rs             Engine::load and the read of the map layout
      tags.rs             the tag matrix
      taste.rs            the taste model
      franchises.rs       the franchises, the links, the entry rows, the kind codes
      tier.rs             the tier model, the tier guess
      content.rs          the content score
      matching.rs         the match in percent, the similar shows
    lists/
      mod.rs              the small shared functions
      random.rs           the random generator of the Discover deck
      hybrid.rs           the link score, the kind score, the hybrid score
      recommend.rs        the candidates, the list, the list with variety
      steps.rs            the steps of a list
      discover.rs         the Discover deck
      interest.rs         the numbers of the answers
      review.rs           the review order
    changes.rs            the changes of the data of the user
    store/
      mod.rs  read.rs  write.rs      the database (`store.rs` in two parts)
    math.rs  simcache.rs
  views/                  the JSON shapes of the answers
    show.rs               one show: the full row, the card of a list, the match
    lists.rs              ratings, watched, removed, watch list, review queue, similar, recommend, steps, discover
    profile.rs            profile, numbers of the answers, log of the lists, weights
    map.rs                the fixed part of the map, the part of the user, the match of the points, the titles
    changes.rs            the answers of the changes
  controllers/            the HTTP handlers
    mod.rs                the router: each address and its handler
    shows.rs  lists.rs  map.rs  changes.rs  pictures.rs  pages.rs
    params.rs             the checks of the parameters
    error.rs              the error answers
  app/                    what the handlers share while the server runs
    state.rs              App, `compute` (read the engine), `change` (change the data)
    answers.rs            the kept answers (see below)
    prepared.rs           an answer with its gzip bytes and its ETag
    reload.rs             the watch of the database, the load of a new engine
    warm.rs               the background work after a change
  services/               other servers
    anilist.rs  frames.rs
  support/
    memo.rs               Memo, MemoMap, Resettable
```

`frames.rs` stays one file. It asks AniList and keeps the answers in files, and the JSON that it
makes is the format of those files.

### The rules of the layers

A file can use its own layer and the layers below it in this list:

1. `commands` and `controllers` (the top)
2. `app`
3. `views`
4. `models`, `services`
5. `support`

Thus `models` never imports `views`, `app` or `controllers`, `views` never imports `app` or
`controllers`, and `app` never imports `controllers`. Two layers on one line can use each other:
`commands/serve.rs` calls the router of `controllers`, and `services/frames.rs` uses `truthy` of
the store. A row of the database keeps its columns as JSON values, as today (`Row.data`): that
is data of the model. The model makes no shape of an answer.

One place of the code of today breaks these rules, and it changes its form:

- `change` (now in `server.rs`) gives an HTTP error (`ApiError`). It moves to `app/state.rs` and
  gives an error of the app: `ChangeError`, with `ReadOnly` (the server has `--read-only`) and
  `Failed(anyhow::Error)`. Its work gives a typed value `T`, not JSON:
  `change<T>(app, work) -> Result<T, ChangeError>`.
- `controllers/error.rs` makes the `ApiError` from a `ChangeError`, with the status codes and
  the texts of today: 405 for `ReadOnly`, 400 for a change that the model refused (`Refused`),
  else 500.
- `known_id` checks a parameter of a request and gives HTTP errors. It moves to
  `controllers/params.rs`.

### Views are functions, not methods of the engine

Each `api_x` method of `impl Engine` in `api.rs` becomes a function in `views/` that takes the
engine: `engine.api_ratings()` becomes `views::lists::ratings(&engine)`. The helpers move with
them (`public_row`, `result`, `card`, `with_match`, `listed`, `listed_cards`, `poster_of`,
`other_titles`, `round_to`, `UNUSED_FIELDS`, `CARD_LEFT_OUT`). The body of each function stays as
it is, with `self` replaced by the engine. `display_similarity` (now in `engine.rs`) is a shape
of an answer and moves to `views/show.rs`.

`RecommendOptions` moves to `models/lists/recommend.rs`: it is the input of the list. `ListKey`
and `StepsKey` are keys of kept answers and move to `app/answers.rs`.

Two methods of today do two jobs. `api_recommend` and `api_steps` look in the kept answers, and
`compute_recommend` and `compute_steps` make the JSON. The two that make the JSON become
`views::lists::recommend` and `views::lists::steps`. The look in the kept answers moves to
`app/answers.rs`. `rinrikun timing` measures the two view functions, as it measures
`compute_recommend` and `compute_steps` today.

### The model gives typed results for a change

Three functions of `changes.rs` use JSON today. They get typed values, and the views make the
JSON:

- `set_show_tier` gives `TierChange { id, tier, weight, ids }` (now a JSON value).
- `interest_counts` gives `InterestCounts { interested, not_interested }` (now a JSON value).
- `log_list` gets the items `&[(String, usize)]` (the id and the place of each show of a new
  franchise). The controller reads them from the answer, with the rule of today
  (`franchise_owned` is not true).

The JSON of the answers of the POST handlers (now `json!` in `server.rs`) moves to
`views/changes.rs`. The keys and their order stay.

### The kept answers move out of the engine

Today the engine keeps: the match and the tier guess (results of the model), the similarity
columns (model), and also three kinds of answers: the lists without a seed, the steps, the titles
(`/api/shows`), and the fixed part of the map (`/api/vector-map`).

After the change:

- The engine keeps only the results of the model: the match, the tier guess (`Resettable<Cache>`,
  cleared in `after_change`, as now) and the similarity columns.
- The engine has two numbers that it does not interpret:
  - `version()`: a number that is different after each change of the data of the user and for
    each loaded engine. One counter for the whole program gives the numbers.
  - `load_id()`: the number that the engine got at its load. It stays for the life of the engine.
- `app/answers.rs` keeps the answers:
  - by `version()`: the lists (`MemoMap<ListKey, Result<Value, String>>`), the steps
    (`MemoMap<StepsKey, Value>`), the titles (`Memo<Arc<Prepared>>`);
  - by `load_id()`: the fixed part of the map (`Memo<Arc<Prepared>>`).
  A handler asks for the answers of the engine that it reads. If the kept group is for a
  different number, the App puts a new, empty group in place. A handler holds the read lock of
  the engine while it uses its group, thus no answer of an old version can be given after a
  change. The rule of `Memo` stays: requests at the same time wait for one computation.
- `log_list` does not change the version: the log is not in a kept answer. A list from the kept
  answers still goes into the log (the handler calls `change` after it gets the list, as now).
- The warm-up after a change (`app/warm.rs`) computes the match, the tier guess and the last
  list, as now. The load of an engine (start and reload) computes the match, the tier guess and
  the fixed part of the map before the server uses the engine, as now. At a reload, the watcher
  makes the new engine and the fixed part of its map first. Then it puts the two in place
  together, while it holds the write lock: no request sees the new engine without its map.

### The serve command and the App

`server.rs` is divided:

- `commands/serve.rs`: `run` (the options, the first load, the App, the watcher, the listeners).
- `app/state.rs`: `App`, `Shared`, `compute`, `change`, `ChangeError`.
- `app/reload.rs`: `stamp`, `load`, `watch`. `app/warm.rs`: `warm_later`, `WARM_QUIET`.
- `controllers/error.rs`: `ApiError`, `Answer`, `not_found`, `invalid`, `wrong_method`, and the
  `ApiError` of a `ChangeError` (the texts of `read_only` and `change_error` of today).
- `controllers/params.rs`: `Params`, `flag`, `whole`, `choice`, `yes`, `known_id`.
- `controllers/mod.rs`: `router`, `fallback`, `old_address`, and the two small handlers that many
  routes share (`simple`, `prepared`).
- The handlers by topic:
  - `shows.rs`: the show, the profile, the ratings, the watched shows, the removed shows, the
    review queue, the watch list, the numbers of the answers, the log, the weights, the titles.
  - `lists.rs`: recommend, steps, similar, discover.
  - `map.rs`: the fixed part, the part of the user, the match of the points.
  - `changes.rs`: the five handlers that change data.
  - `pictures.rs`: the frames, the poster.
  - `pages.rs`: the pass-on to the page server (`forward`, `page`).

## How we know that nothing changed

1. **A golden test, written first.** Before any move, a test makes a small database with invented
   shows (the schema of the build, with invented embeddings, tags, tiers, answers and a layout)
   and sends requests to the router in the same process (`tower::ServiceExt::oneshot`: `tower`
   is a dependency already). It compares the status, the body and the cache headers of each
   answer with files in the repository. The files come from the code of before the change. The
   test covers each GET address of the API (Discover with a fixed seed), the two prepared answers
   with and without `If-None-Match`, and each change with its answer and its effect on the next
   answers. The data is large enough for each formula: 20 or more rated shows with all tiers,
   3 or more answers of each kind, removed shows, library shows with an AniList entry, a
   franchise with more than one show, rows of the list log, a layout with areas. The test is a
   module outside the four serving folders. It stays in the repository after the work. The
   invented shows have no data of a person.
2. **`cargo test`** passes after each commit. The tests move with their code.
3. **Two programs side by side.** A script (`scripts/perf/compare_servers.ps1`, in the
   repository) asks two servers for each GET address of the API and compares the bytes and the
   cache headers. The two servers are the program of before the change and the new program, both
   with `--read-only` on the same database at the same time: a read-only server writes nothing,
   also not the log of the lists. The script stops if one of the two servers runs without
   `--read-only`. `/api/discover` is not compared (its seed comes from the clock), and
   `/api/frames`, `/api/poster` and the pages are not compared (they need other servers).
   - After each commit that changes Rust code: on the invented database of the local clone
     (`.work/test.db`, 3 161 invented shows, not in git).
   - On the real data of the dev copy: after the kept answers moved, and at the end. The builder
     does this, with the access to the PC that the owner gives in the session, as for a deploy.
     At the end the output of `rinrikun evaluate` is compared too, and
     `scripts/perf/api_times.ps1` shows the speed.
4. **The size of the files:** a check lists each file of the four serving folders with more than
   300 lines. The list is empty at the end, or each entry has a reason in the pull request.
5. **The rules of the layers:** a check searches the `use crate::` lines of each folder for a
   layer above it. It finds nothing at the end.

## What the builder decides

- The exact line where a file is cut, and the order of the functions in a file.
- The visibility of each item (`pub(super)`, `pub(crate)`): the smallest that compiles.
- The names of the functions of the views, with this rule: the name of the `api_x` method
  without `api_`.
- Where each unit test goes: with the code that it tests.
- The form of the golden files and the invented shows.
- The order of the commits, with this rule: the golden test first, then steps that each keep
  the tests green.

## The calls of the writer (the owner can change them)

- The weekly build is a pipeline, not MVC. It moves under `commands/build/`, and only its
  `mod.rs` (470 lines) is divided. `tsne.rs` (488 lines) and `layout.rs` (487) each hold one
  algorithm and stay whole. `evaluate.rs` (380) stays whole too.
- `store.rs` (400 lines) is divided in reads and writes, because it is serving code.
- The work is on the branch `server-mvc`, on top of `rewrite`, for a second pull request. The
  first pull request stays as it is.
- The golden test with invented shows is new code that the owner did not ask for. It is the
  protection of this move, and of later changes. The script that compares two servers is new
  too, and it stays in the repository next to the other measurement tools.
- `change` gets a new form (a typed result and `ChangeError`), and `known_id` moves to the
  controllers. A review of this design found that the form of today breaks the rules of the
  layers.
- `README.md`, `server/README.md` and the comments that name a file get the new names. The plan
  document of 2026-11-19 is history and stays as it is.

## The result (2026-12-03)

The owner decided on 2026-12-03 that the work is a part of the branch `rewrite` and of the first
pull request. There is no second pull request, and the branch `server-mvc` is gone.

The code has the structure of this document, with two differences:

- `controllers/map.rs` does not exist. The three addresses of the map need no code of their own:
  each is one line of the router with its view or its kept answer, as the other simple addresses.
- `other_titles` stays a method of the engine (`models/engine/mod.rs`). It gives data (the other
  titles of a row), not a JSON shape, and the offline test (`commands/evaluate.rs`) uses it.

The checks 4 and 5 are tests now (`server/src/layers.rs`): they fail when a file of the serving
code has more than 300 lines, or when a file uses a layer above its own. The longest file of the
serving code has 248 lines.
