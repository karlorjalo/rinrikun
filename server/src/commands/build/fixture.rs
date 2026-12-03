//! A small database with invented shows, for the tests of the server (see src/golden/).
//!
//! The rows go through the writer of the build, thus the database has the tables and the columns
//! of a real build. The data has each case that the formulas of the engine use:
//!
//!   - 90 anime of the catalog (`al:101` to `al:190`) in 6 groups with their own genres and tags
//!   - 10 library shows (`jf:a01` to `jf:a10`): 6 with one AniList entry, 1 with two, 3 with none
//!   - franchises with 2 and 3 shows, and crowd links between the anime
//!   - 24 rated shows of the user with each tier, and 5 shows of the user without a tier. The
//!     tiers go with the groups (S and A for action and fantasy, C and D for science fiction),
//!     thus the tier model has something to learn
//!   - removed shows, answers of the Discover deck of each kind, and rows of the list log
//!   - a map layout with named areas
//!
//! Each number comes from the position of the show, thus each run makes the same database. No
//! show, title or number is from a real person or a real catalog.

use std::path::Path;

use anyhow::Result;
use serde_json::Value;

use super::layout::{Layout, Region};
use super::pyjson::Ordered;
use super::ShowRow;
use super::writer::Writer;
use crate::models::store::Store;

/// The number of anime of the catalog, and the number of values of an embedding
const CATALOG: usize = 90;
const DIM: usize = 12;

/// The genres and the tags of each group
const GROUPS: [([&str; 2], [&str; 4]); 6] = [
    (["Action", "Adventure"], ["Shounen", "Super Power", "Swordplay", "Tournament"]),
    (["Romance", "Drama"], ["School", "Love Triangle", "Coming of Age", "Female Protagonist"]),
    (["Comedy", "Slice of Life"], ["School", "Iyashikei", "Episodic", "Food"]),
    (["Sci-Fi", "Mecha"], ["Space", "Military", "Robots", "Dystopian"]),
    (["Mystery", "Psychological"], ["Detective", "Crime", "Time Manipulation", "Urban"]),
    (["Fantasy", "Adventure"], ["Isekai", "Magic", "Dragons", "Swordplay"]),
];
const FIRST_WORDS: [&str; 10] = ["Silver", "Crimson", "Quiet", "Distant", "Paper", "Hollow", "Golden", "Winter", "Electric", "Wandering"];
const SECOND_WORDS: [&str; 9] = ["Harbor", "Garden", "Signal", "Orchard", "Lantern", "Archive", "Meadow", "Compass", "Station"];
const FORMATS: [&str; 8] = ["tv", "tv", "movie", "tv", "ova", "ona", "special", "tv_short"];
const EPISODES: [i64; 10] = [12, 24, 1, 13, 2, 26, 1, 6, 50, 100];
const STUDIOS: [&str; 4] = ["Studio North", "Studio East", "Studio South", "Studio West"];

/// The library shows: (id, the positions of their anime in the catalog)
const LIBRARY: [(&str, &[usize]); 10] = [
    ("jf:a01", &[2]),
    ("jf:a02", &[9]),
    ("jf:a03", &[16]),
    ("jf:a04", &[21]),
    ("jf:a05", &[34]),
    ("jf:a06", &[45]),
    ("jf:a07", &[40, 41]),
    ("jf:a08", &[]),
    ("jf:a09", &[]),
    ("jf:a10", &[]),
];
/// The anime that the user marked as watched by hand (positions in the catalog)
const WATCHED: [usize; 19] = [0, 1, 4, 6, 11, 13, 14, 18, 20, 27, 30, 35, 42, 49, 50, 54, 56, 57, 58];
/// The tiers, in the order of the table: (id, tier). `al:104` is not a show of the user, and
/// `al:9999` is not in the catalog.
const TIERS: [(&str, &str); 26] = [
    ("jf:a01", "B"), ("jf:a02", "D"), ("jf:a03", "C"), ("jf:a04", "C"), ("jf:a05", "B"), ("jf:a07", "A"), ("jf:a08", "B"),
    ("jf:a10", "D"), ("al:101", "S"), ("al:107", "S"), ("al:119", "A"), ("al:131", "A"), ("al:143", "S"), ("al:102", "A"),
    ("al:114", "B"), ("al:150", "B"), ("al:115", "B"), ("al:121", "B"), ("al:157", "C"), ("al:128", "D"), ("al:158", "D"),
    ("al:105", "C"), ("al:112", "A"), ("al:136", "S"), ("al:104", "B"), ("al:9999", "C"),
];
/// The removed shows. `al:151` is a show of the user, and `al:8888` is not in the catalog.
const REMOVED: [&str; 6] = ["al:106", "al:113", "al:126", "al:140", "al:151", "al:8888"];
/// The answers of the Discover deck: (id, the answer, the match that the deck showed, the source).
/// `al:155` is a show of the user now.
const ANSWERS: [(&str, i64, Option<f64>, &str); 9] = [
    ("al:108", 1, Some(91.5), "deck"),
    ("al:116", 1, Some(77.0), "deck"),
    ("al:124", 1, None, "page"),
    ("al:129", 1, Some(64.2), "page"),
    ("al:111", 0, Some(35.0), "deck"),
    ("al:120", 0, Some(88.1), "deck"),
    ("al:133", 0, Some(12.5), "deck"),
    ("al:138", 0, Some(50.0), "page"),
    ("al:155", 1, Some(70.0), "deck"),
];
/// The lists of the log: (day, formula, the shows with their places). `al:7777` is not in the catalog.
const LISTS: [(&str, &str, &[(&str, usize)]); 4] = [
    ("2026-01-05", "all", &[("al:105", 0), ("al:113", 1), ("al:144", 2), ("al:132", 3)]),
    ("2026-01-06", "all", &[("al:144", 0), ("al:105", 4)]),
    ("2026-02-10", "usual, no links", &[("al:159", 0), ("al:120", 1), ("al:153", 2), ("al:7777", 3)]),
    ("2025-12-20", "all, no links", &[("al:151", 2)]),
];

