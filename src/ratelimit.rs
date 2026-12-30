use axum::http::{HeaderMap, HeaderValue};
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Attempts allowed per IP address in one window.
pub const LOGIN_ATTEMPTS: usize = 5;
pub const REGISTER_ATTEMPTS: usize = 5;
pub const PASSWORD_ATTEMPTS: usize = 5;
pub const SETUP_ATTEMPTS: usize = 10;
pub const UNLOCK_ATTEMPTS: usize = 10;
pub const UPLOAD_ATTEMPTS: usize = 60;
/// Email-sending actions (password reset requests, verification resends).
pub const EMAIL_ATTEMPTS: usize = 3;
/// Attempts to use a reset or verification token, or check a domain record.
pub const TOKEN_ATTEMPTS: usize = 10;
/// Broad request ceiling per IP address, so no single client can flood the API.
pub const GLOBAL_ATTEMPTS: usize = 600;
/// Failed sign-ins allowed per account name, across all addresses. Slows a
/// distributed guessing attack that stays under the per-IP login limit.
pub const ACCOUNT_LOGIN_ATTEMPTS: usize = 20;
/// Uploads allowed per account in a short window.
pub const USER_UPLOAD_ATTEMPTS: usize = 60;

/// Length of the rate limit window.
pub const ATTEMPT_WINDOW: Duration = Duration::from_secs(60);
pub const ACCOUNT_LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);
/// Longer window for email and token actions (15 minutes).
pub const EMAIL_WINDOW: Duration = Duration::from_secs(900);
pub const USER_UPLOAD_WINDOW: Duration = Duration::from_secs(5 * 60);

/// Maximum number of addresses tracked per limiter. Stale entries are dropped
/// when the map is full, so memory stays bounded if many addresses hit the server.
const MAX_TRACKED_CLIENTS: usize = 4096;

/// Sliding-window attempt counter for one kind of request, keyed by client IP.
pub struct RateLimiter {
    limit: usize,
    window: Duration,
    attempts: Mutex<HashMap<IpAddr, VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn new(limit: usize, window: Duration) -> Self {
        Self {
            limit,
            window,
            attempts: Mutex::new(HashMap::new()),
        }
    }

    /// Records an attempt for `ip`. Returns `Err(wait)` when the address has
    /// already used all attempts in the window; `wait` is the time until the
    /// oldest attempt expires and a new one is allowed.
    pub fn check(&self, ip: IpAddr) -> Result<(), Duration> {
        self.check_at(ip, Instant::now())
    }

    fn check_at(&self, ip: IpAddr, now: Instant) -> Result<(), Duration> {
        let mut map = self
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if map.len() >= MAX_TRACKED_CLIENTS {
            map.retain(|_, times| {
                times
                    .back()
                    .is_some_and(|last| now.duration_since(*last) < self.window)
            });
            if map.len() >= MAX_TRACKED_CLIENTS {
                map.clear();
            }
        }
        let times = map.entry(ip).or_default();
        while times
            .front()
            .is_some_and(|first| now.duration_since(*first) >= self.window)
        {
            times.pop_front();
        }
        if times.len() >= self.limit {
            let oldest = times.front().copied().unwrap_or(now);
            return Err((oldest + self.window).saturating_duration_since(now));
        }
        times.push_back(now);
        Ok(())
    }

    /// Forgets past attempts for `ip`, called after a correct password.
    pub fn clear(&self, ip: IpAddr) {
        let mut map = self
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        map.remove(&ip);
    }
}

