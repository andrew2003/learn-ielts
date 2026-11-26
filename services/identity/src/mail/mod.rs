//! Sending the sign-in code. The mailer is a trait so tests read the code from memory.

use std::future::Future;
use std::pin::Pin;

use crate::domain::profile::Locale;

pub mod memory;
pub mod smtp;
pub mod templates;

pub use memory::MemoryMailer;
pub use smtp::SmtpMailer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeMail<'a> {
    pub to: &'a str,
    pub locale: Locale,
    pub code: &'a str,
}

/// Why a mail was not sent is logged by the mailer without the address; the caller only needs
/// to know that it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the mail could not be sent")]
pub struct MailError;

pub type MailFuture<'a> = Pin<Box<dyn Future<Output = Result<(), MailError>> + Send + 'a>>;

pub trait CodeMailer: Send + Sync {
    fn send_code<'a>(&'a self, mail: CodeMail<'a>) -> MailFuture<'a>;
}
