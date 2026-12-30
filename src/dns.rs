//! Small DNS-over-UDP TXT lookup used to verify custom bio domains.
//! It builds one recursive query and parses the answer without extra crates.

use std::net::SocketAddr;
use std::time::Duration;

const TYPE_TXT: u16 = 16;
const CLASS_IN: u16 = 1;
const QUERY_TIMEOUT: Duration = Duration::from_secs(4);

fn encode_name(name: &str) -> Result<Vec<u8>, String> {
    let trimmed = name.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 || !trimmed.is_ascii() {
        return Err("invalid DNS name".into());
    }
    let mut out = Vec::with_capacity(trimmed.len() + 2);
    for label in trimmed.split('.') {
        if label.is_empty()
            || label.len() > 63
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("invalid DNS name".into());
        }
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    Ok(out)
}

fn build_txt_query(id: u16, name: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(20 + name.len());
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&0x0100u16.to_be_bytes()); // standard query, recursion desired
    out.extend_from_slice(&1u16.to_be_bytes()); // one question
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    out.extend(encode_name(name)?);
    out.extend_from_slice(&TYPE_TXT.to_be_bytes());
    out.extend_from_slice(&CLASS_IN.to_be_bytes());
    Ok(out)
}

/// Read a (possibly compressed) name. Returns the name and the offset just
/// after the name in the original packet.
fn read_name(packet: &[u8], start: usize) -> Result<(String, usize), String> {
    let mut labels: Vec<String> = Vec::new();
    let mut pos = start;
    let mut after: Option<usize> = None;
    let mut jumps = 0usize;
    loop {
        let len = *packet.get(pos).ok_or("truncated DNS response")? as usize;
        if len == 0 {
            let next = pos + 1;
            return Ok((labels.join("."), after.unwrap_or(next)));
        }
        if len & 0xC0 == 0xC0 {
            let low = *packet.get(pos + 1).ok_or("truncated DNS response")? as usize;
            let target = ((len & 0x3F) << 8) | low;
            if after.is_none() {
                after = Some(pos + 2);
            }
            jumps += 1;
            if jumps > 20 || target >= packet.len() {
                return Err("invalid DNS response".into());
            }
            pos = target;
            continue;
        }
        if len & 0xC0 != 0 {
            return Err("invalid DNS response".into());
        }
        let end = pos + 1 + len;
        let label = packet.get(pos + 1..end).ok_or("truncated DNS response")?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        if labels.len() > 127 {
            return Err("invalid DNS response".into());
        }
        pos = end;
    }
}

fn parse_txt_rdata(data: &[u8]) -> Result<String, String> {
    let mut out = String::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let len = data[pos] as usize;
        let end = pos + 1 + len;
        let chunk = data.get(pos + 1..end).ok_or("invalid TXT record")?;
        out.push_str(&String::from_utf8_lossy(chunk));
        pos = end;
    }
    if pos != data.len() {
        return Err("invalid TXT record".into());
    }
    Ok(out)
}

/// Parse a DNS answer. `Ok(None)` means the packet belongs to another query
/// (wrong ID or a query, not a response) and should be ignored.
fn parse_txt_response(packet: &[u8], id: u16) -> Result<Option<Vec<String>>, String> {
    if packet.len() < 12 {
        return Err("truncated DNS response".into());
    }
    let resp_id = u16::from_be_bytes([packet[0], packet[1]]);
    if resp_id != id {
        return Ok(None);
    }
    let flags = u16::from_be_bytes([packet[2], packet[3]]);
    if flags & 0x8000 == 0 {
        return Ok(None);
    }
    let rcode = flags & 0x000F;
    if rcode == 3 {
        // NXDOMAIN: the name does not exist yet.
        return Ok(Some(Vec::new()));
    }
    if rcode != 0 {
        return Err(format!("DNS server returned error code {rcode}"));
    }
    if flags & 0x0200 != 0 {
        return Err("DNS answer was too large".into());
    }

    let qd = u16::from_be_bytes([packet[4], packet[5]]) as usize;
    let an = u16::from_be_bytes([packet[6], packet[7]]) as usize;
    let mut pos = 12usize;
    for _ in 0..qd {
        let (_, next) = read_name(packet, pos)?;
        pos = next
            .checked_add(4)
            .filter(|end| *end <= packet.len())
            .ok_or("truncated DNS response")?;
    }

    let mut records = Vec::new();
    for _ in 0..an {
        let (_, next) = read_name(packet, pos)?;
        pos = next;
        let head = packet
            .get(pos..pos + 10)
            .ok_or("truncated DNS response")?;
        let rtype = u16::from_be_bytes([head[0], head[1]]);
        let class = u16::from_be_bytes([head[2], head[3]]);
        let len = u16::from_be_bytes([head[8], head[9]]) as usize;
        pos += 10;
        let data = packet
            .get(pos..pos + len)
            .ok_or("truncated DNS response")?;
        pos += len;
        if rtype == TYPE_TXT && class == CLASS_IN {
            records.push(parse_txt_rdata(data)?);
        }
    }
    Ok(Some(records))
}

