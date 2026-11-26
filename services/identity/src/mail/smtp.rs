use std::time::Duration;

use lettre::message::Mailbox;
use lettre::transport::smtp::AsyncSmtpTransport;
use lettre::{AsyncTransport, Message, Tokio1Executor};

use super::{CodeMail, CodeMailer, MailError, MailFuture, templates};
use crate::config::SmtpConfig;

pub const SMTP_TIMEOUT: Duration = Duration::from_secs(5);

/// Plain SMTP without TLS, for the development mailbox. The real provider comes with TLS later.
pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl SmtpMailer {
    pub fn new(config: &SmtpConfig) -> Result<Self, MailError> {
        let from: Mailbox = config.from.parse().map_err(|_| MailError)?;
        let transport = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&config.host)
            .port(config.port)
            .timeout(Some(SMTP_TIMEOUT))
            .build();
        Ok(Self { transport, from })
    }
}

impl CodeMailer for SmtpMailer {
    fn send_code<'a>(&'a self, mail: CodeMail<'a>) -> MailFuture<'a> {
        Box::pin(async move {
            let rendered = templates::render(mail.locale, mail.code)?;
            let to: Mailbox = mail.to.parse().map_err(|_| MailError)?;
            let message = Message::builder()
                .from(self.from.clone())
                .to(to)
                .subject(rendered.subject)
                .body(rendered.body)
                .map_err(|_| MailError)?;
            self.transport.send(message).await.map_err(|error| {
                tracing::warn!(kind = %smtp_failure_kind(&error), "mail transport failed");
                MailError
            })?;
            Ok(())
        })
    }
}

/// A short class of failure that cannot contain the address or the text of the mail.
fn smtp_failure_kind(error: &lettre::transport::smtp::Error) -> &'static str {
    if error.is_transient() {
        "transient"
    } else if error.is_permanent() {
        "permanent"
    } else if error.is_timeout() {
        "timeout"
    } else {
        "connection"
    }
}
