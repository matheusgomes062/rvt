//! One error type for the whole crate, with the exit code each kind maps to.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Bad command line. Exit 1.
    Usage(String),
    /// A value or file failed validation. Exit 1.
    Invalid(String),
    /// No matching HID device. Exit 2.
    NoDevice(String),
    /// The operating system refused an I/O call. Exit 3.
    Io(String),
    /// The device did not answer (asleep, out of range, busy). Exit 3.
    NoReply(String),
    /// The device answered with a rejection. Exit 3.
    Rejected(String),
    /// A reply that makes no sense. Exit 3.
    Protocol(String),
    /// A write did not read back as written. Exit 3.
    Verify(String),
}

impl Error {
    pub fn exit_code(&self) -> i32 {
        match self {
            Error::Usage(_) | Error::Invalid(_) => 1,
            Error::NoDevice(_) => 2,
            Error::Io(_)
            | Error::NoReply(_)
            | Error::Rejected(_)
            | Error::Protocol(_)
            | Error::Verify(_) => 3,
        }
    }

    /// The same kind of error with `prefix` put in front of its message, for when the
    /// caller knows more about the state things were left in than the failing step did.
    pub fn context(self, prefix: &str) -> Error {
        match self {
            Error::Usage(m) => Error::Usage(format!("{prefix}: {m}")),
            Error::Invalid(m) => Error::Invalid(format!("{prefix}: {m}")),
            Error::NoDevice(m) => Error::NoDevice(format!("{prefix}: {m}")),
            Error::Io(m) => Error::Io(format!("{prefix}: {m}")),
            Error::NoReply(m) => Error::NoReply(format!("{prefix}: {m}")),
            Error::Rejected(m) => Error::Rejected(format!("{prefix}: {m}")),
            Error::Protocol(m) => Error::Protocol(format!("{prefix}: {m}")),
            Error::Verify(m) => Error::Verify(format!("{prefix}: {m}")),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Usage(m)
            | Error::Invalid(m)
            | Error::NoDevice(m)
            | Error::Io(m)
            | Error::Rejected(m)
            | Error::Protocol(m)
            | Error::Verify(m) => f.write_str(m),
            Error::NoReply(m) => write!(
                f,
                "{m}; the mouse may be asleep or out of range, try moving it and run the command again"
            ),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes() {
        assert_eq!(Error::Usage("x".into()).exit_code(), 1);
        assert_eq!(Error::Invalid("x".into()).exit_code(), 1);
        assert_eq!(Error::NoDevice("x".into()).exit_code(), 2);
        assert_eq!(Error::NoReply("x".into()).exit_code(), 3);
        assert_eq!(Error::Verify("x".into()).exit_code(), 3);
    }

    #[test]
    fn context_keeps_the_kind_and_the_exit_code() {
        for e in [
            Error::Usage("x".into()),
            Error::Invalid("x".into()),
            Error::NoDevice("x".into()),
            Error::Io("x".into()),
            Error::NoReply("x".into()),
            Error::Rejected("x".into()),
            Error::Protocol("x".into()),
            Error::Verify("x".into()),
        ] {
            let code = e.exit_code();
            let wrapped = e.clone().context("state");
            assert_eq!(wrapped.exit_code(), code);
            assert_eq!(std::mem::discriminant(&wrapped), std::mem::discriminant(&e));
            assert!(wrapped.to_string().starts_with("state: x"), "{wrapped}");
        }
    }

    #[test]
    fn no_reply_mentions_sleep() {
        let text = Error::NoReply("read failed".into()).to_string();
        assert!(text.contains("asleep") && text.contains("moving"));
    }
}