/// Look up TXT records for `name`, trying each resolver in turn.
pub async fn lookup_txt(resolvers: &[SocketAddr], name: &str) -> Result<Vec<String>, String> {
    if resolvers.is_empty() {
        return Err("no DNS resolver is configured".into());
    }
    let id: u16 = rand::random();
    let query = build_txt_query(id, name)?;
    let mut last_error = String::from("DNS lookup failed");

    for resolver in resolvers {
        let bind = if resolver.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        let socket = match tokio::net::UdpSocket::bind(bind).await {
            Ok(socket) => socket,
            Err(error) => {
                last_error = format!("could not open a DNS socket: {error}");
                continue;
            }
        };
        if let Err(error) = socket.connect(resolver).await {
            last_error = format!("could not reach DNS resolver: {error}");
            continue;
        }
        if let Err(error) = socket.send(&query).await {
            last_error = format!("could not send DNS query: {error}");
            continue;
        }
        let deadline = tokio::time::Instant::now() + QUERY_TIMEOUT;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                last_error = "DNS lookup timed out".into();
                break;
            }
            let mut buf = [0u8; 4096];
            match tokio::time::timeout(remaining, socket.recv(&mut buf)).await {
                Err(_) => {
                    last_error = "DNS lookup timed out".into();
                    break;
                }
                Ok(Err(error)) => {
                    last_error = format!("DNS lookup failed: {error}");
                    break;
                }
                Ok(Ok(len)) => match parse_txt_response(&buf[..len], id) {
                    Ok(Some(records)) => return Ok(records),
                    Ok(None) => continue,
                    Err(error) => {
                        last_error = error;
                        break;
                    }
                },
            }
        }
    }
    Err(last_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_name_plain(name: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for label in name.split('.') {
            out.push(label.len() as u8);
            out.extend_from_slice(label.as_bytes());
        }
        out.push(0);
        out
    }

    fn txt_answer(id: u16, name: &str, records: &[&[&str]]) -> Vec<u8> {
        let mut packet = Vec::new();
        packet.extend_from_slice(&id.to_be_bytes());
        packet.extend_from_slice(&0x8180u16.to_be_bytes());
        packet.extend_from_slice(&1u16.to_be_bytes());
        packet.extend_from_slice(&(records.len() as u16).to_be_bytes());
        packet.extend_from_slice(&[0, 0, 0, 0]);
        packet.extend_from_slice(&encode_name_plain(name));
        packet.extend_from_slice(&TYPE_TXT.to_be_bytes());
        packet.extend_from_slice(&CLASS_IN.to_be_bytes());
        for chunks in records {
            // Point back to the question name at offset 12.
            packet.extend_from_slice(&[0xC0, 12]);
            packet.extend_from_slice(&TYPE_TXT.to_be_bytes());
            packet.extend_from_slice(&CLASS_IN.to_be_bytes());
            packet.extend_from_slice(&[0, 0, 0, 60]);
            let rdata: Vec<u8> = chunks
                .iter()
                .flat_map(|chunk| {
                    let mut part = vec![chunk.len() as u8];
                    part.extend_from_slice(chunk.as_bytes());
                    part
                })
                .collect();
            packet.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
            packet.extend_from_slice(&rdata);
        }
        packet
    }

    #[test]
    fn builds_a_well_formed_txt_query() {
        let query = build_txt_query(0x1234, "_swoopd.links.example.com").unwrap();
        assert_eq!(&query[0..2], &[0x12, 0x34]);
        assert_eq!(&query[2..4], &[0x01, 0x00]);
        assert_eq!(&query[4..6], &[0x00, 0x01]);
        // QNAME starts at byte 12 and ends with a zero length label.
        let qname_end = 12 + 1 + 7 + 1 + 5 + 1 + 7 + 1 + 3 + 1;
        assert_eq!(&query[12..20], b"\x07_swoopd");
        assert_eq!(query[qname_end - 1], 0);
        assert_eq!(&query[qname_end..qname_end + 4], &[0x00, 16, 0x00, 1]);
    }

    #[test]
    fn rejects_bad_names() {
        assert!(build_txt_query(1, "").is_err());
        assert!(build_txt_query(1, "bad..example.com").is_err());
        assert!(build_txt_query(1, "sp ace.example.com").is_err());
    }

    #[test]
    fn parses_txt_records_with_compression_and_split_strings() {
        let id = 0xABCD;
        let packet = txt_answer(
            id,
            "_swoopd.links.example.com",
            &[&["swoopd-verify=", "abc123"], &["other=1"]],
        );
        let records = parse_txt_response(&packet, id).unwrap().unwrap();
        assert_eq!(records, vec!["swoopd-verify=abc123".to_string(), "other=1".to_string()]);
    }

    #[test]
    fn ignores_other_ids_and_handles_nxdomain() {
        let packet = txt_answer(1, "_swoopd.links.example.com", &[&["swoopd-verify=x"]]);
        assert!(parse_txt_response(&packet, 2).unwrap().is_none());

        let mut nx = txt_answer(1, "_swoopd.links.example.com", &[]);
        nx[2] = 0x81;
        nx[3] = 0x83;
        nx[7] = 0;
        assert_eq!(parse_txt_response(&nx, 1).unwrap(), Some(Vec::new()));
    }

    #[test]
    fn rejects_truncated_packets() {
        let packet = txt_answer(7, "_swoopd.links.example.com", &[&["swoopd-verify=x"]]);
        assert!(parse_txt_response(&packet[..packet.len() - 3], 7).is_err());
    }

    #[tokio::test]
    async fn lookup_without_resolvers_fails_cleanly() {
        let error = lookup_txt(&[], "_swoopd.example.com").await.unwrap_err();
        assert!(error.contains("resolver"));
    }
}
