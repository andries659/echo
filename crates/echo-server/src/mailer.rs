//! Outgoing email (password resets).
//!
//! `Log` mode writes the message to the server log, which is how password
//! reset works in development. `Smtp` sends real mail through `lettre`.
//! Sending happens on a background task so response time doesn't reveal
//! whether an address is registered.

use crate::config::MailConfig;
use anyhow::Context;
use lettre::message::Mailbox;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

#[derive(Clone)]
pub enum Mailer {
    Log,
    Smtp(Box<Smtp>),
}

#[derive(Clone)]
pub struct Smtp {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl Mailer {
    pub fn from_config(cfg: &MailConfig) -> anyhow::Result<Self> {
        Ok(match cfg {
            MailConfig::Log => Mailer::Log,
            MailConfig::Smtp { url, from } => Mailer::Smtp(Box::new(Smtp {
                transport: AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
                    .context("ECHO_SMTP_URL is not a valid SMTP URL")?
                    .build(),
                from: from
                    .parse()
                    .context("ECHO_MAIL_FROM is not a valid mailbox")?,
            })),
        })
    }

    pub fn send_password_reset(&self, to: String, username: String, code: String) {
        let subject = "Reset your ECHO password".to_string();
        let body = format!(
            "Hi {username},\n\n\
             Someone asked to reset the password for your ECHO account. If it was you, \
             paste this code into ECHO's \"Reset password\" screen:\n\n    {code}\n\n\
             The code works once and expires in 30 minutes. If you didn't ask for this, \
             you can ignore this email; your password hasn't changed.\n"
        );
        let mailer = self.clone();
        tokio::spawn(async move {
            if let Err(e) = mailer.send(&to, &subject, body).await {
                tracing::error!(error = ?e, "failed to send password reset email");
            }
        });
    }

    async fn send(&self, to: &str, subject: &str, body: String) -> anyhow::Result<()> {
        match self {
            Mailer::Log => {
                tracing::warn!(
                    to,
                    subject,
                    "\n──── email (ECHO_SMTP_URL not set, logging instead) ────\n{body}────────────────────────────────────────────────────────"
                );
                Ok(())
            }
            Mailer::Smtp(smtp) => {
                let Smtp { transport, from } = smtp.as_ref();
                let msg = Message::builder()
                    .from(from.clone())
                    .to(to.parse().context("recipient address")?)
                    .subject(subject)
                    .body(body)
                    .context("building email")?;
                transport.send(msg).await.context("SMTP send")?;
                Ok(())
            }
        }
    }
}
