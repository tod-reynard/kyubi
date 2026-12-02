// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The SOCKS bridge: one accepted connection, driven through the verified
//! `kyubi_socks` handshake
//! ([privacy-and-security.md, The SOCKS5 subset](../../docs/privacy-and-security.md#the-socks5-subset)).
//!
//! What the `kyubi-socks` ledger entry leaves to this code, and how it is
//! done here:
//!
//! - it reads exactly [`Handshake::need`] bytes before each `feed`;
//! - it writes each step's bytes, and flushes, before it reads on or closes;
//! - every `feed` gets the helper's one [`CredentialMap`], locked only for
//!   the call, never across an await;
//! - the [`Authorized`] token goes by value to [`Opener::open`], the only
//!   place a stream is opened;
//! - the opener turns a `Host` into an arti address without resolving it
//!   (`crate::tor`).
//!
//! The read deadline, the per-slot connection cap and the order of the awaits
//! are EX-4 (async control flow). The bridge is generic over the stream and
//! the opener, so its tests run over in-memory pipes with a fake opener and
//! never reach the Tor network.

use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use kyubi_socks::creds::CredentialMap;
use kyubi_socks::handshake::{Authorized, ConnectOutcome, Handshake, Step, connect_reply};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, watch};

/// How long each read of the handshake may take
/// ([privacy-and-security.md](../../docs/privacy-and-security.md#the-socks5-subset)).
pub(crate) const PHASE_DEADLINE: Duration = Duration::from_secs(10);

/// A stream an [`Opener`] opened for one token, with what ties it to its
/// slot: the slot's close signal and a place in its connection cap.
pub(crate) struct Opened<S> {
    /// The stream to the destination.
    pub(crate) stream: S,
    /// Becomes `true` when the slot is removed; the relay then ends.
    pub(crate) closed: watch::Receiver<bool>,
    /// Held for the life of the relay.
    pub(crate) permit: OwnedSemaphorePermit,
}

/// Opens the stream an [`Authorized`] token names, through its slot's
/// client.
pub(crate) trait Opener: Send + Sync {
    /// The stream type.
    type Stream: AsyncRead + AsyncWrite + Unpin + Send;

    /// Opens the stream, or says how it failed.
    fn open(
        &self,
        grant: Authorized,
    ) -> impl Future<Output = Result<Opened<Self::Stream>, ConnectOutcome>> + Send;
}

/// How a connection ended, for the helper's log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Served {
    /// The handshake refused the client, with its reply written.
    Refused,
    /// The client stopped, sent too little or too slowly, or the pipe broke.
    Dropped,
    /// The opener could not open the stream.
    Failed,
    /// The stream was opened and relayed until one side ended.
    Relayed,
    /// The stream was opened and its slot was removed while it ran.
    SlotRemoved,
}

/// Serves one accepted connection to its end.
pub(crate) async fn serve<C, O>(mut conn: C, map: &Mutex<CredentialMap>, opener: &O) -> Served
where
    C: AsyncRead + AsyncWrite + Unpin + Send,
    O: Opener,
{
    let mut handshake = Handshake::new();
    loop {
        let mut buf = vec![0u8; usize::from(handshake.need())];
        match tokio::time::timeout(PHASE_DEADLINE, conn.read_exact(&mut buf)).await {
            Ok(Ok(_)) => {}
            Ok(Err(_)) | Err(_) => return Served::Dropped,
        }
        // The map is locked for the synchronous feed only.
        let step = {
            let mut creds = map.lock().unwrap();
            handshake.feed(&buf, &mut creds)
        };
        match step {
            Step::Need(_) => {}
            Step::Reply(bytes) => {
                if write_all(&mut conn, &bytes).await.is_err() {
                    return Served::Dropped;
                }
            }
            Step::Close(bytes) => {
                if !bytes.is_empty() {
                    let _written = write_all(&mut conn, &bytes).await;
                }
                let _shut = conn.shutdown().await;
                return Served::Refused;
            }
            Step::Connect(grant) => return connect(conn, grant, opener).await,
        }
    }
}

