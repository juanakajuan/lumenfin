use super::{
    CastPhotoBases, CertificationQuery, DetailsEnrichment, fetch_certification,
    fetch_certification_with_url,
    justwatch::{CertificationMatch, match_justwatch_certification},
    lookup_cast_photos, missing_cast_photo_names, parse_imdb_person_photo,
    parse_justwatch_certification, parse_tvmaze_person_photo, parse_tvmaze_show, resolve_cast,
    resolve_imdb_id,
};
use crate::addon::{CastMember, Meta, Video};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

fn justwatch_edge(
    object_type: &str,
    title: &str,
    year: u32,
    cert: &str,
    imdb_id: Option<&str>,
) -> Value {
    json!({
        "node": {
            "objectType": object_type,
            "content": {
                "title": title,
                "originalReleaseYear": year,
                "ageCertification": cert,
                "externalIds": {"imdbId": imdb_id}
            }
        }
    })
}

#[test]
fn resolve_imdb_id_prefers_explicit_field_and_strips_episode_suffix() {
    let with_explicit = Meta {
        id: "tmdb:550".into(),
        imdb_id: Some("tt0137523".into()),
        ..Default::default()
    };
    assert_eq!(
        resolve_imdb_id(&with_explicit).as_deref(),
        Some("tt0137523")
    );

    let from_series_id = Meta {
        id: "tt0903747:2:5".into(),
        ..Default::default()
    };
    assert_eq!(
        resolve_imdb_id(&from_series_id).as_deref(),
        Some("tt0903747")
    );

    let invalid = Meta {
        id: "kitsu:12345".into(),
        imdb_id: Some("not-an-imdb".into()),
        ..Default::default()
    };
    assert_eq!(resolve_imdb_id(&invalid), None);
}

#[test]
fn parse_tvmaze_show_extracts_seasons_cast_episodes_and_metadata() {
    let payload = json!({
        "status": "Running",
        "language": "English",
        "network": {
            "country": {
                "code": "US",
                "name": "United States"
            }
        },
        "_embedded": {
            "seasons": [
                {
                    "number": 1,
                    "image": {
                        "medium": "https://static.tvmaze.com/s1-med.jpg",
                        "original": "https://static.tvmaze.com/s1-orig.jpg"
                    }
                },
                {
                    "number": 2,
                    "image": {
                        "original": "https://static.tvmaze.com/s2-orig.jpg"
                    }
                }
            ],
            "cast": [
                {
                    "person": {
                        "name": "Michael C. Hall",
                        "image": {
                            "medium": "https://static.tvmaze.com/mch.jpg"
                        }
                    },
                    "character": {
                        "name": "Dexter Morgan"
                    }
                },
                {
                    "person": {
                        "name": "Michael C. Hall"
                    },
                    "character": {
                        "name": "Duplicate Entry"
                    }
                },
                {
                    "person": {
                        "name": "Uma Thurman",
                        "image": null
                    },
                    "character": {
                        "name": "Charley"
                    }
                }
            ],
            "episodes": [
                {
                    "season": 2,
                    "number": 7,
                    "runtime": 55,
                    "rating": {"average": 9.4}
                },
                {
                    "season": 2,
                    "number": 8,
                    "runtime": 53,
                    "rating": {"average": 9.34}
                },
                {
                    "season": 2,
                    "number": 9,
                    "runtime": 50,
                    "rating": {"average": null}
                }
            ]
        }
    });

    let enriched = parse_tvmaze_show(&payload);
    assert_eq!(enriched.status.as_deref(), Some("Running"));
    assert_eq!(enriched.country.as_deref(), Some("US"));
    assert_eq!(enriched.language.as_deref(), Some("English"));
    assert_eq!(
        enriched.season_posters.get(&1).map(String::as_str),
        Some("https://static.tvmaze.com/s1-med.jpg")
    );
    assert_eq!(
        enriched.season_posters.get(&2).map(String::as_str),
        Some("https://static.tvmaze.com/s2-orig.jpg")
    );
    assert_eq!(enriched.cast.len(), 2);
    assert_eq!(enriched.cast[0].name, "Michael C. Hall");
    assert_eq!(enriched.cast[0].role.as_deref(), Some("Dexter Morgan"));
    assert_eq!(
        enriched.cast[0].photo.as_deref(),
        Some("https://static.tvmaze.com/mch.jpg")
    );
    assert_eq!(enriched.cast[1].name, "Uma Thurman");
    assert_eq!(enriched.cast[1].role.as_deref(), Some("Charley"));
    assert_eq!(enriched.cast[1].photo, None);
    assert_eq!(
        enriched.episode_runtimes.get(&(2, 7)).map(String::as_str),
        Some("55m")
    );
    assert_eq!(
        enriched.episode_ratings.get(&(2, 7)).map(String::as_str),
        Some("9.4")
    );
    assert_eq!(
        enriched.episode_ratings.get(&(2, 8)).map(String::as_str),
        Some("9.3")
    );
    assert_eq!(
        enriched.episode_runtimes.get(&(2, 9)).map(String::as_str),
        Some("50m")
    );
    assert!(!enriched.episode_ratings.contains_key(&(2, 9)));
}

