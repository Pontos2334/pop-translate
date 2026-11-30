//! Local-only transport tests: no saved configuration, credentials, or external network.
use pop_translate::{
    api::{self, Event},
    config::Config,
    history::History,
    service::{Request, Service},
};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn request(socket: &mut TcpStream) -> Value {
    let mut bytes = Vec::new();
    let end;
    loop {
        let mut buffer = [0; 512];
        let n = socket.read(&mut buffer).await.unwrap();
        assert!(n > 0, "request ended before its headers");
        bytes.extend_from_slice(&buffer[..n]);
        if let Some(n) = bytes.windows(4).position(|x| x == b"\r\n\r\n") {
            end = n + 4;
            break;
        }
    }
    let headers = String::from_utf8_lossy(&bytes[..end]);
    let length: usize = headers
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().unwrap())
        })
        .unwrap();
    while bytes.len() < end + length {
        let mut buffer = [0; 512];
        let n = socket.read(&mut buffer).await.unwrap();
        assert!(n > 0, "request ended before its body");
        bytes.extend_from_slice(&buffer[..n]);
    }
    serde_json::from_slice(&bytes[end..end + length]).unwrap()
}
async fn respond(socket: &mut TcpStream, status: &str, kind: &str, body: &str) {
    socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
}
async fn listener() -> (TcpListener, Config) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let c = Config {
        api_key: "local-test-placeholder".into(),
        api_url: format!("http://{}", l.local_addr().unwrap()),
        ..Config::default()
    };
    (l, c)
}
fn payload() -> Value {
    api::build_payload(
        vec![json!({"role":"user","content":"你好"})],
        "local-model",
        false,
    )
}

#[tokio::test]
async fn screenshot_upload_replays_the_full_image_on_usage_fallback() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use pop_translate::{cli::Tab, desktop::Screenshot};

    let (listener, config) = listener().await;
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().join("capture.png");
    let original: Vec<_> = (0..100_001).map(|n| (n % 251) as u8).collect();
    std::fs::write(&path, &original).unwrap();
    let screenshot = Screenshot::existing(path).unwrap();
    let server = tokio::spawn(async move {
        for attempt in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let payload = request(&mut socket).await;
            assert_eq!(payload.get("stream_options").is_some(), attempt == 0);
            let url = payload["messages"][1]["content"][1]["image_url"]["url"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap();
            assert_eq!(STANDARD.decode(url).unwrap(), original);
            if attempt == 0 {
                respond(&mut socket, "400 Bad Request", "application/json", "{}").await;
            } else {
                respond(
                    &mut socket,
                    "200 OK",
                    "application/json",
                    r#"{"choices":[{"message":{"content":"ok"}}]}"#,
                )
                .await;
            }
        }
    });

    let (tx, rx) = async_channel::unbounded();
    let run = Service { history: None }.execute(
        config,
        Request {
            tab: Tab::Vision,
            first_vision: true,
            image: Some(screenshot),
            ..Request::default()
        },
        tx,
    );
    tokio::time::timeout(Duration::from_secs(5), run)
        .await
        .unwrap();
    assert_eq!(rx.recv().await.unwrap(), Event::Delta("ok".into()));
    assert_eq!(rx.recv().await.unwrap(), Event::Done);
    server.await.unwrap();
}

#[tokio::test]
async fn authentication_failures_are_not_retried() {
    for status in ["401 Unauthorized", "403 Forbidden"] {
        let (l, c) = listener().await;
        let server = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            request(&mut s).await;
            respond(&mut s, status, "application/json", "{}").await;
            assert!(
                tokio::time::timeout(Duration::from_millis(150), l.accept())
                    .await
                    .is_err()
            );
        });
        let (tx, _) = async_channel::unbounded();
        let error = api::stream(&c, payload(), Duration::from_secs(2), &tx)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("API Key"));
        assert!(!error.to_string().contains(&c.api_key));
        server.await.unwrap();
    }
}

#[tokio::test]
async fn abort_drops_the_active_http_connection() {
    let (l, c) = listener().await;
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        request(&mut s).await;
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").await.unwrap();
        ready_tx.send(()).unwrap();
        let mut byte = [0];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), s.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
    });
    let (tx, _) = async_channel::unbounded();
    let job =
        tokio::spawn(async move { api::stream(&c, payload(), Duration::from_secs(10), &tx).await });
    ready_rx.await.unwrap();
    job.abort();
    assert!(job.await.unwrap_err().is_cancelled());
    server.await.unwrap();
}

#[tokio::test]
async fn dropping_a_request_before_ui_attachment_closes_its_connection() {
    let (l, c) = listener().await;
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        request(&mut s).await;
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").await.unwrap();
        ready_tx.send(()).unwrap();
        let mut byte = [0];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), s.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
    });
    let task = Service { history: None }.start(
        c,
        Request {
            source: "hello".into(),
            ..Request::default()
        },
        &tokio::runtime::Handle::current(),
    );
    tokio::time::timeout(Duration::from_secs(2), ready_rx)
        .await
        .unwrap()
        .unwrap();
    drop(task);
    server.await.unwrap();
}