/// The weight of a tier, as the server gives it
fn weight(tier: &str) -> f64 {
    match tier {
        "S" => 2.0,
        "A" => 1.5,
        "C" => 0.3,
        "D" => 0.0,
        _ => 1.0,
    }
}

/// Invented numbers from 0 to 1: the same series for the same start
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        // The 24 highest bits: a float32 holds them without a rounding
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// The embedding of a show: the center of its group, and its own part
fn vector(group: usize, show: usize) -> Vec<f32> {
    let mut center = Numbers(group as u64 + 1);
    let mut own = Numbers(1000 + show as u64);
    (0..DIM).map(|_| (center.next() * 2.0 - 1.0) + 0.7 * (own.next() * 2.0 - 1.0)).collect()
}

fn anilist_id(n: usize) -> i64 {
    101 + n as i64
}

fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// The anime at position `n` of the catalog
fn anime(n: usize) -> ShowRow {
    let id = anilist_id(n);
    let (genres, tags) = GROUPS[n % 6];
    let (first, second) = (FIRST_WORDS[n % 10], SECOND_WORDS[n / 10]);
    let mut row_genres = names(&genres);
    if n % 4 == 0 {
        row_genres.push("Drama".into());
    }
    let mut row_tags = Vec::new();
    let mut ranks = Vec::new();
    for (k, tag) in tags.iter().enumerate() {
        if (n + k) % 3 != 0 {
            row_tags.push(tag.to_string());
            // A rank of 0 is a missing rank
            ranks.push(if n % 11 == 0 && k == 1 { 0 } else { 40 + ((n * 13 + k * 17) % 60) as i64 });
        }
    }
    if n % 5 == 0 {
        row_tags.push("Ensemble Cast".into());
        ranks.push(55);
    }
    // The franchises: two shows from each tenth position, and three shows from position 20
    let mut relations: Vec<i64> = match n % 10 {
        0 if n < 50 => vec![anilist_id(n + 1)],
        1 if n < 50 => vec![anilist_id(n - 1)],
        _ => Vec::new(),
    };
    match n {
        20 | 21 => relations.push(anilist_id(22)),
        22 => relations = vec![anilist_id(20), anilist_id(21)],
        // An anime that the catalog does not have
        40 => relations.push(999),
        _ => {}
    }
    let mut recommendations = vec![(anilist_id((n + 6) % CATALOG), 8 + (n % 5) as i64), (anilist_id((n * 7 + 3) % CATALOG), 2 + (n % 3) as i64)];
    if n % 9 == 0 {
        // A rating of 0 gives no link
        recommendations.push((anilist_id((n + 1) % CATALOG), 0));
    }
    let status = match n {
        17 | 33 | 51 | 72 => "NOT_YET_RELEASED",
        _ if n % 12 == 5 => "RELEASING",
        _ => "FINISHED",
    };
    ShowRow {
        id: format!("al:{id}"),
        source: "anilist".into(),
        title: format!("{first} {second}"),
        title_native: format!("ものがたり{id}"),
        title_english: Some(if n % 3 == 0 { String::new() } else { format!("The {first} {second}") }),
        year: (n != 13).then(|| Value::from(1986 + (n * 7) % 39)),
        format: Some(if n == 29 || n == 47 { "music" } else { FORMATS[n % 8] }.to_string()),
        genres: row_genres,
        tags: row_tags,
        tag_ranks: ranks,
        studios: names(&[STUDIOS[n % 4]]),
        overview: format!("An invented show about a {} {}.", first.to_lowercase(), second.to_lowercase()),
        score: (n != 7).then(|| Value::from(5.5 + ((n * 37) % 40) as f64 / 10.0)),
        owned: 0,
        anilist_id: Some(id),
        poster: (n != 19).then(|| format!("https://img.example/cover/{id}.jpg")),
        relations,
        recommendations,
        status: Some(status.into()),
        episodes: (n != 23).then(|| Value::from(EPISODES[n % 10])),
        popularity_place: match n {
            8 | 44 | 83 => None,
            26 | 38 | 56 | 77 => Some(6000 + n as i64),
            _ => Some(n as i64 + 1),
        },
        ..ShowRow::default()
    }
}

