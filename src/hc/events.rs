//! Plain JSON-RPC subscription transport for ordered hc terminal events.

use super::{HcClient, HcError};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub struct HcEvents {
    reader: BufReader<UnixStream>,
    partial: Vec<u8>,
}

impl HcClient {
    /// Subscribe and return the initial snapshot separately from subsequent events.
    pub fn subscribe_events(
        &self,
        labels: Value,
        timeout: Duration,
    ) -> Result<(Value, HcEvents), HcError> {
        let mut stream = UnixStream::connect(self.socket()).map_err(HcError::Connect)?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(HcError::Connect)?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(HcError::Connect)?;
        let request = json!({
            "jsonrpc":"2.0","id":1,"method":"events.subscribe","params":{"labels":labels}
        });
        writeln!(stream, "{request}").map_err(HcError::Submission)?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).map_err(HcError::Response)?;
        let mut response: Value =
            serde_json::from_str(&line).map_err(|error| HcError::Protocol(error.to_string()))?;
        if response["jsonrpc"] != "2.0" || response["id"] != 1 {
            return Err(HcError::Protocol("unexpected subscription reply".into()));
        }
        if !response["error"].is_null() {
            return Err(HcError::Remote(response["error"].take()));
        }
        let snapshot = response["result"].take();
        if !snapshot["terminals"].is_array() || !snapshot["seq"].is_u64() {
            return Err(HcError::Protocol("missing subscription snapshot".into()));
        }
        reader
            .get_ref()
            .set_nonblocking(true)
            .map_err(HcError::Connect)?;
        Ok((
            snapshot,
            HcEvents {
                reader,
                partial: Vec::new(),
            },
        ))
    }
}

impl HcEvents {
    /// Return all currently queued notifications, preserving wire order.
    /// A `missed` notification denotes a gap in the history.
    pub fn drain(&mut self) -> Result<Vec<Value>, HcError> {
        let mut bytes = [0; 8192];
        let mut messages = Vec::new();
        for _ in 0..64 {
            let count = match self.reader.read(&mut bytes) {
                Ok(0) => return Err(HcError::Protocol("event stream disconnected".into())),
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(HcError::Response(error)),
            };
            for part in bytes[..count].split_inclusive(|byte| *byte == b'\n') {
                self.partial.extend_from_slice(part);
                if part.ends_with(b"\n") {
                    let event = serde_json::from_slice(&self.partial)
                        .map_err(|error| HcError::Protocol(error.to_string()))?;
                    messages.push(event);
                    self.partial.clear();
                }
            }
        }
        Ok(messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_stream_retains_partial_lines_and_reports_gaps() {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let mut events = HcEvents {
            reader: BufReader::new(reader),
            partial: Vec::new(),
        };
        writer.write_all(br#"{"method":"ev"#).unwrap();
        assert!(events.drain().unwrap().is_empty());
        writer
            .write_all(b"ent\",\"params\":{\"seq\":2}}\n{\"method\":\"missed\"}\n")
            .unwrap();
        let batch = events.drain().unwrap();
        assert_eq!(batch[0]["params"]["seq"], 2);
        assert_eq!(batch[1]["method"], "missed");
        drop(writer);
        assert!(events.drain().is_err());
    }
}