/// Sliding-window attempt counter keyed by a string, for example a lowercased
/// account name or a user id. The number of tracked keys stays bounded.
pub struct KeyedLimiter {
    limit: usize,
    window: Duration,
    attempts: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl KeyedLimiter {
    pub fn new(limit: usize, window: Duration) -> Self {
        Self {
            limit,
            window,
            attempts: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, key: &str) -> Result<(), Duration> {
        self.check_at(key, Instant::now())
    }

    fn check_at(&self, key: &str, now: Instant) -> Result<(), Duration> {
        let mut map = self
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if map.len() >= MAX_TRACKED_CLIENTS && !map.contains_key(key) {
            map.retain(|_, times| {
                times
                    .back()
                    .is_some_and(|last| now.duration_since(*last) < self.window)
            });
            if map.len() >= MAX_TRACKED_CLIENTS {
                map.clear();
            }
        }
        let times = map.entry(key.to_string()).or_default();
        while times
            .front()
            .is_some_and(|first| now.duration_since(*first) >= self.window)
        {
            times.pop_front();
        }
        if times.len() >= self.limit {
            let oldest = times.front().copied().unwrap_or(now);
            return Err((oldest + self.window).saturating_duration_since(now));
        }
        times.push_back(now);
        Ok(())
    }

    pub fn clear(&self, key: &str) {
        let mut map = self
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        map.remove(key);
    }
}

/// Whole seconds to wait, used for the `Retry-After` header (at least one).
pub fn retry_after_secs(wait: Duration) -> u64 {
    let millis = wait.as_millis().min(u128::from(u64::MAX)) as u64;
    millis.div_ceil(1000).max(1)
}

/// `Retry-After` header value for a wait of `seconds` (at least one).
pub fn retry_after_header(seconds: u64) -> HeaderValue {
    HeaderValue::from_str(&seconds.max(1).to_string())
        .unwrap_or_else(|_| HeaderValue::from_static("60"))
}

/// Proxy addresses that may supply `X-Forwarded-For` and `X-Real-IP`.
/// Parsed from `TRUSTED_PROXIES`: comma-separated IP addresses or CIDR ranges.
#[derive(Debug, Clone, Default)]
pub struct TrustedProxies {
    rules: Vec<IpRule>,
}

#[derive(Debug, Clone)]
enum IpRule {
    V4 { network: u32, mask: u32 },
    V6 { network: u128, mask: u128 },
}

impl TrustedProxies {
    /// Default policy: trust only proxies on the loopback interface.
    pub fn loopback() -> Self {
        Self::parse("127.0.0.0/8,::1").expect("loopback ranges are valid")
    }

    pub fn parse(input: &str) -> Result<Self, String> {
        let mut rules = Vec::new();
        for raw in input.split(',') {
            let entry = raw.trim();
            if !entry.is_empty() {
                rules.push(IpRule::parse(entry)?);
            }
        }
        Ok(Self { rules })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = canonical(ip);
        self.rules.iter().any(|rule| rule.contains(ip))
    }
}

impl IpRule {
    fn parse(entry: &str) -> Result<Self, String> {
        let (address_part, prefix_part) = match entry.split_once('/') {
            Some((address, prefix)) => (address.trim(), Some(prefix.trim())),
            None => (entry, None),
        };
        let address: IpAddr = address_part
            .parse()
            .map_err(|_| format!("\"{entry}\" is not an IP address or CIDR range"))?;
        match canonical(address) {
            IpAddr::V4(v4) => {
                let prefix = parse_prefix(entry, prefix_part, 32)?;
                let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
                Ok(Self::V4 {
                    network: u32::from(v4) & mask,
                    mask,
                })
            }
            IpAddr::V6(v6) => {
                let prefix = parse_prefix(entry, prefix_part, 128)?;
                let mask = if prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - prefix)
                };
                Ok(Self::V6 {
                    network: u128::from(v6) & mask,
                    mask,
                })
            }
        }
    }

    fn contains(&self, ip: IpAddr) -> bool {
        match (self, ip) {
            (Self::V4 { network, mask }, IpAddr::V4(v4)) => (u32::from(v4) & mask) == *network,
            (Self::V6 { network, mask }, IpAddr::V6(v6)) => (u128::from(v6) & mask) == *network,
            _ => false,
        }
    }
}

fn parse_prefix(entry: &str, raw: Option<&str>, max: u32) -> Result<u32, String> {
    let prefix = match raw {
        Some(text) => text
            .parse::<u32>()
            .map_err(|_| format!("\"{entry}\" has an invalid prefix length"))?,
        None => max,
    };
    if prefix > max {
        return Err(format!("\"{entry}\" has a prefix length above {max}"));
    }
    Ok(prefix)
}

/// Client address for rate limiting. Forwarded headers are used only when the
/// TCP peer is listed in `trusted` (loopback addresses by default). All
/// `X-Forwarded-For` values are read from right to left and the first address
/// that is not itself a trusted proxy wins, then `X-Real-IP` is tried.
pub fn client_ip(headers: &HeaderMap, peer: IpAddr, trusted: &TrustedProxies) -> IpAddr {
    let peer = canonical(peer);
    if !trusted.contains(peer) {
        return peer;
    }
    let forwarded: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect();
    for line in forwarded.iter().rev() {
        for part in line.split(',').rev() {
            let Ok(ip) = part.trim().parse::<IpAddr>() else {
                continue;
            };
            let ip = canonical(ip);
            if !trusted.contains(ip) {
                return ip;
            }
        }
    }
    if let Some(ip) = headers
        .get("x-real-ip")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<IpAddr>().ok())
    {
        let ip = canonical(ip);
        if !trusted.contains(ip) {
            return ip;
        }
    }
    peer
}

fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
        other => other,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    const WINDOW: Duration = Duration::from_secs(60);

    fn ip(last: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, last))
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(*name, HeaderValue::from_static(value));
        }
        map
    }

    // ---- sliding window and clear ----

    #[test]
    fn window_allows_limit_then_blocks_until_oldest_expires() {
        let limiter = RateLimiter::new(3, WINDOW);
        let start = Instant::now();
        let client = ip(1);

        for _ in 0..3 {
            assert_eq!(limiter.check_at(client, start), Ok(()));
        }
        assert_eq!(limiter.check_at(client, start), Err(WINDOW));

        let almost = start + WINDOW - Duration::from_millis(1);
        assert_eq!(
            limiter.check_at(client, almost),
            Err(Duration::from_millis(1))
        );

        assert_eq!(limiter.check_at(client, start + WINDOW), Ok(()));
    }

    #[test]
    fn window_slides_as_each_attempt_expires() {
        let limiter = RateLimiter::new(2, Duration::from_secs(10));
        let start = Instant::now();
        let client = ip(2);

        assert_eq!(limiter.check_at(client, start), Ok(()));
        assert_eq!(
            limiter.check_at(client, start + Duration::from_secs(4)),
            Ok(())
        );
        assert_eq!(
            limiter.check_at(client, start + Duration::from_secs(9)),
            Err(Duration::from_secs(1))
        );
        assert_eq!(
            limiter.check_at(client, start + Duration::from_secs(10)),
            Ok(())
        );
        assert_eq!(
            limiter.check_at(client, start + Duration::from_secs(10)),
            Err(Duration::from_secs(4))
        );
    }

    #[test]
    fn blocked_requests_do_not_extend_the_window() {
        let limiter = RateLimiter::new(1, Duration::from_secs(10));
        let start = Instant::now();
        let client = ip(3);

        assert_eq!(limiter.check_at(client, start), Ok(()));
        // A refused attempt is not recorded, so the wait shrinks with time
        // instead of restarting.
        assert_eq!(
            limiter.check_at(client, start + Duration::from_secs(5)),
            Err(Duration::from_secs(5))
        );
        assert_eq!(
            limiter.check_at(client, start + Duration::from_secs(8)),
            Err(Duration::from_secs(2))
        );
        assert_eq!(
            limiter.check_at(client, start + Duration::from_secs(10)),
            Ok(())
        );
    }

    #[test]
    fn addresses_are_limited_separately() {
        let limiter = RateLimiter::new(1, WINDOW);
        let now = Instant::now();

        assert_eq!(limiter.check_at(ip(10), now), Ok(()));
        assert_eq!(limiter.check_at(ip(10), now), Err(WINDOW));
        assert_eq!(limiter.check_at(ip(11), now), Ok(()));
    }

    #[test]
    fn clear_resets_only_the_given_address() {
        let limiter = RateLimiter::new(2, WINDOW);
        let now = Instant::now();
        let first = ip(20);
        let second = ip(21);

        assert_eq!(limiter.check_at(first, now), Ok(()));
        assert_eq!(limiter.check_at(first, now), Ok(()));
        assert!(limiter.check_at(first, now).is_err());
        assert_eq!(limiter.check_at(second, now), Ok(()));

        limiter.clear(first);

        assert_eq!(limiter.check_at(first, now), Ok(()));
        assert_eq!(limiter.check_at(first, now), Ok(()));
        assert!(limiter.check_at(first, now).is_err());
        assert_eq!(limiter.check_at(second, now), Ok(()));
        assert!(limiter.check_at(second, now).is_err());

        limiter.clear(ip(99)); // unknown address is a no-op
        assert!(limiter.check_at(first, now).is_err());
    }

    #[test]
    fn clear_after_success_gives_a_full_window_again() {
        let limiter = RateLimiter::new(5, WINDOW);
        let now = Instant::now();
        let client = ip(22);

        for _ in 0..4 {
            assert!(limiter.check_at(client, now).is_ok());
        }
        limiter.clear(client);
        for _ in 0..5 {
            assert!(limiter.check_at(client, now).is_ok());
        }
        assert!(limiter.check_at(client, now).is_err());
    }

    #[test]
    fn attempt_table_stays_bounded() {
        let limiter = RateLimiter::new(1, WINDOW);
        let now = Instant::now();
        for index in 0..(MAX_TRACKED_CLIENTS as u32 + 100) {
            let client = IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + index));
            assert_eq!(limiter.check_at(client, now), Ok(()));
        }
        let tracked = limiter.attempts.lock().expect("lock").len();
        assert!(tracked <= MAX_TRACKED_CLIENTS, "tracked {tracked} clients");
    }

    #[test]
    fn keyed_limiter_limits_each_key_separately_and_clears() {
        let limiter = KeyedLimiter::new(2, Duration::from_secs(60));
        let now = Instant::now();
        assert_eq!(limiter.check_at("alice", now), Ok(()));
        assert_eq!(limiter.check_at("alice", now), Ok(()));
        assert!(limiter.check_at("alice", now).is_err());
        assert_eq!(limiter.check_at("bob", now), Ok(()));
        limiter.clear("alice");
        assert_eq!(limiter.check_at("alice", now), Ok(()));
        assert_eq!(limiter.check_at("alice", now), Ok(()));
        assert!(limiter.check_at("alice", now).is_err());
        assert!(limiter.check_at("bob", now).is_ok());
        assert!(limiter.check_at("bob", now).is_err());
    }

    #[test]
    fn keyed_limiter_expires_old_attempts() {
        let limiter = KeyedLimiter::new(1, Duration::from_secs(10));
        let start = Instant::now();
        assert_eq!(limiter.check_at("carol", start), Ok(()));
        assert_eq!(
            limiter.check_at("carol", start + Duration::from_secs(4)),
            Err(Duration::from_secs(6))
        );
        assert_eq!(limiter.check_at("carol", start + Duration::from_secs(10)), Ok(()));
    }

    #[test]
    fn retry_after_rounds_up_to_whole_seconds() {
        assert_eq!(retry_after_secs(Duration::ZERO), 1);
        assert_eq!(retry_after_secs(Duration::from_millis(1)), 1);
        assert_eq!(retry_after_secs(Duration::from_millis(1000)), 1);
        assert_eq!(retry_after_secs(Duration::from_millis(1001)), 2);
        assert_eq!(retry_after_secs(Duration::from_secs(60)), 60);
    }

    #[test]
    fn retry_after_header_is_whole_seconds() {
        assert_eq!(retry_after_header(7).to_str().expect("ascii"), "7");
        assert_eq!(retry_after_header(0).to_str().expect("ascii"), "1");
    }

    // ---- trusted proxy parsing ----

    #[test]
    fn loopback_policy_trusts_only_loopback() {
        let trusted = TrustedProxies::loopback();
        assert!(trusted.contains(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(trusted.contains(IpAddr::V4(Ipv4Addr::new(127, 8, 8, 8))));
        assert!(trusted.contains(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(!trusted.contains(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))));
        assert!(!trusted.contains(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(!trusted.contains(ip(1)));
    }

    #[test]
    fn parses_single_addresses_and_cidr_ranges() {
        let trusted =
            TrustedProxies::parse("10.0.0.0/8, 192.168.1.5, ::1, fd00::/8, 2001:db8::/32")
                .expect("valid rules");
        assert!(trusted.contains(IpAddr::V4(Ipv4Addr::new(10, 1, 2, 3))));
        assert!(!trusted.contains(IpAddr::V4(Ipv4Addr::new(11, 0, 0, 1))));
        assert!(trusted.contains(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5))));
        assert!(!trusted.contains(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 6))));
        assert!(trusted.contains(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(trusted.contains(IpAddr::V6("fd12::1".parse().expect("ip"))));
        assert!(!trusted.contains(IpAddr::V6("fe80::1".parse().expect("ip"))));
        assert!(trusted.contains(IpAddr::V6("2001:db8:abcd::1".parse().expect("ip"))));
        assert!(!trusted.contains(IpAddr::V6("2001:db9::1".parse().expect("ip"))));
    }

    #[test]
    fn ipv4_mapped_ipv6_uses_the_ipv4_rule() {
        let trusted = TrustedProxies::parse("10.0.0.0/8").expect("valid rules");
        assert!(trusted.contains("::ffff:10.1.2.3".parse().expect("ip")));
        assert!(!trusted.contains("::ffff:192.168.1.1".parse().expect("ip")));
    }

    #[test]
    fn empty_list_trusts_nobody() {
        let none = TrustedProxies::parse(" , ").expect("empty rules");
        assert!(!none.contains(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        let some = TrustedProxies::parse(" 10.0.0.1 ").expect("valid rules");
        assert!(some.contains(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
    }

    #[test]
    fn rejects_bad_proxy_entries() {
        for value in [
            "not-an-ip",
            "10.0.0.1/33",
            "::1/129",
            "10.0.0.1/-1",
            "10.0.0.1/abc",
            "300.1.1.1",
        ] {
            assert!(
                TrustedProxies::parse(value).is_err(),
                "{value} should be rejected"
            );
        }
    }

    // ---- client address selection ----

    #[test]
    fn untrusted_peer_ignores_forwarded_headers() {
        let trusted = TrustedProxies::loopback();
        let peer = ip(5);
        let map = headers(&[
            ("x-forwarded-for", "203.0.113.7"),
            ("x-real-ip", "203.0.113.8"),
        ]);
        assert_eq!(client_ip(&map, peer, &trusted), peer);
    }

    #[test]
    fn trusted_peer_without_headers_uses_peer() {
        let trusted = TrustedProxies::loopback();
        let peer = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert_eq!(client_ip(&HeaderMap::new(), peer, &trusted), peer);
    }

    #[test]
    fn forwarded_chain_reads_right_to_left_and_skips_trusted_hops() {
        let trusted = TrustedProxies::loopback();
        let peer = IpAddr::V4(Ipv4Addr::LOCALHOST);

        let single = headers(&[("x-forwarded-for", "203.0.113.7")]);
        assert_eq!(client_ip(&single, peer, &trusted), ip(7));

        // The right-most value is the address the proxy saw; a client-supplied
        // left value is never used.
        let spoofed = headers(&[("x-forwarded-for", "198.51.100.1, 203.0.113.9")]);
        assert_eq!(client_ip(&spoofed, peer, &trusted), ip(9));

        // A trusted loopback hop is skipped to reach the real client.
        let hop = headers(&[("x-forwarded-for", "127.0.0.5, 203.0.113.10")]);
        assert_eq!(client_ip(&hop, peer, &trusted), ip(10));

        let all_trusted = headers(&[("x-forwarded-for", "127.0.0.5, 127.0.0.8")]);
        assert_eq!(client_ip(&all_trusted, peer, &trusted), peer);
    }

    #[test]
    fn all_forwarded_lines_are_read_and_invalid_entries_skipped() {
        let trusted = TrustedProxies::loopback();
        let peer = IpAddr::V4(Ipv4Addr::LOCALHOST);

        let forward = headers(&[
            ("x-forwarded-for", "203.0.113.79"),
            ("x-forwarded-for", "203.0.113.80"),
        ]);
        assert_eq!(client_ip(&forward, peer, &trusted), ip(80));

        let reversed = headers(&[
            ("x-forwarded-for", "203.0.113.80"),
            ("x-forwarded-for", "203.0.113.79"),
        ]);
        assert_eq!(client_ip(&reversed, peer, &trusted), ip(79));

        let junk = headers(&[("x-forwarded-for", "unknown, 203.0.113.81")]);
        assert_eq!(client_ip(&junk, peer, &trusted), ip(81));
    }

    #[test]
    fn real_ip_header_is_the_fallback() {
        let trusted = TrustedProxies::loopback();
        let peer = IpAddr::V4(Ipv4Addr::LOCALHOST);

        let map = headers(&[("x-real-ip", "203.0.113.12")]);
        assert_eq!(client_ip(&map, peer, &trusted), ip(12));

        let both = headers(&[
            ("x-forwarded-for", "203.0.113.13"),
            ("x-real-ip", "203.0.113.12"),
        ]);
        assert_eq!(client_ip(&both, peer, &trusted), ip(13));

        let trusted_real = headers(&[("x-real-ip", "127.0.0.2")]);
        assert_eq!(client_ip(&trusted_real, peer, &trusted), peer);

        let bad_real = headers(&[("x-real-ip", "not-an-ip")]);
        assert_eq!(client_ip(&bad_real, peer, &trusted), peer);
    }

    #[test]
    fn ipv4_mapped_peer_is_treated_as_loopback() {
        let trusted = TrustedProxies::loopback();
        let peer: IpAddr = "::ffff:127.0.0.1".parse().expect("ip");
        let map = headers(&[("x-forwarded-for", "203.0.113.14")]);
        assert_eq!(client_ip(&map, peer, &trusted), ip(14));
    }

    #[test]
    fn custom_trusted_proxy_address_controls_header_use() {
        let trusted = TrustedProxies::parse("10.0.0.5").expect("valid rules");
        let map = headers(&[("x-forwarded-for", "203.0.113.15")]);
        let proxy = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5));
        let other = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 6));
        assert_eq!(client_ip(&map, proxy, &trusted), ip(15));
        assert_eq!(client_ip(&map, other, &trusted), other);
    }
}