/// The library show at position `k` of LIBRARY
fn library_show(k: usize, catalog: &[ShowRow], library_server: &str) -> ShowRow {
    let (id, anime) = LIBRARY[k];
    let item = &id[3..];
    // A show with an AniList entry has the English title of its first entry
    let name = match anime.first() {
        Some(&n) => format!("The {} {}", FIRST_WORDS[n % 10], SECOND_WORDS[n / 10]),
        None => format!("Home Video {}", k + 1),
    };
    let mut provider = vec![("tmdb".to_string(), Value::from(format!("5500{k}")))];
    if let Some(&n) = anime.first() {
        provider.push(("anilist".to_string(), Value::from(catalog[n].anilist_id.unwrap_or(0).to_string())));
    }
    ShowRow {
        id: id.into(),
        source: "library".into(),
        title: name.clone(),
        title_native: name,
        year: Some(Value::from(2001 + 2 * k)),
        format: Some(if k == 2 { "movie" } else { "series" }.to_string()),
        genres: names(&["Animation", GROUPS[k % 6].0[0]]),
        studios: names(&[STUDIOS[k % 4]]),
        overview: "A show of the invented library.".into(),
        score: Some(Value::from(6.5 + k as f64 * 0.25)),
        owned: 1,
        tmdbid: Some(format!("5500{k}")),
        // The last show has no poster
        poster: (k != 9).then(|| format!("{library_server}/Items/{item}/Images/Primary")),
        provider_ids: Some(Ordered(provider)),
        seasons: (1..=1 + k as i64 % 3).collect(),
        added_at: Some(format!("2025-03-{:02}T10:00:00.0000000Z", k + 1)),
        ..ShowRow::default()
    }
}

/// Make the database at `path`. The file must not be there. `library_server` is the address of
/// the server that has the posters of the library shows.
pub(crate) fn write(path: &Path, library_server: &str) -> Result<()> {
    let mut catalog: Vec<ShowRow> = (0..CATALOG).map(anime).collect();
    let library: Vec<ShowRow> = (0..LIBRARY.len()).map(|k| library_show(k, &catalog, library_server)).collect();
    // The build connects an anime of a library show to it
    for (id, anime) in LIBRARY {
        for &n in anime {
            catalog[n].owned = 1;
            catalog[n].library_id = Some(id.to_string());
        }
    }
    let mut writer = Writer::open(path)?;
    let all: Vec<&ShowRow> = library.iter().chain(catalog.iter()).collect();
    writer.upsert_rows(&all)?;

    let vectors: Vec<Vec<f32>> = (0..LIBRARY.len()).map(|k| vector(k % 6, 500 + k)).chain((0..CATALOG).map(|n| vector(n % 6, n))).collect();
    let items: Vec<(&str, &[f32], String)> = all.iter().zip(&vectors).enumerate().map(|(k, (r, v))| (r.id.as_str(), v.as_slice(), format!("hash-{k}"))).collect();
    writer.save_embeddings(&items)?;

    // The map: each row that is not an anime of a library show has a position and a cell
    let cell = (0.11, 0.154);
    let mut places = Numbers(77);
    let rows = all
        .iter()
        .filter(|r| r.library_id.is_none())
        .enumerate()
        .map(|(k, r)| {
            let position = [0.05 + 0.9 * places.next(), 0.05 + 0.9 * places.next()];
            (r.id.clone(), position, [(k % 9) as f32 * cell.0 as f32, (k / 9) as f32 * cell.1 as f32])
        })
        .collect();
    let area = |x: f64, y: f64, label: &str, count: usize, level: usize| Region { x, y, gx: x - 0.03, gy: y + 0.008, label: label.into(), count, level };
    let regions = vec![area(0.25, 0.3, "Action", 14, 0), area(0.7, 0.62, "Romance & Drama", 11, 0), area(0.41, 0.85, "Space", 6, 1)];
    writer.save_layout(&Layout { signature: Some("invented-layout".into()), rows, cell, regions })?;
    drop(writer);

    // The data of the user, with the functions of the server
    let mut store = Store::open_write(path)?;
    for n in WATCHED {
        store.set_manual_watched(&catalog[n].id, true)?;
    }
    for (id, tier) in TIERS {
        store.set_weight(id, tier, weight(tier))?;
    }
    for id in REMOVED {
        store.set_dismissed(id, true)?;
    }
    for (id, value, matched, source) in ANSWERS {
        store.set_interest(id, Some(value), matched, source)?;
    }
    for (day, formula, shows) in LISTS {
        let items: Vec<(String, usize)> = shows.iter().map(|&(id, place)| (id.to_string(), place)).collect();
        store.log_recommendations(&items, formula, day)?;
    }
    Ok(())
}