#[tokio::test]
async fn early_stream_is_bounded_and_kept_until_the_ui_attaches() {
    let (l, c) = listener().await;
    let server = tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        request(&mut s).await;
        let body = format!(
            "{}data: [DONE]\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n".repeat(160)
        );
        respond(&mut s, "200 OK", "text/event-stream", &body).await;
    });
    let directory = tempfile::tempdir().unwrap();
    let history = Arc::new(History::open(directory.path()).unwrap());
    let task = Service {
        history: Some(history.clone()),
    }
    .start(
        c,
        Request {
            source: "hello".into(),
            ..Request::default()
        },
        &tokio::runtime::Handle::current(),
    );
    let events = task.events();
    assert_eq!(events.capacity(), Some(128));
    tokio::time::timeout(Duration::from_secs(2), async {
        while !events.is_full() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        history
            .lookup("hello", "deepseek-flash", "translate:v2")
            .unwrap(),
        None
    );
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Ok(event) = events.recv().await {
            match event {
                Event::Delta(chunk) => text.push_str(&chunk),
                Event::Done => break,
                Event::Error(error) => panic!("{error}"),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(text, "你好".repeat(160));
    assert_eq!(
        history
            .lookup("hello", "deepseek-flash", "translate:v2")
            .unwrap(),
        Some(text)
    );
    server.await.unwrap();
}

#[tokio::test]
async fn partial_failure_is_neither_replayed_nor_cached() {
    let (l, c) = listener().await;
    let server = tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        request(&mut s).await;
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 9999\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n").await.unwrap();
        s.shutdown().await.unwrap();
        drop(s);
        assert!(
            tokio::time::timeout(Duration::from_millis(150), l.accept())
                .await
                .is_err()
        );
    });
    let directory = tempfile::tempdir().unwrap();
    let history = Arc::new(History::open(directory.path()).unwrap());
    let request = Request {
        source: "hello".into(),
        ..Request::default()
    };
    let version = request.cache_version().unwrap();
    let model = request.model.clone();
    let (tx, rx) = async_channel::unbounded();
    Service {
        history: Some(history.clone()),
    }
    .execute(c, request, tx)
    .await;
    let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(events.contains(&Event::Delta("partial".into())));
    assert!(matches!(events.last(), Some(Event::Error(_))));
    assert!(!events.contains(&Event::Done));
    assert_eq!(history.lookup("hello", &model, version).unwrap(), None);
    server.await.unwrap();
}

#[tokio::test]
async fn server_errors_have_bounded_retries_and_json_fallback_works() {
    let (l, c) = listener().await;
    let server = tokio::spawn(async move {
        for n in 0..3 {
            let (mut s, _) = l.accept().await.unwrap();
            request(&mut s).await;
            if n < 2 {
                respond(&mut s, "503 Service Unavailable", "application/json", "{}").await;
            } else {
                respond(&mut s, "200 OK", "application/json", r#"{"choices":[{"message":{"content":"成功","reasoning_content":"思考"}}],"usage":{"completion_tokens":2}}"#).await;
            }
        }
    });
    let (tx, rx) = async_channel::unbounded();
    assert_eq!(
        api::stream(&c, payload(), Duration::from_secs(2), &tx)
            .await
            .unwrap(),
        "成功"
    );
    let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(events.contains(&Event::Reasoning("思考".into())));
    assert!(events.iter().any(|e| matches!(e, Event::Usage(_))));
    server.await.unwrap();
}

#[tokio::test]
async fn initial_response_timeout_retries_only_once() {
    let (l, c) = listener().await;
    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut s, _) = l.accept().await.unwrap();
            request(&mut s).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(150), l.accept())
                .await
                .is_err()
        );
    });
    let (tx, _) = async_channel::unbounded();
    let error = api::stream(&c, payload(), Duration::from_millis(40), &tx)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("超时"));
    server.await.unwrap();
}

#[tokio::test]
async fn disabled_thinking_falls_back_when_provider_rejects_thinking_param() {
    let (l, c) = listener().await;
    let server = tokio::spawn(async move {
        for attempt in 0..2 {
            let (mut s, _) = l.accept().await.unwrap();
            let body = request(&mut s).await;
            assert_eq!(body.get("stream_options").is_some(), true);
            if attempt == 0 {
                assert_eq!(body["thinking"]["type"], "disabled");
                respond(
                    &mut s,
                    "400 Bad Request",
                    "application/json",
                    r#"{"error":{"message":"Unknown parameter: 'thinking'"}}"#,
                )
                .await;
            } else {
                assert!(body.get("thinking").is_none());
                respond(
                    &mut s,
                    "200 OK",
                    "application/json",
                    r#"{"choices":[{"message":{"content":"ok"}}]}"#,
                )
                .await;
            }
        }
    });
    let (tx, _rx) = async_channel::unbounded();
    assert_eq!(
        api::stream(&c, payload(), Duration::from_secs(2), &tx)
            .await
            .unwrap(),
        "ok"
    );
    server.await.unwrap();
}
