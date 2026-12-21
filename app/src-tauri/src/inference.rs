//! Cancellable loopback SSE. Dropping the request also interrupts a wait for HTTP headers.
use serde_json::Value;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub async fn receive(
    port: u16,
    body: String,
    cancel: &AtomicBool,
    stall: Duration,
    mut event: impl FnMut(&Value) -> Result<(), String>,
) -> Result<(), String> {
    let last = Cell::new(Instant::now());
    let request = async {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build().map_err(|e| e.to_string())?;
        let mut response = client.post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .header("Content-Type", "application/json").body(body).send().await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("llama.cpp request failed: {e}"))?;
        let mut line = Vec::new();
        let mut finished = false;
        let mut processed = None;
        let mut predicted = 0;
        while let Some(chunk) = response.chunk().await.map_err(|e| format!("model stream interrupted: {e}"))? {
            for part in chunk.split_inclusive(|&b| b == b'\n') {
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".into());
                }
                line.extend_from_slice(part);
                if !line.ends_with(b"\n") {
                    continue;
                }
                let bytes = std::mem::take(&mut line);
                let Some(data) = bytes.strip_prefix(b"data:") else { continue };
                if data.trim_ascii() == b"[DONE]" {
                    return if finished { Ok(()) } else { Err("model stopped without a finish reason".into()) };
                }
                let v: Value = serde_json::from_slice(data).map_err(|e| format!("invalid model stream: {e}"))?;
                if !v["error"].is_null() {
                    return Err(v["error"]["message"].as_str().unwrap_or("model stream failed").into());
                }
                let ch = &v["choices"][0];
                let d = &ch["delta"];
                let p = v["prompt_progress"]["processed"].as_u64();
                let n = v["timings"]["predicted_n"].as_u64().unwrap_or(0);
                // Empty role frames and keep-alives cannot keep a wedged model alive.
                if p > processed || n > predicted || ["content", "reasoning_content"].iter()
                    .any(|&k| d[k].as_str().is_some_and(|s| !s.is_empty()))
                    || d["tool_calls"].as_array().is_some_and(|calls| !calls.is_empty())
                {
                    last.set(Instant::now());
                    processed = processed.max(p);
                    predicted = predicted.max(n);
                }
                finished |= ch["finish_reason"].is_string();
                event(&v)?;
            }
        }
        Err("model connection closed before the reply finished".into())
    };
    let mut request = std::pin::pin!(request);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".into());
        }
        if last.get().elapsed() >= stall {
            return Err(format!("no model progress for {} seconds. Try a shorter context or reload the model", stall.as_secs()));
        }
        if let Ok(result) = tokio::time::timeout(Duration::from_millis(150), &mut request).await {
            return result;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    fn server(reply: &'static str, linger: bool) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = s.read(&mut [0; 8192]);
            if !reply.is_empty() {
                write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{reply}").unwrap();
            }
            if linger {
                std::thread::sleep(Duration::from_secs(3));
            }
        });
        port
    }

    #[test]
    fn stop_interrupts_headers_and_idle_streams_expire() {
        let flag = Arc::new(AtomicBool::new(false));
        let stop = flag.clone();
        let port = server("", true);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            stop.store(true, Ordering::SeqCst);
        });
        let start = Instant::now();
        let result = tauri::async_runtime::block_on(receive(port, "{}".into(), &flag, Duration::from_secs(30), |_| Ok(())));
        assert_eq!(result.unwrap_err(), "cancelled");
        assert!(start.elapsed() < Duration::from_secs(2));
        let port = server("data: {\"prompt_progress\":{\"processed\":3}}\n\n", true);
        let err = tauri::async_runtime::block_on(receive(port, "{}".into(), &AtomicBool::new(false), Duration::from_millis(250), |_| Ok(()))).unwrap_err();
        assert!(err.contains("no model progress"));
    }

    #[test]
    #[ignore] // Run with ORBEM_TEST_PORT set to a dedicated local llama-server.
    fn live_inference_progress() {
        let port = std::env::var("ORBEM_TEST_PORT").unwrap().parse().unwrap();
        let body = serde_json::json!({
            "messages":[{"role":"user","content":format!("Repeat the last word. {}", "The sky is blue. ".repeat(200))}],
            "stream":true, "return_progress":true, "timings_per_token":true, "max_tokens":8,
            "stream_options":{"include_usage":true}, "temperature":0,
            "chat_template_kwargs":{"enable_thinking":false}
        });
        let (mut prompt, mut generated, mut total) = (0, 0, 0);
        tauri::async_runtime::block_on(receive(port, body.to_string(), &AtomicBool::new(false), Duration::from_secs(60), |v| {
            prompt = prompt.max(v["prompt_progress"]["processed"].as_u64().unwrap_or(0));
            generated = generated.max(v["timings"]["predicted_n"].as_u64().unwrap_or(0));
            total = v["usage"]["completion_tokens"].as_u64().unwrap_or(total);
            Ok(())
        })).unwrap();
        assert!(prompt > 0 && generated > 0 && (1..=8).contains(&total));
        println!("Prompt tokens {prompt}, generated {generated}, final usage {total}");
    }

    #[test]
    fn usage_is_read_after_finish_and_broken_streams_fail() {
        let flag = AtomicBool::new(false);
        let mut usage = 0;
        let port = server("data: {\"choices\":[{\"finish_reason\":\"stop\"}]}\r\n\r\ndata: {\"usage\":{\"completion_tokens\":34}}\n\ndata: [DONE]\n\n", false);
        tauri::async_runtime::block_on(receive(port, "{}".into(), &flag, Duration::from_secs(5), |v| {
            usage = v["usage"]["completion_tokens"].as_u64().unwrap_or(usage);
            Ok(())
        })).unwrap();
        assert_eq!(usage, 34);
        for reply in ["data: [DONE]\n\n", "data: {}\n\n", "data: malformed\n\n"] {
            assert!(tauri::async_runtime::block_on(receive(server(reply, false), "{}".into(), &flag, Duration::from_secs(5), |_| Ok(()))).is_err());
        }
    }
}
