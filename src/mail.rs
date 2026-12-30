//! Optional email delivery through the `curl` binary. No extra Rust crates are
//! needed, and credentials stay out of the process list by using a private
//! temporary curl config file.

use crate::config::MailConfig;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::util::{now_iso, random_hex};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// RFC 2047 Q-encoding for subjects that are not plain ASCII.
fn encode_subject(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control()) {
        return Err("mail subject is empty or contains control characters".into());
    }
    if trimmed.is_ascii() {
        return Ok(trimmed.to_string());
    }
    let mut out = String::from("=?UTF-8?Q?");
    for byte in trimmed.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => out.push(byte as char),
            b' ' => out.push('_'),
            other => out.push_str(&format!("={other:02X}")),
        }
    }
    out.push_str("?=");
    Ok(out)
}

fn build_message(mail: &MailConfig, to: &str, subject: &str, body: &str) -> Result<String, String> {
    let to = crate::util::normalize_email(to).map_err(|_| "invalid recipient address".to_string())?;
    let subject = encode_subject(subject)?;
    if mail.from.chars().any(|c| c.is_control()) || !mail.from.is_ascii() {
        return Err("MAIL_FROM contains unsupported characters".into());
    }
    let domain = mail
        .from_address
        .rsplit_once('@')
        .map(|(_, domain)| domain)
        .unwrap_or("localhost");
    let body = body
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n");
    let body = if body.ends_with("\r\n") {
        body
    } else {
        format!("{body}\r\n")
    };
    let date = chrono::Utc::now().to_rfc2822();
    let message_id = format!("<{}.{}@{domain}>", now_iso().replace([':', '.'], ""), random_hex(6));
    Ok(format!(
        "From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: {}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{}",
        mail.from, to, subject, date, message_id, body
    ))
}

fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn build_curl_config(mail: &MailConfig, to: &str, message_path: &Path) -> String {
    let mut lines = vec![format!("url = {}", quote(&mail.smtp_url))];
    if mail.smtp_url.starts_with("smtp://") {
        // Plain smtp:// is upgraded with STARTTLS; unencrypted SMTP is refused.
        lines.push("ssl-reqd".to_string());
    }
    if let (Some(user), Some(password)) = (&mail.username, &mail.password) {
        lines.push(format!("user = {}", quote(&format!("{user}:{password}"))));
    }
    lines.push(format!("mail-from = {}", quote(&mail.from_address)));
    lines.push(format!("mail-rcpt = {}", quote(to)));
    lines.push(format!(
        "upload-file = {}",
        quote(&message_path.to_string_lossy())
    ));
    lines.join("\n") + "\n"
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

/// Send one plain-text email. Returns an internal error when curl fails.
pub async fn send(
    mail: &MailConfig,
    tmp_dir: &Path,
    to: &str,
    subject: &str,
    body: &str,
) -> AppResult<()> {
    let message = build_message(mail, to, subject, body)
        .map_err(|error| AppError::Internal(format!("mail was not built: {error}")))?;
    let token = random_hex(8);
    let message_path = tmp_dir.join(format!("mail-{token}.eml"));
    let config_path = tmp_dir.join(format!("mail-{token}.curl"));
    let config = build_curl_config(mail, to, &message_path);
    write_private(&message_path, message.as_bytes())
        .map_err(|error| AppError::Internal(format!("cannot stage email: {error}")))?;
    write_private(&config_path, config.as_bytes())
        .map_err(|error| AppError::Internal(format!("cannot stage email settings: {error}")))?;

    let config_arg = config_path.clone();
    let result = tokio::task::spawn_blocking(move || {
        Command::new("curl")
            .arg("--config")
            .arg(&config_arg)
            .args(["--silent", "--show-error", "--fail", "--max-time", "25", "--connect-timeout", "10"])
            .stdin(Stdio::null())
            .output()
    })
    .await;
    let _ = fs::remove_file(&message_path);
    let _ = fs::remove_file(&config_path);

    match result {
        Ok(Ok(output)) if output.status.success() => Ok(()),
        Ok(Ok(output)) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let cleaned: String = stderr
                .chars()
                .filter(|c| !c.is_control())
                .take(280)
                .collect();
            Err(AppError::Internal(format!(
                "mail delivery failed ({}): {}",
                output.status,
                cleaned.trim()
            )))
        }
        Ok(Err(error)) => Err(AppError::Internal(format!(
            "could not run curl to send email: {error}"
        ))),
        Err(error) => Err(AppError::Internal(format!("mail task failed: {error}"))),
    }
}

/// Send an email in the background so a slow mail server never delays a request.
pub fn spawn_send(state: &AppState, to: &str, subject: &str, body: &str) {
    let Some(mail) = state.config.mail.clone() else {
        return;
    };
    let tmp_dir = state.config.tmp_dir.clone();
    let to = to.to_string();
    let subject = subject.to_string();
    let body = body.to_string();
    tokio::spawn(async move {
        if let Err(error) = send(&mail, &tmp_dir, &to, &subject, &body).await {
            tracing::warn!(?error, "could not send email");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> MailConfig {
        MailConfig {
            smtp_url: "smtps://smtp.example.com:465".into(),
            username: Some("user".into()),
            password: Some("secret".into()),
            from: "Swoopd <no-reply@example.com>".into(),
            from_address: "no-reply@example.com".into(),
        }
    }

    #[test]
    fn builds_a_plain_message_with_crlf() {
        let message = build_message(&config(), "User@Example.com", "Hello", "Line one\nLine two").unwrap();
        assert!(message.starts_with("From: Swoopd <no-reply@example.com>\r\n"));
        assert!(message.contains("\r\nTo: user@example.com\r\n"));
        assert!(message.contains("\r\nSubject: Hello\r\n"));
        assert!(message.ends_with("\r\n\r\nLine one\r\nLine two\r\n"));
    }

    #[test]
    fn encodes_non_ascii_subjects() {
        let message = build_message(&config(), "user@example.com", "Reset your Søren account", "Hi").unwrap();
        assert!(message.contains("Subject: =?UTF-8?Q?Reset_your_S=C3=B8ren_account?=\r\n"));
    }

    #[test]
    fn rejects_header_injection() {
        assert!(build_message(&config(), "user@example.com", "Hi\r\nBcc: x@example.com", "Hi").is_err());
        assert!(build_message(&config(), "not-an-email", "Hi", "Hi").is_err());
    }

    #[test]
    fn curl_config_uses_tls_and_escapes_values() {
        let mut mail = config();
        mail.smtp_url = "smtp://smtp.example.com:587".into();
        mail.password = Some("p\"a\\ss".into());
        let text = build_curl_config(&mail, "user@example.com", Path::new("/tmp/mail.eml"));
        assert!(text.contains("url = \"smtp://smtp.example.com:587\""));
        assert!(text.contains("ssl-reqd"));
        assert!(text.contains("user = \"user:p\\\"a\\\\ss\""));
        assert!(text.contains("mail-from = \"no-reply@example.com\""));
        assert!(text.contains("mail-rcpt = \"user@example.com\""));
    }
}
