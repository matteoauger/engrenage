//! Helpers shared by the two WebSocket route handlers: framing and
//! history chunking. No endpoint policy lives here.

use futures_util::SinkExt;
use serde::Serialize;

/// The sink half of a split WebSocket (see `futures_util::StreamExt::split`).
pub type WsSink =
    futures_util::stream::SplitSink<axum::extract::ws::WebSocket, axum::extract::ws::Message>;

/// Send one protocol message as a JSON text frame.
pub async fn send_text(sink: &mut WsSink, message: &impl Serialize) -> Result<(), axum::Error> {
    let json = serde_json::to_string(message).map_err(axum::Error::new)?;
    sink.send(axum::extract::ws::Message::Text(json.into()))
        .await
}

/// Splits `text` into chunks of at most `max` bytes, never splitting a
/// character: a chunk boundary inside a multibyte character would corrupt
/// it in the client's terminal.
///
/// `max` is a soft bound: when a multibyte character straddles the
/// boundary, the chunk is extended past it so the character stays whole —
/// a chunk can exceed `max` by up to three bytes (the tail of one UTF-8
/// character). Callers must not rely on it as a hard cap.
pub fn chunk_text(text: &str, max: usize) -> Vec<&str> {
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + max).min(text.len());
        while end < text.len() && !text.is_char_boundary(end) {
            end += 1;
        }
        chunks.push(&text[start..end]);
        start = end;
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_text_should_not_split_characters() {
        let text = "é".repeat(70_000); // 2 bytes per char
        let chunks = chunk_text(&text, 64 * 1024);
        assert!(chunks.iter().all(|c| c.len() <= 64 * 1024 + 2));
        let joined: String = chunks.concat();
        assert_eq!(joined, text);
    }
}
