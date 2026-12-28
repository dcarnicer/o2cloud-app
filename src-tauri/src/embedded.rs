//! The CLI inside the app, for iOS, which can't start `o2cloud` as a
//! program: `o2cloud_cli::Embedded` with the output read as a process's.

use std::io::Write;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncRead, ReadBuf};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// The two ends of what a run writes.
fn output() -> (Sink, Output) {
    let (tx, chunks) = unbounded_channel();
    let output = Output {
        chunks,
        chunk: Vec::new(),
        read: 0,
    };
    (Sink(tx), output)
}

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
#[cfg(target_os = "ios")]
pub fn start(args: Vec<String>) -> Result<(o2cloud_cli::Embedded, Output), String> {
    let (sink, output) = output();
    let run = o2cloud_cli::Embedded::start(args, Box::new(sink))
        .map_err(|e| format!("No se pudo iniciar el CLI de O2 Cloud: {e}"))?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    /// Read in pieces smaller and bigger than what was written, to its end.
    #[tokio::test]
    async fn the_output_is_read_whole_as_it_comes() {
        let (mut sink, mut output) = output();
        sink.write_all(b"{\"a\":").unwrap();
        let mut start = [0; 3];
        output.read_exact(&mut start).await.unwrap();
        assert_eq!(&start, b"{\"a");
        // An empty write isn't the end.
        sink.write_all(b"").unwrap();
        let writer = std::thread::spawn(move || {
            for n in 0..1000 {
                write!(sink, "{n},").unwrap();
            }
            sink.write_all("«ñ»}".as_bytes()).unwrap();
        });
        let mut rest = String::new();
        output.read_to_string(&mut rest).await.unwrap();
        writer.join().unwrap();
        assert!(
            rest.starts_with("\":0,1,2,") && rest.ends_with("998,999,«ñ»}"),
            "{rest}"
        );
    }

    #[test]
    fn a_run_nobody_reads_finds_a_closed_pipe() {
        let (mut sink, output) = output();
        drop(output);
        assert_eq!(
            sink.write(b"x").unwrap_err().kind(),
            std::io::ErrorKind::BrokenPipe
        );
    }

    #[test]
    fn the_login_cookies_go_as_options() {
        let line = with_login(
            vec!["login".into(), "--json".into()],
            &[
                ("O2CLOUD_JSESSIONID", "-abc"),
                ("O2CLOUD_VALIDATIONKEY", "k y"),
                ("O2CLOUD_CLIENT_SECRET", "no"),
            ],
        );
        assert_eq!(
            line,
            [
                "login",
                "--json",
                "--jsessionid=-abc",
                "--validationkey=k y"
            ]
        );
        assert_eq!(with_login(vec!["status".into()], &[]), ["status"]);
    }
}
