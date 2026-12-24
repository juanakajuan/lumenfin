use super::{
    LibrarySort, MAX_NAV_HISTORY, NavButtonAction, NavigationHistory, Page, Screen, SearchAction,
    WatchlistView, auto_prefetch_details_video, classify_search_input, resolve_nav_button_action,
    resolve_watchlist_view, submit_create_list_action,
};
use crate::{
    addon::{Meta, Video},
    store::Data,
};
use gpui::{NavigationDirection, point, px};

#[test]
fn submit_search_classifies_addon_manifests_magnets_urls_and_queries() {
    assert_eq!(classify_search_input("   "), SearchAction::Empty);
    assert_eq!(
        classify_search_input("stremio://v3-cinemeta.strem.io/manifest.json"),
        SearchAction::InstallAddon("stremio://v3-cinemeta.strem.io/manifest.json".into())
    );
    assert_eq!(
        classify_search_input("https://addon.example/config/manifest.json?key=1"),
        SearchAction::InstallAddon("https://addon.example/config/manifest.json?key=1".into())
    );
    assert_eq!(
        classify_search_input("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567"),
        SearchAction::PlayDirectUrl(
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into()
        )
    );
    assert_eq!(
        classify_search_input("https://cdn.example/video/movie.mp4"),
        SearchAction::PlayDirectUrl("https://cdn.example/video/movie.mp4".into())
    );
    assert_eq!(
        classify_search_input("Blade Runner 2049"),
        SearchAction::SearchQuery
    );
}

#[test]
fn navigation_history_roundtrips_back_and_forward_and_clears_forward_on_record() {
    let mut history = NavigationHistory::default();
    let mut current = Screen::new(Page::Board);

    assert!(history.go_back(current.clone()).is_none());
    assert!(history.go_forward(current.clone()).is_none());

    history.record(current);
    current = Screen::new(Page::Discover);

    history.record(current);
    current = Screen::new(Page::Search);
    current.query = "matrix".to_owned();

    history.record(current);
    current = Screen::new(Page::Details);

    current = history.go_back(current).unwrap();
    assert_eq!(current.page, Page::Search);
    assert_eq!(current.query, "matrix");

    current = history.go_back(current).unwrap();
    assert_eq!(current.page, Page::Discover);

    current = history.go_forward(current).unwrap();
    assert_eq!(current.page, Page::Search);
    assert_eq!(current.query, "matrix");

    current = history.go_forward(current).unwrap();
    assert_eq!(current.page, Page::Details);
    assert!(history.go_forward(current.clone()).is_none());

    current = history.go_back(current).unwrap();
    assert_eq!(current.page, Page::Search);

    history.record(current);
    current = Screen::new(Page::Library);
    assert!(history.go_forward(current.clone()).is_none());

    current = history.go_back(current).unwrap();
    assert_eq!(current.page, Page::Search);

    history.clear();
    assert!(history.go_back(current.clone()).is_none());
    assert!(history.go_forward(current).is_none());
}

#[test]
fn navigation_history_preserves_page_scroll_offset_per_screen() {
    let mut history = NavigationHistory::default();
    let mut current = Screen::new(Page::Discover);
    current.page_scroll.set_offset(point(px(0.), px(-420.)));

    history.record(current);
    current = Screen::new(Page::Details);
    assert_eq!(current.page_scroll.offset(), point(px(0.), px(0.)));
    current.page_scroll.set_offset(point(px(0.), px(-180.)));

    current = history.go_back(current).unwrap();
    assert_eq!(current.page, Page::Discover);
    assert_eq!(current.page_scroll.offset(), point(px(0.), px(-420.)));

    current = history.go_forward(current).unwrap();
    assert_eq!(current.page, Page::Details);
    assert_eq!(current.page_scroll.offset(), point(px(0.), px(-180.)));
    current.page_scroll.set_offset(point(px(0.), px(-900.)));

    current = history.go_back(current).unwrap();
    assert_eq!(current.page, Page::Discover);
    assert_eq!(current.page_scroll.offset(), point(px(0.), px(-420.)));
}

#[test]
fn navigation_history_enforces_max_depth() {
    let mut history = NavigationHistory::default();
    for i in 0..(MAX_NAV_HISTORY + 10) {
        let mut screen = Screen::new(Page::Search);
        screen.query = format!("q{i}");
        history.record(screen);
    }
    assert_eq!(history.back_screens().len(), MAX_NAV_HISTORY);
    assert_eq!(history.back_screens()[0].query, "q10");
    assert_eq!(
        history.back_screens().last().unwrap().query,
        format!("q{}", MAX_NAV_HISTORY + 9)
    );
}