#[test]
fn parse_imdb_person_photo_matches_nm_entries_folds_diacritics_and_resizes() {
    let payload = json!({
        "d": [
            {
                "id": "tt0372784",
                "l": "Christian Bale",
                "i": {"imageUrl": "https://m.media-amazon.com/images/M/wrong_title._V1_.jpg"}
            },
            {
                "id": "nm0000288",
                "l": "Christian Bale",
                "i": {"imageUrl": "https://m.media-amazon.com/images/M/cbale._V1_.jpg"}
            }
        ]
    });
    assert_eq!(
        parse_imdb_person_photo(&payload, "Christian Bale").as_deref(),
        Some("https://m.media-amazon.com/images/M/cbale._V1_UX300_.jpg")
    );

    let diacritic_payload = json!({
        "d": [
            {
                "id": "nm0001536",
                "l": "Toshirō Mifune",
                "i": {"imageUrl": "https://m.media-amazon.com/images/M/mifune._V1_.jpg"}
            },
            {
                "id": "nm0799777",
                "l": "J.K. Simmons",
                "i": {"imageUrl": "https://m.media-amazon.com/images/M/jks._V1_.jpg"}
            }
        ]
    });
    assert_eq!(
        parse_imdb_person_photo(&diacritic_payload, "Toshiro Mifune").as_deref(),
        Some("https://m.media-amazon.com/images/M/mifune._V1_UX300_.jpg")
    );
    assert_eq!(
        parse_imdb_person_photo(&diacritic_payload, "J. K. Simmons").as_deref(),
        Some("https://m.media-amazon.com/images/M/jks._V1_UX300_.jpg")
    );
    assert_eq!(
        parse_imdb_person_photo(&diacritic_payload, "Unknown Actor"),
        None
    );
}

#[test]
fn parse_tvmaze_person_photo_matches_normalized_name() {
    let payload = json!([
        {
            "person": {
                "name": "Penélope Cruz",
                "image": {
                    "medium": "https://static.tvmaze.com/penelope-med.jpg",
                    "original": "https://static.tvmaze.com/penelope-orig.jpg"
                }
            }
        }
    ]);
    assert_eq!(
        parse_tvmaze_person_photo(&payload, "Penelope Cruz").as_deref(),
        Some("https://static.tvmaze.com/penelope-med.jpg")
    );
    assert_eq!(parse_tvmaze_person_photo(&payload, "Other Name"), None);
}

#[test]
fn details_enrichment_merge_preserves_roles_and_backfills_photos() {
    let mut tvmaze = DetailsEnrichment {
        status: Some("Running".into()),
        cast: vec![
            CastMember {
                name: "Michael C. Hall".into(),
                role: Some("Dexter Morgan".into()),
                photo: Some("https://static.tvmaze.com/mch.jpg".into()),
            },
            CastMember {
                name: "Uma Thurman".into(),
                role: Some("Charley".into()),
                photo: None,
            },
        ],
        ..Default::default()
    };

    tvmaze.merge(DetailsEnrichment {
        cast: vec![
            CastMember {
                name: "Uma Thurman".into(),
                role: None,
                photo: Some("https://m.media-amazon.com/images/M/uma._V1_UX300_.jpg".into()),
            },
            CastMember {
                name: "Christian Bale".into(),
                role: None,
                photo: Some("https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg".into()),
            },
        ],
        ..Default::default()
    });

    assert_eq!(tvmaze.status.as_deref(), Some("Running"));
    assert_eq!(tvmaze.cast.len(), 3);
    assert_eq!(tvmaze.cast[1].name, "Uma Thurman");
    assert_eq!(tvmaze.cast[1].role.as_deref(), Some("Charley"));
    assert_eq!(
        tvmaze.cast[1].photo.as_deref(),
        Some("https://m.media-amazon.com/images/M/uma._V1_UX300_.jpg")
    );
    assert_eq!(tvmaze.cast[2].name, "Christian Bale");
}