/// Opens the stream, writes the reply, and relays.
async fn connect<C, O>(mut conn: C, grant: Authorized, opener: &O) -> Served
where
    C: AsyncRead + AsyncWrite + Unpin + Send,
    O: Opener,
{
    let mut opened = match opener.open(grant).await {
        Ok(opened) => opened,
        Err(outcome) => {
            let _written = write_all(&mut conn, &connect_reply(outcome)).await;
            let _shut = conn.shutdown().await;
            return Served::Failed;
        }
    };
    if write_all(&mut conn, &connect_reply(ConnectOutcome::Connected))
        .await
        .is_err()
    {
        return Served::Dropped;
    }
    let _permit = opened.permit;
    if *opened.closed.borrow() {
        return Served::SlotRemoved;
    }
    // tokio's copy flushes whenever its reader has nothing ready, which
    // pushes out what arti buffers in its stream.
    tokio::select! {
        _copied = tokio::io::copy_bidirectional(&mut conn, &mut opened.stream) => Served::Relayed,
        _changed = opened.closed.wait_for(|closed| *closed) => Served::SlotRemoved,
    }
}

async fn write_all<C: AsyncWrite + Unpin>(conn: &mut C, bytes: &[u8]) -> std::io::Result<()> {
    conn.write_all(bytes).await?;
    conn.flush().await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kyubi_socks::creds::{Credential, Slot, SlotKind};
    use kyubi_socks::host::Host;
    use tokio::io::DuplexStream;
    use tokio::sync::Semaphore;

    use super::*;

    /// A fake opener: answers with a fixed outcome, or with an in-memory
    /// echo stream, and records what it was asked for.
    struct Fake {
        outcome: Option<ConnectOutcome>,
        asked: Mutex<Vec<(u64, Vec<u8>, u16)>>,
        closed: watch::Sender<bool>,
        cap: Arc<Semaphore>,
    }

    impl Fake {
        fn new(outcome: Option<ConnectOutcome>) -> Self {
            Self {
                outcome,
                asked: Mutex::new(Vec::new()),
                closed: watch::channel(false).0,
                cap: Arc::new(Semaphore::new(4)),
            }
        }
    }

    impl Opener for Fake {
        type Stream = DuplexStream;

        fn open(
            &self,
            grant: Authorized,
        ) -> impl Future<Output = Result<Opened<DuplexStream>, ConnectOutcome>> + Send {
            std::future::ready(self.open_now(grant))
        }
    }

    impl Fake {
        #[expect(
            clippy::needless_pass_by_value,
            reason = "the token is consumed, as the real opener consumes it"
        )]
        fn open_now(&self, grant: Authorized) -> Result<Opened<DuplexStream>, ConnectOutcome> {
            let host = match grant.host() {
                Host::Domain(name) => name.clone(),
                Host::V4(a) => a.to_vec(),
                Host::V6(a) => a.to_vec(),
            };
            if let Ok(mut asked) = self.asked.lock() {
                asked.push((grant.slot().id, host, grant.port()));
            }
            if let Some(outcome) = self.outcome {
                return Err(outcome);
            }
            let (ours, theirs) = tokio::io::duplex(1024);
            tokio::spawn(async move {
                let (mut r, mut w) = tokio::io::split(theirs);
                let _echo = tokio::io::copy(&mut r, &mut w).await;
            });
            Ok(Opened {
                stream: ours,
                closed: self.closed.subscribe(),
                permit: Arc::clone(&self.cap)
                    .try_acquire_owned()
                    .map_err(|_full| ConnectOutcome::Failed)?,
            })
        }
    }

    fn map() -> Mutex<CredentialMap> {
        let cred = Credential {
            username: b"user".to_vec(),
            password: b"pass".to_vec(),
            slot: Slot {
                id: 42,
                kind: SlotKind::Account,
            },
        };
        let Ok(map) = CredentialMap::new(&[cred]) else {
            panic!("a valid map");
        };
        Mutex::new(map)
    }

    fn len(bytes: &[u8]) -> u8 {
        u8::try_from(bytes.len()).expect("a short test field")
    }

    fn request(user: &[u8], pass: &[u8], host: &[u8], port: u16) -> Vec<u8> {
        let mut out = vec![5, 1, 2, 1, len(user)];
        out.extend_from_slice(user);
        out.push(len(pass));
        out.extend_from_slice(pass);
        out.extend_from_slice(&[5, 1, 0, 3, len(host)]);
        out.extend_from_slice(host);
        out.extend_from_slice(&port.to_be_bytes());
        out
    }

    async fn run(input: Vec<u8>, opener: &Fake) -> (Served, Vec<u8>) {
        let (client, server) = tokio::io::duplex(4096);
        let map = map();
        let (mut cr, mut cw) = tokio::io::split(client);
        cw.write_all(&input).await.unwrap();
        let served = serve(server, &map, opener).await;
        drop(cw);
        let mut out = Vec::new();
        let _read = cr.read_to_end(&mut out).await;
        (served, out)
    }

    #[tokio::test]
    async fn a_registered_pair_reaches_the_opener_with_its_host() {
        let opener = Fake::new(Some(ConnectOutcome::HostUnreachable));
        let (served, out) = run(request(b"user", b"pass", b"hs.test", 8448), &opener).await;
        assert_eq!(served, Served::Failed);
        assert_eq!(
            out,
            [&[5u8, 2][..], &[1, 0], &[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]].concat()
        );
        assert_eq!(
            *opener.asked.lock().unwrap(),
            vec![(42, b"hs.test".to_vec(), 8448)]
        );
    }

    #[tokio::test]
    async fn an_unknown_pair_never_reaches_the_opener() {
        let opener = Fake::new(None);
        let (served, out) = run(request(b"user", b"nope", b"hs.test", 80), &opener).await;
        assert_eq!(served, Served::Refused);
        assert_eq!(out, [5, 2, 1, 1]);
        assert!(opener.asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn no_authentication_is_refused() {
        let opener = Fake::new(None);
        let (served, out) = run(vec![5, 1, 0], &opener).await;
        assert_eq!(served, Served::Refused);
        assert_eq!(out, [5, 0xFF]);
    }

    // The paused clock runs the ten-second deadline out at once.
    #[tokio::test(start_paused = true)]
    async fn a_short_handshake_is_dropped() {
        let opener = Fake::new(None);
        let (served, _out) = run(vec![5, 1], &opener).await;
        assert_eq!(served, Served::Dropped);
    }

    #[tokio::test]
    async fn an_opened_stream_relays_until_its_slot_is_removed() {
        let opener = Arc::new(Fake::new(None));
        let (client, server) = tokio::io::duplex(4096);
        let map = Arc::new(map());
        let task = {
            let opener = Arc::clone(&opener);
            let map = Arc::clone(&map);
            tokio::spawn(async move { serve(server, &map, opener.as_ref()).await })
        };
        let (mut cr, mut cw) = tokio::io::split(client);
        cw.write_all(&request(b"user", b"pass", b"hs.test", 80))
            .await
            .unwrap();
        let mut replies = [0u8; 14];
        cr.read_exact(&mut replies).await.unwrap();
        assert_eq!(&replies[4..6], &[5, 0]);
        cw.write_all(b"ping").await.unwrap();
        let mut echo = [0u8; 4];
        cr.read_exact(&mut echo).await.unwrap();
        assert_eq!(&echo, b"ping");
        opener.closed.send_replace(true);
        assert_eq!(task.await.unwrap(), Served::SlotRemoved);
    }
}
