use std::sync::Arc;

use async_trait::async_trait;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
};
use thiserror::Error;
use tokio::sync::Mutex;

use crate::config::Config;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmailMessage {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: String,
}

#[derive(Debug, Error)]
#[error("{0}")]
pub struct MailerError(pub String);

#[async_trait]
pub trait Mailer: Send + Sync {
    async fn send(&self, message: EmailMessage) -> Result<(), MailerError>;
}

#[derive(Clone, Default)]
pub struct RecordingMailer {
    messages: Arc<Mutex<Vec<EmailMessage>>>,
    fail_sends: bool,
}

impl RecordingMailer {
    /// A recorder whose every send fails, for exercising delivery-failure paths.
    pub fn failing() -> Self {
        Self {
            fail_sends: true,
            ..Self::default()
        }
    }

    pub async fn messages(&self) -> Vec<EmailMessage> {
        self.messages.lock().await.clone()
    }
}

#[async_trait]
impl Mailer for RecordingMailer {
    async fn send(&self, message: EmailMessage) -> Result<(), MailerError> {
        if self.fail_sends {
            return Err(MailerError("simulated SMTP outage".into()));
        }
        self.messages.lock().await.push(message);
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
pub struct ConsoleMailer;

#[async_trait]
impl Mailer for ConsoleMailer {
    async fn send(&self, message: EmailMessage) -> Result<(), MailerError> {
        println!(
            "\n--- Development email ---\nTo: {}\nSubject: {}\n{}\n-------------------------",
            message.to, message.subject, message.text
        );
        Ok(())
    }
}

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl SmtpMailer {
    pub fn from_config(config: &Config) -> Result<Self, MailerError> {
        if config.smtp_user.is_empty() || config.smtp_pass.is_empty() {
            return Err(MailerError(
                "SMTP_USER and SMTP_PASS are required for SMTP delivery".into(),
            ));
        }
        let from_value = if config.smtp_from.is_empty() {
            config.smtp_user.as_str()
        } else {
            config.smtp_from.as_str()
        };
        let from = from_value
            .parse::<Mailbox>()
            .map_err(|error| MailerError(format!("SMTP_FROM is invalid: {error}")))?;
        let credentials = Credentials::new(config.smtp_user.clone(), config.smtp_pass.clone());
        let builder = if config.smtp_port == 587 {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.smtp_host)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&config.smtp_host)
        }
        .map_err(|error| MailerError(format!("SMTP host is invalid: {error}")))?;
        let transport = builder
            .port(config.smtp_port)
            .credentials(credentials)
            .build();
        Ok(Self { transport, from })
    }
}

#[async_trait]
impl Mailer for SmtpMailer {
    async fn send(&self, message: EmailMessage) -> Result<(), MailerError> {
        let to = message
            .to
            .parse::<Mailbox>()
            .map_err(|error| MailerError(format!("recipient address is invalid: {error}")))?;
        let email = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(message.subject)
            .multipart(MultiPart::alternative_plain_html(
                message.text,
                message.html,
            ))
            .map_err(|error| MailerError(format!("email could not be built: {error}")))?;
        self.transport
            .send(email)
            .await
            .map_err(|error| MailerError(format!("SMTP delivery failed: {error}")))?;
        Ok(())
    }
}

pub fn create_mailer(config: &Config) -> Result<Arc<dyn Mailer>, MailerError> {
    if config.app_env == "development" && config.smtp_pass.is_empty() {
        Ok(Arc::new(ConsoleMailer))
    } else {
        Ok(Arc::new(SmtpMailer::from_config(config)?))
    }
}