#[test]
fn missing_cast_photo_names_skips_photographed_and_requested_actors() {
    let meta = Meta {
        cast: vec![
            "Christian Bale".into(),
            "Michael Caine".into(),
            "Ken Watanabe".into(),
        ],
        cast_members: vec![CastMember {
            name: "Michael Caine".into(),
            role: Some("Alfred".into()),
            photo: Some("https://img.example/caine.jpg".into()),
        }],
        ..Default::default()
    };
    let requested = HashSet::from(["ken watanabe".to_owned()]);
    assert_eq!(
        missing_cast_photo_names(&meta, None, &requested),
        vec!["Christian Bale"]
    );
}

#[test]
fn cast_photo_lookup_uses_imdb_then_tvmaze_fallback_preserving_order() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        for _ in 0..4 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let path = request_line.split_whitespace().nth(1).unwrap_or("");
            let (status, body) = match path {
                "/suggestion/c/christian%20bale.json" => (
                    "200 OK",
                    json!({
                        "d": [{
                            "id": "nm0000288",
                            "l": "Christian Bale",
                            "i": {"imageUrl": "https://m.media-amazon.com/images/M/cb._V1_.jpg"}
                        }]
                    })
                    .to_string(),
                ),
                "/suggestion/m/michael%20caine.json" => ("404 Not Found", "{}".to_owned()),
                "/search/people?q=Michael+Caine" => (
                    "200 OK",
                    json!([{
                        "person": {
                            "name": "Michael Caine",
                            "image": {"medium": "https://static.tvmaze.com/mc.jpg"}
                        }
                    }])
                    .to_string(),
                ),
                "/suggestion/k/ken%20watanabe.json" => (
                    "200 OK",
                    json!({
                        "d": [{
                            "id": "nm0913822",
                            "l": "Ken Watanabe",
                            "i": {"imageUrl": "https://m.media-amazon.com/images/M/kw._V1_.jpg"}
                        }]
                    })
                    .to_string(),
                ),
                _ => ("404 Not Found", "[]".to_owned()),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });

    let client = crate::http::external(Duration::from_secs(3)).unwrap();
    let bases = CastPhotoBases {
        imdb_suggestion: &format!("http://{addr}/suggestion"),
        tvmaze: &format!("http://{addr}"),
    };
    let names = vec![
        "Christian Bale".to_owned(),
        "Michael Caine".to_owned(),
        "Ken Watanabe".to_owned(),
    ];

    let members = resolve_cast(&names, |targets| {
        lookup_cast_photos(&client, &bases, targets)
    });
    server.join().unwrap();

    assert_eq!(members.len(), 3);
    assert_eq!(members[0].name, "Christian Bale");
    assert_eq!(
        members[0].photo.as_deref(),
        Some("https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg")
    );
    assert_eq!(members[1].name, "Michael Caine");
    assert_eq!(
        members[1].photo.as_deref(),
        Some("https://static.tvmaze.com/mc.jpg")
    );
    assert_eq!(members[2].name, "Ken Watanabe");
    assert_eq!(
        members[2].photo.as_deref(),
        Some("https://m.media-amazon.com/images/M/kw._V1_UX300_.jpg")
    );
}

