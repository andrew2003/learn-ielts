use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{CodeMail, CodeMailer, MailError, MailFuture};
use crate::domain::profile::Locale;
use crate::mail::templates;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentMail {
    pub to: String,
    pub locale: Locale,
    pub code: String,
    pub subject: String,
    pub body: String,
}

/// Keeps mails in memory. Used by tests, and by nothing in production.
#[derive(Debug, Default)]
pub struct MemoryMailer {
    sent: Mutex<Vec<SentMail>>,
    failing: AtomicBool,
}

impl MemoryMailer {
    pub fn new() -> Self {
        Self::default()
    }

    /// While set, every send fails.
    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    pub fn sent(&self) -> Vec<SentMail> {
        self.sent
            .lock()
            .map(|list| list.clone())
            .unwrap_or_default()
    }

    pub fn last_code_for(&self, to: &str) -> Option<String> {
        self.sent()
            .into_iter()
            .rev()
            .find(|mail| mail.to == to)
            .map(|mail| mail.code)
    }
}

impl CodeMailer for MemoryMailer {
    fn send_code<'a>(&'a self, mail: CodeMail<'a>) -> MailFuture<'a> {
        Box::pin(async move {
            if self.failing.load(Ordering::SeqCst) {
                return Err(MailError);
            }
            let rendered = templates::render(mail.locale, mail.code)?;
            self.sent.lock().map_err(|_| MailError)?.push(SentMail {
                to: mail.to.to_owned(),
                locale: mail.locale,
                code: mail.code.to_owned(),
                subject: rendered.subject,
                body: rendered.body,
            });
            Ok(())
        })
    }
}
