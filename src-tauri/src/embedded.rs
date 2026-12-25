//! The CLI inside the app, for iOS, which can't start `o2cloud` as a
//! program: `o2cloud_cli::Embedded` with the output read as a process's.

use std::io::Write;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncRead, ReadBuf};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Where a run writes its output.
struct Sink(UnboundedSender<Vec<u8>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        // Nobody reads it any more: as a closed pipe.
        self.0
            .send(buf.to_vec())
            .map_err(|_| std::io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What a run writes, as it comes; its end once the run ends.
pub struct Output {
    chunks: UnboundedReceiver<Vec<u8>>,
    chunk: Vec<u8>,
    read: usize,
}

impl AsyncRead for Output {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        while self.read == self.chunk.len() {
            match ready!(self.chunks.poll_recv(cx)) {
                Some(chunk) => {
                    self.chunk = chunk;
                    self.read = 0;
                }
                None => return Poll::Ready(Ok(())),
            }
        }
        let n = buf.remaining().min(self.chunk.len() - self.read);
        buf.put_slice(&self.chunk[self.read..self.read + n]);
        self.read += n;
        Poll::Ready(Ok(()))
    }
}

/// Start the CLI with `args`. Dropping the run stops it.
pub fn start(args: Vec<String>) -> Result<(o2cloud_cli::Embedded, Output), String> {
    let (tx, chunks) = unbounded_channel();
    let run = o2cloud_cli::Embedded::start(args, Box::new(Sink(tx)))
        .map_err(|e| format!("No se pudo iniciar el CLI de O2 Cloud: {e}"))?;
    let output = Output {
        chunks,
        chunk: Vec::new(),
        read: 0,
    };
    Ok((run, output))
}

/// `args` with the login's cookies, which a process gets in its
/// environment: here the command line isn't seen by anyone else.
pub fn with_login(mut args: Vec<String>, env: &[(&str, &str)]) -> Vec<String> {
    for (name, value) in env {
        let flag = match *name {
            "O2CLOUD_JSESSIONID" => "--jsessionid",
            "O2CLOUD_VALIDATIONKEY" => "--validationkey",
            _ => continue,
        };
        args.push(format!("{flag}={value}"));
    }
    args
}
