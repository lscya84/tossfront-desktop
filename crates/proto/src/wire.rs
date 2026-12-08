//! 줄 단위 JSON 프레이밍 / Newline-delimited JSON framing.
use anyhow::{anyhow, Result};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde::{de::DeserializeOwned, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::{Framed, LinesCodec, LinesCodecError};

use crate::MAX_FRAME;

pub type Lines<S> = Framed<S, LinesCodec>;

pub fn lines<S: AsyncRead + AsyncWrite>(io: S) -> Lines<S> {
    Framed::new(io, LinesCodec::new_with_max_length(MAX_FRAME))
}

pub async fn send<W, T>(w: &mut W, msg: &T) -> Result<()>
where
    W: Sink<String, Error = LinesCodecError> + Unpin,
    T: Serialize,
{
    w.send(serde_json::to_string(msg)?).await?;
    Ok(())
}

/// 연결이 닫히면 Ok(None) / Ok(None) when the peer closed the connection.
pub async fn recv<R, T>(r: &mut R) -> Result<Option<T>>
where
    R: Stream<Item = Result<String, LinesCodecError>> + Unpin,
    T: DeserializeOwned,
{
    match r.next().await {
        None => Ok(None),
        Some(Err(e)) => Err(anyhow!(e)),
        Some(Ok(line)) => Ok(Some(serde_json::from_str(&line)?)),
    }
}

/// 밀리초 단위 현재 시각 / Wall clock in milliseconds.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