#[test]
fn certification_query_from_meta_parses_movie_series_ranges_and_rejects_blank() {
    let blank = Meta {
        id: "tt1".into(),
        kind: "movie".into(),
        name: "   ".into(),
        ..Default::default()
    };
    assert_eq!(CertificationQuery::from_meta(&blank), None);

    let movie = Meta {
        id: "tmdb:550".into(),
        imdb_id: Some("tt0137523".into()),
        kind: "movie".into(),
        name: " Fight Club ".into(),
        year: Some("1999".into()),
        ..Default::default()
    };
    assert_eq!(
        CertificationQuery::from_meta(&movie),
        Some(CertificationQuery {
            title: "Fight Club".into(),
            is_series: false,
            imdb_id: Some("tt0137523".into()),
            release_year: Some(1999),
        })
    );

    let series = Meta {
        id: "tt0903747".into(),
        kind: "series".into(),
        name: "Breaking Bad".into(),
        year: Some("2008–2013".into()),
        ..Default::default()
    };
    assert_eq!(
        CertificationQuery::from_meta(&series),
        Some(CertificationQuery {
            title: "Breaking Bad".into(),
            is_series: true,
            imdb_id: Some("tt0903747".into()),
            release_year: Some(2008),
        })
    );

    let series_from_videos = Meta {
        id: "tt1234567".into(),
        kind: "anime".into(),
        name: "Mini Show".into(),
        year: Some("2024-".into()),
        videos: vec![Video {
            id: "tt1234567:1:1".into(),
            title: "Ep 1".into(),
            season: 1,
            episode: 1,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(
        CertificationQuery::from_meta(&series_from_videos),
        Some(CertificationQuery {
            title: "Mini Show".into(),
            is_series: true,
            imdb_id: Some("tt1234567".into()),
            release_year: Some(2024),
        })
    );
}

#[test]
fn parse_justwatch_certification_handles_exact_imdb_empty_cert_object_type_and_fallback() {
    let remakes_payload = json!({
        "data": {
            "popularTitles": {
                "edges": [
                    justwatch_edge("SHOW", "Sense and Sensibility", 2008, "TV-PG", Some("tt0847150")),
                    justwatch_edge("MOVIE", "Sense and Sensibility", 1995, "PG-13", Some("tt0114388")),
                    justwatch_edge("MOVIE", "Sense and Sensibility", 2026, "PG", Some("tt2800001")),
                ]
            }
        }
    });

    let query_2026 = CertificationQuery {
        title: "Sense and Sensibility".into(),
        is_series: false,
        imdb_id: Some("tt2800001".into()),
        release_year: Some(2026),
    };
    assert_eq!(
        parse_justwatch_certification(&remakes_payload, &query_2026).as_deref(),
        Some("PG")
    );

    let show_query_as_movie = CertificationQuery {
        title: "Sense and Sensibility".into(),
        is_series: false,
        imdb_id: Some("tt0847150".into()),
        release_year: Some(2008),
    };
    assert_eq!(
        parse_justwatch_certification(&remakes_payload, &show_query_as_movie),
        None
    );

    let empty_exact_payload = json!({
        "data": {
            "popularTitles": {
                "edges": [
                    justwatch_edge("MOVIE", "Sense and Sensibility", 2026, "", Some("tt2800001")),
                    justwatch_edge("MOVIE", "Sense and Sensibility", 2026, "R", None),
                ]
            }
        }
    });
    assert_eq!(
        match_justwatch_certification(&empty_exact_payload, &query_2026),
        CertificationMatch::Matched(None)
    );
    assert_eq!(
        parse_justwatch_certification(&empty_exact_payload, &query_2026),
        None
    );

    let no_imdb_query = CertificationQuery {
        title: "Sense and Sensibility".into(),
        is_series: false,
        imdb_id: None,
        release_year: Some(2025),
    };
    assert_eq!(
        parse_justwatch_certification(&remakes_payload, &no_imdb_query).as_deref(),
        Some("PG")
    );

    let mismatched_imdb_query = CertificationQuery {
        title: "Sense and Sensibility".into(),
        is_series: false,
        imdb_id: Some("tt9999999".into()),
        release_year: Some(2026),
    };
    assert_eq!(
        parse_justwatch_certification(&remakes_payload, &mismatched_imdb_query),
        None
    );
}

fn read_http_post_json(stream: &mut std::net::TcpStream) -> Value {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut content_length = 0usize;
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).unwrap();
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn fetch_certification_with_url_handles_direct_hit_retry_without_year_and_http_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        for idx in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_post_json(&mut stream);
            let has_year = req["variables"]["filter"].get("releaseYear").is_some();
            let (status, body) = match idx {
                0 => {
                    assert!(has_year);
                    (
                        "200 OK",
                        json!({
                            "data": {
                                "popularTitles": {
                                    "edges": [
                                        justwatch_edge("MOVIE", "Dune", 2021, "PG-13", Some("tt1160419"))
                                    ]
                                }
                            }
                        })
                        .to_string(),
                    )
                }
                1 => {
                    assert!(has_year);
                    (
                        "200 OK",
                        json!({"data": {"popularTitles": {"edges": []}}}).to_string(),
                    )
                }
                2 => {
                    assert!(!has_year);
                    (
                        "200 OK",
                        json!({
                            "data": {
                                "popularTitles": {
                                    "edges": [
                                        justwatch_edge("MOVIE", "Festival Film", 2022, "R", Some("tt7777777"))
                                    ]
                                }
                            }
                        })
                        .to_string(),
                    )
                }
                _ => ("500 Internal Server Error", "{}".to_owned()),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });

    let client = crate::http::external(Duration::from_secs(3)).unwrap();
    let endpoint = format!("http://{addr}/graphql");

    let direct_query = CertificationQuery {
        title: "Dune".into(),
        is_series: false,
        imdb_id: Some("tt1160419".into()),
        release_year: Some(2021),
    };
    assert_eq!(
        fetch_certification_with_url(&client, &endpoint, &direct_query),
        Some(Some("PG-13".into()))
    );

    let retry_query = CertificationQuery {
        title: "Festival Film".into(),
        is_series: false,
        imdb_id: Some("tt7777777".into()),
        release_year: Some(2025),
    };
    assert_eq!(
        fetch_certification_with_url(&client, &endpoint, &retry_query),
        Some(Some("R".into()))
    );

    let err_query = CertificationQuery {
        title: "Broken".into(),
        is_series: false,
        imdb_id: Some("tt8888888".into()),
        release_year: None,
    };
    assert_eq!(
        fetch_certification_with_url(&client, &endpoint, &err_query),
        None
    );

    server.join().unwrap();
}

#[test]
fn details_enrichment_merge_preserves_existing_certification_and_backfills_missing() {
    let mut target = DetailsEnrichment::default();
    target.merge(DetailsEnrichment {
        certification: Some("PG".into()),
        ..Default::default()
    });
    assert_eq!(target.certification.as_deref(), Some("PG"));

    target.merge(DetailsEnrichment {
        certification: Some("R".into()),
        ..Default::default()
    });
    assert_eq!(target.certification.as_deref(), Some("PG"));
}

#[test]
#[ignore = "Requires network access to public JustWatch"]
fn live_justwatch_certification() {
    let sense_and_sensibility = CertificationQuery {
        title: "Sense and Sensibility".into(),
        is_series: false,
        imdb_id: Some("tt13609648".into()),
        release_year: Some(2026),
    };
    assert_eq!(
        fetch_certification(&sense_and_sensibility).as_deref(),
        Some("PG")
    );

    let dark_knight = CertificationQuery {
        title: "The Dark Knight".into(),
        is_series: false,
        imdb_id: Some("tt0468569".into()),
        release_year: Some(2008),
    };
    assert_eq!(fetch_certification(&dark_knight).as_deref(), Some("PG-13"));

    let breaking_bad = CertificationQuery {
        title: "Breaking Bad".into(),
        is_series: true,
        imdb_id: Some("tt0903747".into()),
        release_year: Some(2008),
    };
    assert_eq!(fetch_certification(&breaking_bad).as_deref(), Some("TV-MA"));
}

#[test]
fn resolve_cast_skips_blank_names_and_drops_an_all_missing_cast() {
    let names = [" Ann ".to_owned(), "  ".to_owned(), "Bo".to_owned()];
    let members = resolve_cast(&names, |targets| {
        assert_eq!(targets, ["Ann", "Bo"]);
        vec![None, Some("https://img.example/bo.jpg".into())]
    });
    assert_eq!(members.len(), 2);
    assert_eq!(
        (members[0].name.as_str(), &members[0].photo),
        ("Ann", &None)
    );
    assert_eq!(
        members[1].photo.as_deref(),
        Some("https://img.example/bo.jpg")
    );
    assert!(resolve_cast(&names, |targets| vec![None; targets.len()]).is_empty());
}