#[test]
fn resolve_nav_button_action_handles_lock_player_modal_and_pages() {
    assert_eq!(
        resolve_nav_button_action(NavigationDirection::Back, true, false, false, false, false),
        NavButtonAction::Ignore
    );
    assert_eq!(
        resolve_nav_button_action(
            NavigationDirection::Forward,
            true,
            false,
            false,
            false,
            false
        ),
        NavButtonAction::Ignore
    );

    assert_eq!(
        resolve_nav_button_action(NavigationDirection::Back, false, false, true, false, false),
        NavButtonAction::CancelPendingEpisode
    );
    assert_eq!(
        resolve_nav_button_action(
            NavigationDirection::Forward,
            false,
            false,
            true,
            false,
            false
        ),
        NavButtonAction::Ignore
    );

    assert_eq!(
        resolve_nav_button_action(NavigationDirection::Back, false, false, false, true, false),
        NavButtonAction::StopPlayback
    );
    assert_eq!(
        resolve_nav_button_action(
            NavigationDirection::Forward,
            false,
            false,
            false,
            true,
            false
        ),
        NavButtonAction::Ignore
    );

    assert_eq!(
        resolve_nav_button_action(NavigationDirection::Back, false, true, false, true, false),
        NavButtonAction::GoBack
    );
    assert_eq!(
        resolve_nav_button_action(
            NavigationDirection::Forward,
            false,
            true,
            false,
            true,
            false
        ),
        NavButtonAction::GoForward
    );

    assert_eq!(
        resolve_nav_button_action(NavigationDirection::Back, false, false, false, false, true),
        NavButtonAction::CloseModal
    );
    assert_eq!(
        resolve_nav_button_action(
            NavigationDirection::Forward,
            false,
            false,
            false,
            false,
            true
        ),
        NavButtonAction::Ignore
    );

    assert_eq!(
        resolve_nav_button_action(NavigationDirection::Back, false, false, false, false, false),
        NavButtonAction::GoBack
    );
    assert_eq!(
        resolve_nav_button_action(
            NavigationDirection::Forward,
            false,
            false,
            false,
            false,
            false
        ),
        NavButtonAction::GoForward
    );
}

