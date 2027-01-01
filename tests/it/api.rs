use std::time::Duration;

use futures_util::StreamExt;
use reqwest::{Method, StatusCode, header};
use serde_json::{Value, json};

use crate::{Service, cookie, json, location};

#[tokio::test]
async fn only_the_owner_gets_in() {
    let service = Service::start().await;
    assert_eq!(service.get("/api/boards").await, json!([]));
    let without = service.http.get(format!("{}/api/boards", service.url)).send().await.unwrap();
    assert_eq!(without.status(), StatusCode::UNAUTHORIZED);

    let other = Service::start_with_owner("another").await;
    let answer = other.sign_in("/").await;
    assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    assert!(answer.headers().get(header::SET_COOKIE).is_none());
    assert!(answer.text().await.unwrap().contains("ID of the account: owner"));
}

#[tokio::test]
async fn sign_in_is_bound_to_the_browser_and_to_this_site() {
    let service = Service::start().await;
    for wrong in ["https://evil.example/", "//evil.example/", "/%5Cevil.example/", "evil"] {
        assert_eq!(location(&service.sign_in(wrong).await), "/", "{wrong}");
    }
    let login = service.http.get(format!("{}/auth/login", service.url)).send().await.unwrap();
    let provider = service.http.get(location(&login)).send().await.unwrap();
    let callback = location(&provider);
    assert_eq!(service.http.get(callback).send().await.unwrap().status(), StatusCode::BAD_REQUEST);
    let with_cookie = || service.http.get(callback).header(header::COOKIE, cookie(&login, "cfbrello-login")).send();
    assert_eq!(with_cookie().await.unwrap().status(), StatusCode::SEE_OTHER);
    assert_eq!(with_cookie().await.unwrap().status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn changes_need_the_origin_of_the_site() {
    let service = Service::start().await;
    let post = || {
        let request = service.http.post(format!("{}/api/cards", service.url));
        request.header(header::COOKIE, &service.cookie).json(&json!({ "list_id": 1, "title": "x" }))
    };
    assert_eq!(post().send().await.unwrap().status(), StatusCode::FORBIDDEN);
    let foreign = post().header(header::ORIGIN, "https://evil.example");
    assert_eq!(foreign.send().await.unwrap().status(), StatusCode::FORBIDDEN);
    assert_eq!(post().header(header::ORIGIN, &service.url).send().await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn logout_ends_the_session() {
    let service = Service::start().await;
    let logout = service.request(Method::POST, "/auth/logout").send().await.unwrap();
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    let answer = service.request(Method::GET, "/api/me").send().await.unwrap();
    assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn boards_work_over_rest() {
    let service = Service::start().await;
    let new = json!({ "name": "Home", "color": "green", "lists": ["Today", "Later"] });
    let board = service.post("/api/boards", new).await["id"].clone();
    let view = service.get(&format!("/api/boards/{board}")).await;
    assert_eq!(view["lists"][1]["name"], "Later");
    let card = service.card("Task").await;
    let to = json!({ "list_id": view["lists"][0]["id"], "before": null });
    service.post(&format!("/api/cards/{card}/move"), to).await;
    let patch = service.request(Method::PATCH, &format!("/api/cards/{card}"));
    json(patch.json(&json!({ "due": "2027-03-01", "done": true })).send().await.unwrap()).await;
    let view = service.get(&format!("/api/boards/{board}")).await;
    assert_eq!(view["lists"][0]["cards"][0]["due"], "2027-03-01");
    assert_eq!(service.get("/api/due?from=2027-03-01&done=true").await[0]["board"], "Home");
    let wrong = service.request(Method::PATCH, &format!("/api/cards/{card}")).json(&json!({ "due": "soon" }));
    assert_eq!(wrong.send().await.unwrap().status(), StatusCode::BAD_REQUEST);
    assert_eq!(service.request(Method::GET, "/api/nothing").send().await.unwrap().status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn lists_have_rules() {
    let service = Service::start().await;
    let new = json!({ "name": "Home", "color": "green", "lists": ["To do", "Done"] });
    let board = service.post("/api/boards", new).await["id"].clone();
    let view = service.get(&format!("/api/boards/{board}")).await;
    let [todo, done] = [0, 1].map(|index| view["lists"][index]["id"].clone());
    let label = service.post("/api/labels", json!({ "name": "Shipped", "color": "red" })).await["id"].clone();
    let patch = async |path: String, body| service.request(Method::PATCH, &path).json(&body).send().await.unwrap();
    let rules = json!({ "mark_cards": "done", "add_label_id": label, "collects_done": true });
    assert_eq!(json(patch(format!("/api/lists/{done}"), rules).await).await["collects_done"], true);
    json(patch(format!("/api/lists/{todo}"), json!({ "mark_cards": "open" })).await).await;
    let wrong = patch(format!("/api/lists/{todo}"), json!({ "collects_done": true })).await;
    assert_eq!(wrong.status(), StatusCode::BAD_REQUEST);

    let card = service.card("Task").await;
    let path = format!("/api/cards/{card}");
    let go = async |list: &Value| service.post(&format!("{path}/move"), json!({ "list_id": list })).await;
    go(&done).await;
    let view = service.get(&path).await;
    assert_eq!((&view["done"], &view["labels"][0]["id"]), (&json!(true), &label));
    assert_eq!(view["history"][0]["data"]["rule"], "Done");
    go(&todo).await;
    assert_eq!(service.get(&path).await["done"], false);
    json(patch(path.clone(), json!({ "done": true })).await).await;
    let view = service.get(&path).await;
    assert_eq!((&view["done"], &view["list_id"]), (&json!(true), &done));

    // Without its label, a list keeps its other rules. Another list can take the done cards.
    service.request(Method::DELETE, &format!("/api/labels/{label}")).send().await.unwrap();
    json(patch(format!("/api/lists/{todo}"), json!({ "mark_cards": "keep", "collects_done": true })).await).await;
    let lists = service.get(&format!("/api/boards/{board}")).await["lists"].clone();
    assert_eq!((&lists[0]["collects_done"], &lists[1]["collects_done"]), (&json!(true), &json!(false)));
    assert_eq!((&lists[1]["add_label_id"], &lists[1]["mark_cards"]), (&Value::Null, &json!("done")));

    // The Inbox can sort its cards, but nothing else.
    let (a, b) = (service.card("a").await, service.card("b").await);
    for (sort, expected) in [("newest", [&b, &a]), ("oldest", [&a, &b])] {
        json(patch("/api/lists/1".into(), json!({ "sort_cards": sort })).await).await;
        let inbox = service.get("/api/inbox").await;
        assert_eq!([&inbox["cards"][0]["id"], &inbox["cards"][1]["id"]], expected);
        assert_eq!(service.get("/api/sync").await["lists"][0]["card_ids"], json!(expected));
    }
    assert_eq!(patch("/api/lists/1".into(), json!({ "name": "x" })).await.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn events_tell_about_changes() {
    let service = Service::start().await;
    let answer = service.request(Method::GET, "/api/events").send().await.unwrap();
    let mut stream = answer.bytes_stream();
    let mut read = async |expected: &str| {
        let mut text = String::new();
        while !text.contains(expected) {
            let chunk = tokio::time::timeout(Duration::from_secs(10), stream.next()).await.expect("the event comes");
            text += std::str::from_utf8(&chunk.unwrap().unwrap()).unwrap();
        }
        text
    };
    read("hello").await;
    let card = service.card("Task").await;
    let event = read("]}").await;
    assert!(event.contains(&format!(r#"{{"boards":[0],"cards":[{card}]}}"#)), "{event}");

    // After a break, the browser gets the changes that it missed.
    let next = service.card("Next").await;
    let request = service.request(Method::GET, "/api/events").header("last-event-id", "2");
    let mut stream = request.send().await.unwrap().bytes_stream();
    let mut text = String::new();
    while !text.contains("]}") {
        text += std::str::from_utf8(&stream.next().await.unwrap().unwrap()).unwrap();
    }
    assert!(text.contains("id: 3") && text.contains(&format!("[{next}]")), "{text}");
}

#[tokio::test]
async fn attachments_have_safe_downloads() {
    let service = Service::start().await;
    let card = service.card("Task").await;
    let upload = async |name: &str, body: Vec<u8>| {
        let request = service.request(Method::POST, &format!("/api/cards/{card}/attachments?name={name}"));
        request.body(body).send().await.unwrap()
    };
    let download = async |id: &serde_json::Value, range: Option<&str>| {
        let request = service.request(Method::GET, &format!("/api/attachments/{id}/file"));
        request
            .headers(range.map(|range| (header::RANGE, range.parse().unwrap())).into_iter().collect())
            .send()
            .await
            .unwrap()
    };

    let video = json(upload("..%2F%D0%B2%D0%B8%D0%B4%D0%B5%D0%BE.mp4", b"0123456789".to_vec()).await).await;
    assert_eq!((video["name"].as_str(), video["size"].as_i64()), (Some("видео.mp4"), Some(10)));
    let whole = download(&video["id"], None).await;
    assert!(whole.headers()[header::CONTENT_DISPOSITION].to_str().unwrap().starts_with("inline"));
    assert_eq!(whole.headers()[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
    assert_eq!(whole.text().await.unwrap(), "0123456789");
    for (range, expected, text) in
        [("bytes=2-4", "bytes 2-4/10", "234"), ("bytes=8-", "bytes 8-9/10", "89"), ("bytes=-3", "bytes 7-9/10", "789")]
    {
        let part = download(&video["id"], Some(range)).await;
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(part.headers()[header::CONTENT_RANGE], expected);
        assert_eq!(part.text().await.unwrap(), text);
    }
    assert_eq!(download(&video["id"], Some("bytes=10-")).await.status(), StatusCode::RANGE_NOT_SATISFIABLE);

    for name in ["a.svg", "a.html", "a.pdf"] {
        let file = json(upload(name, b"<svg/>".to_vec()).await).await;
        let disposition = download(&file["id"], None).await.headers()[header::CONTENT_DISPOSITION].clone();
        assert!(disposition.to_str().unwrap().starts_with("attachment"), "{name}");
    }
    assert_eq!(upload("big.bin", vec![0; 1024 * 1024 + 1]).await.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(service.get(&format!("/api/cards/{card}")).await["files"].as_array().unwrap().len(), 4);

    let deleted = service.request(Method::DELETE, &format!("/api/attachments/{}", video["id"])).send().await.unwrap();
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    if std::env::var("CFBRELLO_S3_BUCKET").is_ok() {
        return;
    }
    let before = service.backend.blobs().await;
    service.backend.clean_up().await;
    assert_eq!(service.backend.blobs().await, before - 1);
}

#[tokio::test]
async fn boards_can_have_a_picture() {
    let service = Service::start().await;
    let board = service.post("/api/boards", json!({ "name": "Home", "color": "blue" })).await["id"].clone();
    let upload = |name: &str| service.request(Method::POST, &format!("/api/images?name={name}")).body("picture").send();
    assert_eq!(upload("a.svg").await.unwrap().status(), StatusCode::BAD_REQUEST);
    let image = json(upload("a.png").await.unwrap()).await["id"].clone();
    let patch = service.request(Method::PATCH, &format!("/api/boards/{board}")).json(&json!({ "image_id": image }));
    assert_eq!(json(patch.send().await.unwrap()).await["image_id"], image);
    let file = service.request(Method::GET, &format!("/api/images/{image}")).send().await.unwrap();
    assert_eq!(file.headers()[header::CONTENT_TYPE], "image/png");
    let gone = service.request(Method::DELETE, &format!("/api/backgrounds/{image}")).send().await.unwrap();
    assert_eq!(gone.status(), StatusCode::NO_CONTENT);
    assert_eq!(service.get("/api/boards").await[0]["image_id"], json!(null));
}

#[tokio::test]
async fn preferences_are_saved() {
    let service = Service::start().await;
    let put = |body| service.request(Method::PUT, "/api/preferences").json(&body).send();
    assert_eq!(put(json!({ "accent": "teal", "clock": "h24" })).await.unwrap().status(), StatusCode::NO_CONTENT);
    assert!(put(json!({ "accent": "nothing" })).await.unwrap().status().is_client_error());
    let preferences = service.get("/api/me").await["preferences"].clone();
    assert_eq!((&preferences["accent"], &preferences["density"]), (&json!("teal"), &json!("compact")));
}

#[tokio::test]
async fn changes_at_the_same_time_are_all_stored() {
    let service = Service::start().await;
    let before = service.get("/api/me").await["revision"].as_i64().unwrap();
    let titles: Vec<String> = (0..6).map(|index| index.to_string()).collect();
    futures_util::future::join_all(titles.iter().map(|title| service.card(title))).await;
    let inbox = service.get("/api/inbox").await;
    let mut stored: Vec<_> = inbox["cards"].as_array().unwrap().iter().map(|card| card["title"].clone()).collect();
    stored.sort_by_key(|title| title.to_string());
    assert_eq!(json!(stored), json!(titles));
    assert_eq!(service.get("/api/me").await["revision"], before + 6);
}

#[tokio::test]
async fn sync_sends_everything_and_then_only_changes() {
    let service = Service::start().await;
    let board = service.post("/api/boards", json!({ "name": "Home", "color": "blue", "lists": ["A", "B"] })).await;
    let lists = service.get(&format!("/api/boards/{}", board["id"])).await["lists"].clone();
    let (a, b) = (lists[0]["id"].as_i64().unwrap(), lists[1]["id"].as_i64().unwrap());
    let create = async |title: &str| {
        service.post("/api/cards", json!({ "list_id": a, "title": title, "description": "Text" })).await["id"].as_i64()
    };
    let (one, two) = (create("One").await.unwrap(), create("Two").await.unwrap());
    let items = json!([{ "text": "Step", "done": true }]);
    service.post(&format!("/api/cards/{one}/checklists"), json!({ "name": "Plan", "items": items })).await;
    service.post(&format!("/api/cards/{one}/comments"), json!({ "body": "Hello" })).await;
    let upload = service.request(Method::POST, &format!("/api/cards/{one}/attachments?name=a.txt")).body("file");
    json(upload.send().await.unwrap()).await;

    let list = |state: &Value, id: i64| {
        let lists = state["lists"].as_array().unwrap();
        lists.iter().find(|list| list["id"] == id).map(|list| list["card_ids"].clone())
    };
    let all = service.get("/api/sync").await;
    assert_eq!((&all["full"], all["cards"].as_array().unwrap().len()), (&json!(true), 2));
    assert_eq!(all["revision"], service.get("/api/me").await["revision"]);
    assert_eq!((list(&all, a), list(&all, 1)), (Some(json!([one, two])), Some(json!([]))));
    let card = all["cards"].as_array().unwrap().iter().find(|card| card["id"] == one).unwrap();
    assert_eq!((&card["description"], &card["checklists"][0]["items"][0]["done"]), (&json!("Text"), &json!(true)));
    assert_eq!((&card["files"][0]["name"], &card["discussion"][0]["body"]), (&json!("a.txt"), &json!("Hello")));
    assert!(card["files"][0].get("blob_key").is_none() && card["created_at"].is_string());

    let after = |state: &Value| format!("/api/sync?after={}", state["revision"]);
    let same = service.get(&after(&all)).await;
    assert_eq!((&same["full"], &same["cards"]), (&json!(false), &json!([])));
    service.post(&format!("/api/cards/{two}/move"), json!({ "list_id": b })).await;
    let moved = service.get(&after(&all)).await;
    assert_eq!((list(&moved, a), list(&moved, b)), (Some(json!([one])), Some(json!([two]))));
    assert_eq!((moved["cards"].as_array().unwrap().len(), &moved["cards"][0]["id"]), (1, &json!(two)));

    // An archived card and the lists of an archived board are not there anymore.
    let archive = |path: String| service.request(Method::PATCH, &path).json(&json!({ "archived": true })).send();
    archive(format!("/api/cards/{two}")).await.unwrap();
    let gone = service.get(&after(&moved)).await;
    assert_eq!((list(&gone, b), &gone["cards"]), (Some(json!([])), &json!([])));
    archive(format!("/api/boards/{}", board["id"])).await.unwrap();
    let gone = service.get(&after(&gone)).await;
    assert_eq!((&gone["boards"], list(&gone, a)), (&json!([]), None));

    // The database of another server has other revisions.
    assert_eq!(service.get("/api/sync?after=100000").await["full"], true);
}

#[tokio::test]
async fn repeated_requests_create_nothing_twice() {
    let service = Service::start().await;
    let card = service.card("Card").await;
    let send = async |path: &str, key: &str, body: Value| {
        let request = service.request(Method::POST, path).header("idempotency-key", key).json(&body);
        json(request.send().await.unwrap()).await["id"].as_i64().unwrap()
    };
    for (path, body) in [
        ("/api/boards", json!({ "name": "Board", "color": "blue" })),
        ("/api/boards/1/lists", json!({ "name": "List" })),
        ("/api/cards", json!({ "list_id": 1, "title": "New" })),
        (&format!("/api/cards/{card}/checklists"), json!({ "name": "Plan", "items": [] })),
        (&format!("/api/cards/{card}/comments"), json!({ "body": "Hello" })),
        ("/api/labels", json!({ "name": "Label", "color": "red" })),
        (&format!("/api/cards/{card}/attachments?name=a.txt"), json!("file")),
    ] {
        let first = send(path, "one", body.clone()).await;
        assert_eq!(send(path, "one", body.clone()).await, first, "{path}");
        assert_ne!(send(path, "two", body).await, first, "{path}");
    }
    let body = json!({ "list_id": 1, "title": "At once" });
    let ids = futures_util::future::join_all((0..4).map(|_| send("/api/cards", "same", body.clone()))).await;
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    let cards = service.get("/api/inbox").await["cards"].clone();
    assert_eq!(cards.as_array().unwrap().iter().filter(|card| card["title"] == "At once").count(), 1);
}

#[tokio::test]
async fn the_archive_has_pages_and_filters() {
    let service = Service::start().await;
    let patch = async |path: String, body: Value| {
        json(service.request(Method::PATCH, &path).json(&body).send().await.unwrap()).await
    };
    let board = service.post("/api/boards", json!({ "name": "Home", "color": "blue", "lists": ["A", "B"] })).await;
    let lists = service.get(&format!("/api/boards/{}", board["id"])).await["lists"].clone();
    let (a, b) = (lists[0]["id"].clone(), lists[1]["id"].clone());
    for index in 0..52 {
        let card = service.post("/api/cards", json!({ "list_id": a, "title": format!("Card {index}") })).await;
        patch(format!("/api/cards/{}", card["id"]), json!({ "archived": true })).await;
    }
    let milk = service.card("Buy milk").await;
    patch(format!("/api/cards/{milk}"), json!({ "archived": true })).await;
    service.post("/api/cards", json!({ "list_id": b, "title": "Inside" })).await;

    let page = async |query: String| {
        let page = service.get(&format!("/api/archive/cards?{query}")).await;
        let cards = page["cards"].as_array().unwrap().clone();
        assert!(cards.iter().all(|card| card["archived_at"].is_string()));
        (cards.len(), cards.first().map(|card| card["title"].clone()), page["more"].as_bool().unwrap())
    };
    assert_eq!(page(String::new()).await, (50, Some(json!("Buy milk")), true));
    assert_eq!(page("offset=50".into()).await, (3, Some(json!("Card 2")), false));
    assert_eq!(page("q=mil".into()).await, (1, Some(json!("Buy milk")), false));
    assert_eq!(page(format!("q=mil&board={}", board["id"])).await, (0, None, false));
    assert_eq!(page("q=*".into()).await, (0, None, false));
    assert_eq!(page(format!("list={b}")).await, (0, None, false));
    // The cards of an archived list are in the archive only as a part of it.
    patch(format!("/api/lists/{b}"), json!({ "archived": true })).await;
    assert_eq!(page(format!("list={b}")).await, (1, Some(json!("Inside")), false));
    assert_eq!(page("q=inside".into()).await, (0, None, false));
    assert!(service.get("/api/archive").await["lists"][0]["archived_at"].is_string());
}

#[tokio::test]
async fn cards_can_be_found_by_their_ids() {
    let service = Service::start().await;
    let (a, b) = (service.card("a").await, service.card("b").await);
    let cards = service.get(&format!("/api/cards?ids={b},999,x,{a}")).await;
    let titles: Vec<_> = cards.as_array().unwrap().iter().map(|card| &card["title"]).collect();
    assert_eq!(titles, ["b", "a"]);
    assert_eq!(service.get("/api/cards?ids=").await, json!([]));
    service.post(&format!("/api/cards/{a}/comments"), json!({ "body": format!("After #{b}") })).await;
    assert_eq!(service.get(&format!("/api/cards/{b}")).await["mentioned_in"][0]["title"], "a");
    assert_eq!(service.get(&format!("/api/search?q=%23{b}")).await[0]["title"], "b");

    // The next card does not get the ID of a deleted one.
    let patch = service.request(Method::PATCH, &format!("/api/cards/{b}")).json(&json!({ "archived": true }));
    json(patch.send().await.unwrap()).await;
    service.request(Method::DELETE, &format!("/api/cards/{b}")).send().await.unwrap().error_for_status().unwrap();
    assert_ne!(service.card("c").await, b);
}
