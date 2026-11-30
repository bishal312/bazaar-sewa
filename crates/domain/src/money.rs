use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MoneyMinor(pub i64);

#[derive(Debug, Error)]
pub enum MoneyError {
    #[error("amount cannot be negative")]
    NegativeAmount,
    #[error("currency code must be 3 to 8 uppercase letters")]
    InvalidCurrency,
}

impl MoneyMinor {
    pub fn try_from_minor(amount: i64) -> Result<Self, MoneyError> {
        if amount < 0 {
            return Err(MoneyError::NegativeAmount);
        }

        Ok(Self(amount))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrencyCode(String);

impl CurrencyCode {
    pub fn parse(raw: &str) -> Result<Self, MoneyError> {
        let trimmed = raw.trim().to_ascii_uppercase();
        let valid = (3..=8).contains(&trimmed.len())
            && trimmed.chars().all(|c| c.is_ascii_alphabetic());

        if !valid {
            return Err(MoneyError::InvalidCurrency);
        }

        Ok(Self(trimmed))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}