#[test]
fn auto_prefetch_details_video_targets_only_remote_movies() {
    use std::path::PathBuf;

    let remote_movie = Meta {
        id: "tt0133093".into(),
        kind: "movie".into(),
        name: "The Matrix".into(),
        ..Default::default()
    };
    assert_eq!(
        auto_prefetch_details_video(&remote_movie).as_deref(),
        Some("tt0133093")
    );

    let remote_movie_with_default_video = Meta {
        id: "tt0133093".into(),
        kind: "Movie".into(),
        name: "The Matrix".into(),
        default_video: Some("tt0133093:alt".into()),
        ..Default::default()
    };
    assert_eq!(
        auto_prefetch_details_video(&remote_movie_with_default_video).as_deref(),
        Some("tt0133093:alt")
    );

    let empty_series = Meta {
        id: "tt0944947".into(),
        kind: "series".into(),
        name: "Example Series".into(),
        ..Default::default()
    };
    assert_eq!(auto_prefetch_details_video(&empty_series), None);

    let populated_series = Meta {
        id: "tt0944947".into(),
        kind: "series".into(),
        name: "Example Series".into(),
        videos: vec![Video {
            id: "tt0944947:1:1".into(),
            season: 1,
            episode: 1,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(auto_prefetch_details_video(&populated_series), None);

    let movie_with_videos = Meta {
        id: "tt0133093".into(),
        kind: "movie".into(),
        name: "Anthology".into(),
        videos: vec![Video {
            id: "tt0133093:1:1".into(),
            season: 1,
            episode: 1,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(auto_prefetch_details_video(&movie_with_videos), None);

    let anime = Meta {
        id: "kitsu:1".into(),
        kind: "anime".into(),
        name: "Example Anime".into(),
        ..Default::default()
    };
    assert_eq!(auto_prefetch_details_video(&anime), None);

    let local_movie = Meta {
        id: "local:matrix".into(),
        kind: "movie".into(),
        name: "The Matrix".into(),
        local: Some(PathBuf::from("/movies/matrix.mkv")),
        ..Default::default()
    };
    assert_eq!(auto_prefetch_details_video(&local_movie), None);

    let empty_id_movie = Meta {
        id: String::new(),
        kind: "movie".into(),
        name: "Nameless".into(),
        ..Default::default()
    };
    assert_eq!(auto_prefetch_details_video(&empty_id_movie), None);
}

#[test]
fn watchlist_view_resolution_falls_back_on_missing_list_or_empty_local_files() {
    use std::path::PathBuf;

    let mut data = Data::default();
    assert_eq!(LibrarySort::default(), LibrarySort::LastAdded);
    let screen = Screen::new(Page::Library);
    assert_eq!(screen.watchlist_view, WatchlistView::WatchLater);
    assert_eq!(screen.library_sort, LibrarySort::LastAdded);
    assert_eq!(
        LibrarySort::available_for(&WatchlistView::WatchLater),
        &[
            LibrarySort::LastAdded,
            LibrarySort::Name,
            LibrarySort::NameReverse,
        ]
    );
    assert_eq!(
        LibrarySort::available_for(&WatchlistView::Following),
        &LibrarySort::ALL
    );
    assert_eq!(
        LibrarySort::available_for(&WatchlistView::Watched),
        &[
            LibrarySort::LastWatched,
            LibrarySort::Name,
            LibrarySort::NameReverse,
        ]
    );
    assert_eq!(
        LibrarySort::LastAdded.resolve_for(&WatchlistView::Watched),
        LibrarySort::LastWatched
    );
    assert_eq!(
        LibrarySort::Watched.resolve_for(&WatchlistView::Watched),
        LibrarySort::LastWatched
    );
    assert_eq!(
        LibrarySort::NotWatched.resolve_for(&WatchlistView::Watched),
        LibrarySort::LastWatched
    );
    assert_eq!(
        LibrarySort::Name.resolve_for(&WatchlistView::Watched),
        LibrarySort::Name
    );
    assert_eq!(
        LibrarySort::NameReverse.resolve_for(&WatchlistView::Watched),
        LibrarySort::NameReverse
    );
    assert_eq!(
        LibrarySort::Watched.resolve_for(&WatchlistView::WatchLater),
        LibrarySort::LastAdded
    );
    assert_eq!(
        LibrarySort::NotWatched.resolve_for(&WatchlistView::WatchLater),
        LibrarySort::LastAdded
    );
    assert_eq!(
        LibrarySort::LastWatched.resolve_for(&WatchlistView::WatchLater),
        LibrarySort::LastAdded
    );
    assert_eq!(
        LibrarySort::Watched.resolve_for(&WatchlistView::Favorites),
        LibrarySort::Watched
    );
    assert_eq!(
        resolve_watchlist_view(&data, &WatchlistView::Watched),
        WatchlistView::Watched
    );
    assert!(LibrarySort::Watched.is_watch_filter());
    assert!(LibrarySort::NotWatched.is_watch_filter());
    assert!(!LibrarySort::LastWatched.is_watch_filter());

    assert_eq!(
        resolve_watchlist_view(&data, &WatchlistView::LocalFiles),
        WatchlistView::WatchLater
    );
    assert_eq!(
        resolve_watchlist_view(&data, &WatchlistView::Custom("list_missing".into())),
        WatchlistView::WatchLater
    );

    let list = data.create_custom_list("Sci-Fi", 1_000).unwrap();
    assert_eq!(
        resolve_watchlist_view(&data, &WatchlistView::Custom(list.id.clone())),
        WatchlistView::Custom(list.id.clone())
    );

    data.delete_custom_list(&list.id, 2_000);
    assert_eq!(
        resolve_watchlist_view(&data, &WatchlistView::Custom(list.id)),
        WatchlistView::WatchLater
    );

    data.add_local_file(Meta {
        id: "file:///tmp/movie.mkv".into(),
        kind: "local".into(),
        name: "movie.mkv".into(),
        local: Some(PathBuf::from("/tmp/movie.mkv")),
        ..Default::default()
    });
    assert_eq!(
        resolve_watchlist_view(&data, &WatchlistView::LocalFiles),
        WatchlistView::LocalFiles
    );
}

#[test]
fn create_list_modal_action_validates_and_attaches_meta() {
    let mut data = Data::default();
    assert!(submit_create_list_action(&mut data, "   ", None, 1_000).is_err());
    assert!(submit_create_list_action(&mut data, "Watch Later", None, 1_000).is_err());

    let movie = Meta {
        id: "tt0133093".into(),
        kind: "movie".into(),
        name: "The Matrix".into(),
        ..Default::default()
    };
    let (list, attached) =
        submit_create_list_action(&mut data, "  Weekend Movies ", Some(movie.clone()), 2_000)
            .unwrap();
    assert_eq!(list.name, "Weekend Movies");
    assert!(attached);
    assert!(data.is_in_list(&list.id, "movie", "tt0133093"));

    assert!(submit_create_list_action(&mut data, "weekend movies", None, 3_000).is_err());
}

#[test]
fn rating_sorts_apply_only_to_the_rated_view() {
    let rated = WatchlistView::Rated;
    assert_eq!(
        LibrarySort::LastAdded.resolve_for(&rated),
        LibrarySort::HighestRated
    );
    assert_eq!(
        LibrarySort::LastRated.resolve_for(&rated),
        LibrarySort::LastRated
    );
    assert_eq!(LibrarySort::Name.resolve_for(&rated), LibrarySort::Name);

    for sort in [LibrarySort::HighestRated, LibrarySort::LastRated] {
        assert_eq!(
            sort.resolve_for(&WatchlistView::Watched),
            LibrarySort::LastWatched
        );
        for view in [
            WatchlistView::WatchLater,
            WatchlistView::Following,
            WatchlistView::Favorites,
            WatchlistView::Custom("list".into()),
            WatchlistView::LocalFiles,
        ] {
            assert_eq!(sort.resolve_for(&view), LibrarySort::LastAdded);
            assert!(!LibrarySort::available_for(&view).contains(&sort));
        }
    }
}
