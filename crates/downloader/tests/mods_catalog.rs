use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use downloader::mods::{CatalogSort, ModDb};
use serde_json::json;

#[derive(Clone, Default)]
struct Counts {
    listings: Arc<AtomicUsize>,
    details: Arc<AtomicUsize>,
}

#[tokio::test]
async fn catalog_pages_bounded_details_and_reuses_the_listing() {
    let counts = Counts::default();
    let app = Router::new()
        .route(
            "/api/gameversions",
            get(|| async {
                Json(json!({"statuscode": "200", "gameversions": [{"tagid": 7, "name": "1.22.7"}]}))
            }),
        )
        .route(
            "/api/mods",
            get(
                |State(counts): State<Counts>, Query(params): Query<std::collections::HashMap<String, String>>| async move {
                    counts.listings.fetch_add(1, Ordering::SeqCst);
                    let ids: Vec<_> = (1..=19).collect();
                    let ids: Vec<_> = if params.get("orderby").is_some_and(|sort| sort == "downloads") {
                        ids.into_iter().rev().collect()
                    } else {
                        ids
                    };
                    let mods: Vec<_> = ids.into_iter().map(|id| {
                        json!({"modid": id, "name": format!("Mod {id}"), "side": "both"})
                    }).collect();
                    Json(json!({"statuscode": "200", "mods": mods}))
                },
            ),
        )
        .route(
            "/api/mod/{id}",
            get(|State(counts): State<Counts>, Path(id): Path<i64>| async move {
                counts.details.fetch_add(1, Ordering::SeqCst);
                Json(json!({
                    "statuscode": "200",
                    "mod": {
                        "modid": id, "name": format!("Mod {id}"), "text": null, "side": "both",
                        "releases": [{
                            "releaseid": id, "mainfile": "https://mods.vintagestory.at/download/test",
                            "filename": "test.zip", "modidstr": format!("mod{id}"),
                            "modversion": "1.0.0", "tags": ["1.22.7"]
                        }]
                    }
                }))
            }),
        )
        .with_state(counts.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fixture");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve fixture");
    });
    let db = ModDb::new(&format!("http://{address}/api/")).expect("ModDB");

    let first = db
        .search("1.22.7", "", true, CatalogSort::RecentlyUpdated, 0)
        .await
        .expect("first page");
    assert_eq!(first.items.len(), 16);
    assert_eq!(first.items[0].mod_db_id, 1);
    assert_eq!(first.next_offset, Some(16));
    assert_eq!(counts.details.load(Ordering::SeqCst), 16);

    let second = db
        .search(
            "1.22.7",
            "",
            true,
            CatalogSort::RecentlyUpdated,
            first.next_offset.expect("next page"),
        )
        .await
        .expect("second page");
    assert_eq!(
        second
            .items
            .iter()
            .map(|item| item.mod_db_id)
            .collect::<Vec<_>>(),
        [17, 18, 19]
    );
    assert_eq!(second.next_offset, None);
    assert_eq!(counts.listings.load(Ordering::SeqCst), 1);
    assert_eq!(counts.details.load(Ordering::SeqCst), 19);

    let popular = db
        .search("1.22.7", "", true, CatalogSort::MostDownloaded, 0)
        .await
        .expect("popular page");
    assert_eq!(popular.items[0].mod_db_id, 19);
    assert_eq!(counts.listings.load(Ordering::SeqCst), 2);

    let relevant = db
        .search("1.22.7", "Mod 1", true, CatalogSort::MostDownloaded, 0)
        .await
        .expect("relevant search");
    assert_eq!(relevant.items[0].mod_db_id, 1);
    assert_eq!(counts.listings.load(Ordering::SeqCst), 3);

    let unsupported = db
        .search("1.22.6", "", false, CatalogSort::RecentlyUpdated, 0)
        .await
        .expect("unfiltered unsupported version");
    assert!(!unsupported.version_supported);
    assert_eq!(unsupported.items.len(), 16);
    assert!(unsupported.items[0].selected_release.is_some());
}
