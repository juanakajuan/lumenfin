use super::*;
use crate::{
    addon::{Meta, Video},
    profiles::{ProfileAvatarColor, ProfileId, build_account_export},
};

fn movie(id: &str) -> Meta {
    Meta {
        id: id.into(),
        kind: "movie".into(),
        name: format!("Movie {id}"),
        poster: Some(format!("https://img.example/{id}.jpg")),
        ..Default::default()
    }
}

fn series(video_ids: &[&str]) -> Meta {
    Meta {
        id: "tt_show".into(),
        kind: "series".into(),
        name: "Show".into(),
        videos: video_ids
            .iter()
            .zip(1..)
            .map(|(id, episode)| Video {
                id: (*id).into(),
                title: (*id).into(),
                season: 1,
                episode,
                released: Some(if episode == 3 {
                    "2999-01-01".into()
                } else {
                    "2000-01-01".into()
                }),
                description: None,
                thumbnail: None,
                rating: None,
                runtime: None,
                season_poster: None,
            })
            .collect(),
        ..Default::default()
    }
}

fn stars(value: u8) -> StarRating {
    StarRating::try_from(value).unwrap()
}

#[test]
fn ratings_can_be_set_changed_cleared_and_survive_reload_and_profile_switch() {
    let mut data = Data::default();
    assert_eq!(data.rating("movie", "tt1"), None);

    assert!(data.rate_title(movie("tt1"), stars(3), 1_000));
    assert!(data.rate_title(movie("tt2"), stars(5), 2_000));
    assert!(data.rate_title(movie("tt1"), stars(4), 3_000));
    assert_eq!(data.rating("movie", "tt1"), Some(stars(4)));
    let order: Vec<String> = data.rated_metas().into_iter().map(|(m, _)| m.id).collect();
    assert_eq!(order, ["tt1", "tt2"]);

    let second = data
        .create_profile("Guest", ProfileAvatarColor::Ocean, false)
        .unwrap()
        .id;
    assert!(data.switch_profile(&second).unwrap());
    assert_eq!(data.rating("movie", "tt1"), None);
    assert!(data.switch_profile(&ProfileId::main()).unwrap());

    let root = tempfile::tempdir().unwrap();
    data.write(root.path()).unwrap();
    let mut reloaded = Data::read(root.path()).unwrap();
    assert_eq!(reloaded.rating("movie", "tt1"), Some(stars(4)));
    assert_eq!(reloaded.rating("movie", "tt2"), Some(stars(5)));

    assert!(reloaded.clear_rating("movie", "tt1", 4_000));
    assert!(!reloaded.clear_rating("movie", "tt1", 4_000));
    assert_eq!(reloaded.rating("movie", "tt1"), None);
    assert_eq!(reloaded.rated_count(), 1);
    assert_eq!(reloaded.rated_metas().len(), 1);

    assert!(reloaded.rate_title(movie("tt1"), stars(2), 1_000));
    assert_eq!(reloaded.rating("movie", "tt1"), Some(stars(2)));
    assert_eq!(reloaded.ratings["movie:tt1"].rated_at_ms, 4_001);
}

#[test]
fn local_and_unidentified_titles_cannot_be_rated() {
    let mut data = Data::default();
    let local = Meta {
        local: Some("/videos/home.mkv".into()),
        ..movie("file:///videos/home.mkv")
    };
    assert!(!data.rate_title(local, stars(5), 1_000));
    assert!(!data.rate_title(movie(""), stars(5), 1_000));
    assert!(data.rated_metas().is_empty());
}

#[test]
fn a_profile_with_only_a_rating_is_not_empty() {
    let mut data = Data::default();
    assert!(data.active.is_empty());
    data.rate_title(movie("tt1"), stars(2), 1_000);
    assert!(!data.active.is_empty());
}

#[test]
fn profile_json_without_ratings_loads_and_out_of_range_stars_are_rejected() {
    let legacy: ProfilePayload = serde_json::from_str("{}").unwrap();
    assert!(legacy.ratings.is_empty());

    let with_stars = |value: u8| {
        serde_json::from_str::<ProfilePayload>(&format!(
            r#"{{"ratings":{{"movie:tt1":{{"kind":"movie","meta_id":"tt1","stars":{value}}}}}}}"#
        ))
    };
    assert!(with_stars(1).is_ok());
    assert!(with_stars(5).is_ok());
    assert!(with_stars(0).is_err());
    assert!(with_stars(6).is_err());
}

#[test]
fn a_rating_keeps_the_title_details_after_list_removal_until_cleared() {
    let mut data = Data::default();
    data.add_to_list(LIST_FAVORITES, movie("tt1"), 1_000);
    data.rate_title(movie("tt1"), stars(5), 2_000);

    data.remove_from_list(LIST_FAVORITES, "movie", "tt1", 3_000);
    assert_eq!(data.rated_metas()[0].0.name, "Movie tt1");

    data.clear_rating("movie", "tt1", 4_000);
    assert!(data.saved_meta("movie", "tt1").is_none());
}

#[test]
fn account_export_includes_ratings() {
    let mut data = Data::default();
    data.rate_title(movie("tt1"), stars(5), 1_000);
    let export = build_account_export(&data, None, 2_000);
    assert_eq!(
        export.profiles[0].ratings["movie:tt1"].stars,
        Some(stars(5))
    );
}

#[test]
fn a_title_is_finished_only_by_its_movie_or_last_listed_episode() {
    assert!(movie("tt1").is_finished_by("tt1"));

    let show = series(&["e1", "e2"]);
    assert!(show.is_finished_by("e2"));
    assert!(!show.is_finished_by("e1"));
    assert!(!show.is_finished_by("unknown"));
    assert!(!series(&[]).is_finished_by("tt_show"));

    let with_future_episode = series(&["e1", "e2", "e3"]);
    assert!(!with_future_episode.is_finished_by("e2"));

    let local = Meta {
        local: Some("/videos/home.mkv".into()),
        ..movie("tt1")
    };
    assert!(!local.is_finished_by("tt1"));
}
