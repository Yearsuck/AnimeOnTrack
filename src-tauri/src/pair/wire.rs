//! What travels between two paired devices.
//!
//! A connection starts with [`MAGIC`] and one byte. [`PAIR`]: SPAKE2 turns the code both sides have
//! into a key, which protects a Noise channel where the host hands out the lasting key. [`SYNC`]:
//! the client says who it is and the channel is protected with that lasting key. The channel is
//! `NNpsk0`: without the key the first message is refused, and what was recorded stays unreadable
//! even if the key leaks later.
use super::{Key, PairError};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const MAGIC: &[u8; 5] = b"AOTP1";
pub const PAIR: u8 = 1;
pub const SYNC: u8 = 2;

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
/// Noise allows 65535 bytes a message, 16 of them for the seal.
const CHUNK: usize = 65_519;
/// The document of a library of thousands of shows is under 5 MB.
const LARGEST: usize = 32 * 1024 * 1024;

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Welcome {
    pub id: String,
    pub name: String,
    pub key: Key,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Is there anything new?
    Peek,
    Get,
    /// The document is the body.
    Put { if_match: Option<String> },
    /// This client does not want to be paired any more.
    Leave,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    /// `dirty`: the host has changes that are not in the document yet.
    State { etag: Option<String>, dirty: bool },
    /// The document is the body; without an etag there is none yet.
    Doc { etag: Option<String> },
    Stored { etag: String },
    Conflict,
    Failed { error: String },
    Bye,
}

pub async fn write_frame<S: Stream>(stream: &mut S, bytes: &[u8]) -> Result<(), PairError> {
    let len = u16::try_from(bytes.len()).map_err(|_| PairError::Other("frame too long".into()))?;
    let mut frame = Vec::with_capacity(bytes.len() + 2);
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(bytes);
    stream.write_all(&frame).await?;
    Ok(())
}

pub async fn read_frame<S: Stream>(stream: &mut S) -> Result<Vec<u8>, PairError> {
    let len = stream.read_u16().await?;
    let mut frame = vec![0u8; len as usize];
    stream.read_exact(&mut frame).await?;
    Ok(frame)
}

/// One side of the exchange that makes a key out of the code.
pub struct CodeExchange(Spake2<Ed25519Group>);

impl CodeExchange {
    pub fn start(code: &str, host: bool) -> (Self, Vec<u8>) {
        let code = Password::new(code.as_bytes());
        let (client_id, host_id) = (Identity::new(b"aot-client"), Identity::new(b"aot-host"));
        let (state, message) = if host {
            Spake2::<Ed25519Group>::start_b(&code, &client_id, &host_id)
        } else {
            Spake2::<Ed25519Group>::start_a(&code, &client_id, &host_id)
        };
        (CodeExchange(state), message)
    }

    /// Both sides get the same key only if they had the same code; nothing says so until the
    /// channel opens.
    pub fn finish(self, theirs: &[u8]) -> Result<Key, PairError> {
        let key = self.0.finish(theirs).map_err(|_| PairError::WrongCode)?;
        key.try_into().map_err(|_| PairError::WrongCode)
    }
}

/// An open, encrypted connection.
pub struct Channel<S> {
    stream: S,
    noise: snow::TransportState,
}

fn sealed(e: snow::Error) -> PairError {
    PairError::Other(format!("encrypted channel: {e}"))
}

impl<S: Stream> Channel<S> {
    /// `about` must be the same on both sides: it ties the channel to what was said in the clear.
    pub async fn open(mut stream: S, key: &Key, about: &[u8], host: bool) -> Result<Self, PairError> {
        let pattern = PATTERN.parse().map_err(sealed)?;
        let builder = snow::Builder::new(pattern).psk(0, key).prologue(about);
        let mut buffer = vec![0u8; 1024];
        let noise = if host {
            let mut shake = builder.build_responder().map_err(sealed)?;
            let first = read_frame(&mut stream).await?;
            shake.read_message(&first, &mut buffer).map_err(|_| PairError::WrongCode)?;
            let len = shake.write_message(&[], &mut buffer).map_err(sealed)?;
            write_frame(&mut stream, &buffer[..len]).await?;
            shake
        } else {
            let mut shake = builder.build_initiator().map_err(sealed)?;
            let len = shake.write_message(&[], &mut buffer).map_err(sealed)?;
            write_frame(&mut stream, &buffer[..len]).await?;
            let second = read_frame(&mut stream).await?;
            shake.read_message(&second, &mut buffer).map_err(|_| PairError::WrongCode)?;
            shake
        };
        Ok(Channel { stream, noise: noise.into_transport_mode().map_err(sealed)? })
    }

    /// `head` as a line of JSON, then `body` as it is.
    pub async fn send<T: Serialize>(&mut self, head: &T, body: &[u8]) -> Result<(), PairError> {
        let head = serde_json::to_vec(head).map_err(|e| PairError::Other(e.to_string()))?;
        let mut message = Vec::with_capacity(head.len() + body.len() + 5);
        message.extend_from_slice(&((head.len() + 1 + body.len()) as u32).to_be_bytes());
        message.extend_from_slice(&head);
        message.push(b'\n');
        message.extend_from_slice(body);
        let mut buffer = vec![0u8; u16::MAX as usize];
        for chunk in message.chunks(CHUNK) {
            let len = self.noise.write_message(chunk, &mut buffer).map_err(sealed)?;
            write_frame(&mut self.stream, &buffer[..len]).await?;
        }
        self.stream.flush().await?;
        Ok(())
    }

    pub async fn receive<T: DeserializeOwned>(&mut self) -> Result<(T, Vec<u8>), PairError> {
        let mut message = Vec::new();
        let mut buffer = vec![0u8; u16::MAX as usize];
        loop {
            let frame = read_frame(&mut self.stream).await?;
            let len = self.noise.read_message(&frame, &mut buffer).map_err(sealed)?;
            message.extend_from_slice(&buffer[..len]);
            let Some(size) = message.first_chunk::<4>().map(|s| u32::from_be_bytes(*s) as usize) else {
                return Err(PairError::Other("message without length".into()));
            };
            if size > LARGEST {
                return Err(PairError::Other("message too long".into()));
            }
            if message.len() >= size + 4 {
                break;
            }
        }
        let mut body = message.split_off(4);
        let line = body.iter().position(|b| *b == b'\n').ok_or_else(|| PairError::Other("message without head".into()))?;
        let head = serde_json::from_slice(&body[..line]).map_err(|e| PairError::Other(e.to_string()))?;
        body.drain(..=line);
        Ok((head, body))
    }
}
