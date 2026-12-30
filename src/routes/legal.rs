//! Public legal pages (terms, privacy, contact) and the admin-editable text
//! behind them. Blank custom text falls back to a built-in template that
//! matches what Swoopd actually stores.

use crate::db::{get_setting, instance_name};
use crate::error::AppResult;
use crate::state::AppState;
use axum::extract::State;
use axum::Json;
use serde::Serialize;
use sqlx::SqlitePool;

const DEFAULT_TERMS: &str = "Welcome to {instance}. {instance} is a file sharing service run by {operator}. By creating an account or using the service, you agree to these terms.

1. Your account

Give accurate details when you sign up, keep your password safe, and tell the operator right away if you think someone else has access to your account. You are responsible for what is uploaded and shared from your account.

2. Acceptable use

Do not use {instance} to upload or share content that is illegal, that you do not have the right to share, that harms or threatens others, that contains malware, or that violates the rights of others. Do not try to break the service, get around storage or upload limits, or use it to send spam. The operator may remove content and close accounts that break these rules.

3. Your content

You keep all rights to the files you upload. You give the operator only the permission needed to store, process, and deliver them through the service. Files you share with a link can be opened by anyone who has the link, unless the link is deleted, expires, or reaches its view limit.

4. Availability and changes

The service is provided as it is, without a promise that it will always be available or that files will never be lost. Keep your own copy of anything important. The operator may change, limit, or stop the service, and may update these terms. A new version is posted on this page.

5. Ending your account

You can delete your account at any time in Settings. The operator may close an account that breaks these terms or that creates a risk for other people or the service.

6. Liability

To the extent the law allows, {operator} is not liable for lost files, lost profits, or other harm that results from using or being unable to use the service.

7. Contact

{contact_line}";

const DEFAULT_PRIVACY: &str = "This privacy policy explains how {instance}, run by {operator}, handles personal data.

1. What we store

- Account details: your username, password hash, role, storage quota, sign-up time, and, if you provide it, your email address and whether you have verified it. Your password itself is never stored.
- Content: the files, folders, tags, short links, bio page, connected domains, and settings you create.
- Technical data: session records (device label, IP address, sign-in time and expiry), activity log entries (sign-ins, uploads, security changes, admin actions), and short-lived rate-limit counters in server memory.
- Email: if email is turned on, your address is used only to verify it and to send password reset links.

2. How we use it

We use this data to run the service, keep your account safe, enforce storage limits, prevent abuse, and answer support requests. We do not sell personal data and we do not show ads.

3. Cookies

The service sets one essential session cookie so you stay signed in. It does not use advertising or tracking cookies.

4. Who can see your data

The operator and administrators of this server can see account details and activity needed to run the server. Other visitors can see files and bio pages that you choose to share by link. Password-protected files are available to anyone who has the password.

5. How long we keep it

Data stays while your account is open. You can export your data and delete your account in Settings. Deleting your account removes your files, folders, links, bio page, domains, sessions, and email address, and removes your name from activity entries. Backup copies and server logs are kept only as long as the operator's backup and log rotation plan, and are then removed.

6. Security

Passwords are stored as Argon2 hashes. The operator uses reasonable technical measures to protect the server, but no online service is completely secure.

7. Your choices

You can change or remove your email in Settings, turn on two-factor authentication, export your data, and delete your account. To ask a question or make a request about your data, contact the operator.

8. Contact

{contact_line}";

pub(crate) struct LegalSettings {
    pub operator_name: String,
    pub contact_email: Option<String>,
    pub terms_text: String,
    pub privacy_text: String,
    pub updated_at: Option<String>,
}

pub(crate) async fn read_settings(pool: &SqlitePool) -> AppResult<LegalSettings> {
    let operator_name = get_setting(pool, "operator_name").await?.unwrap_or_default();
    let contact_email = get_setting(pool, "contact_email")
        .await?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let terms_text = get_setting(pool, "terms_text").await?.unwrap_or_default();
    let privacy_text = get_setting(pool, "privacy_text").await?.unwrap_or_default();
    let updated_at = get_setting(pool, "legal_updated_at")
        .await?
        .filter(|value| !value.is_empty());
    Ok(LegalSettings {
        operator_name,
        contact_email,
        terms_text,
        privacy_text,
        updated_at,
    })
}

fn contact_line(contact: Option<&str>) -> String {
    match contact {
        Some(email) => format!("You can reach the operator at {email}."),
        None => "Use the contact page on this site to reach the operator.".to_string(),
    }
}

fn fill_template(template: &str, instance: &str, operator: &str, contact: Option<&str>) -> String {
    template
        .replace("{instance}", instance)
        .replace("{operator}", operator)
        .replace("{contact_line}", &contact_line(contact))
}

pub(crate) fn default_terms(instance: &str, operator: &str, contact: Option<&str>) -> String {
    fill_template(DEFAULT_TERMS, instance, operator, contact)
}

pub(crate) fn default_privacy(instance: &str, operator: &str, contact: Option<&str>) -> String {
    fill_template(DEFAULT_PRIVACY, instance, operator, contact)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalInfo {
    pub instance_name: String,
    pub operator_name: String,
    pub contact_email: Option<String>,
    pub terms_text: String,
    pub privacy_text: String,
    pub updated_at: Option<String>,
    pub email_enabled: bool,
}

pub async fn get_legal(State(state): State<AppState>) -> AppResult<Json<LegalInfo>> {
    let instance = instance_name(&state.db).await?;
    let settings = read_settings(&state.db).await?;
    let operator = if settings.operator_name.trim().is_empty() {
        instance.clone()
    } else {
        settings.operator_name.trim().to_string()
    };
    let terms = if settings.terms_text.trim().is_empty() {
        default_terms(&instance, &operator, settings.contact_email.as_deref())
    } else {
        settings.terms_text.clone()
    };
    let privacy = if settings.privacy_text.trim().is_empty() {
        default_privacy(&instance, &operator, settings.contact_email.as_deref())
    } else {
        settings.privacy_text.clone()
    };
    Ok(Json(LegalInfo {
        instance_name: instance,
        operator_name: operator,
        contact_email: settings.contact_email,
        terms_text: terms,
        privacy_text: privacy,
        updated_at: settings.updated_at,
        email_enabled: state.config.mail.is_some(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_texts_use_the_instance_operator_and_contact() {
        let terms = default_terms("Files R Us", "Jane Doe", Some("help@example.com"));
        assert!(terms.contains("Files R Us is a file sharing service run by Jane Doe."));
        assert!(terms.contains("You can reach the operator at help@example.com."));
        assert!(!terms.contains("{instance}"));
        let privacy = default_privacy("Files R Us", "Jane Doe", None);
        assert!(privacy.contains("Use the contact page on this site"));
        assert!(!privacy.contains("{contact_line}"));
    }
}
