use crate::ids::{ListingId, UserId};
use crate::money::{CurrencyCode, MoneyMinor};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Type;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[sqlx(type_name = "listing_kind", rename_all = "snake_case")]
pub enum ListingKind {
    UserdItem,
    Service,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[sqlx(type_name = "item_condition", rename_all = "snake_case")]
pub enum ItemCondition {
    BrandNew,
    LikeNew,
    Good,
    Fair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[sqlx(type_name = "service_mode", rename_all = "snake_case")]
pub enum ServiceMode {
    InPerson,
    Remote,
    AtProvider,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[sqlx(type_name = "listing_status", rename_all = "snake_case")]
pub enum ListingStatus {
    Draft,
    PendingReview,
    Active,
    Sold,
    Expired,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Listing {
    pub id: ListingId,
    pub seller_id: UserId,
    pub kind: ListingKind,
    pub category_slug: String,
    pub title: String,
    pub description: String,
    pub price_minor: Option<MoneyMinor>,
    pub currency: CurrencyCode,
    pub is_negotiable: bool,
    pub condition: Option<ItemCondition>,
    pub service_mode: Option<ServiceMode>,
    pub service_area_km: Option<i32>,
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
    pub status: ListingStatus,
    pub is_featured: bool,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Error)]
pub enum ListingValidationError {
    #[error("time must be between 5 and 160 characters")]
    InvalidTitle,
    #[error("description must be between 15 and 5000 characters")]
    InvalidDescription,
    #[error("used_item listings require a condition")]
    MissingCondition,
    #[error("service listings require a service_mode")]
    MissingServiceMode,
    #[error("latitude must be between -90 and 90")]
    InvalidLatitude,
    #[error("longitude must be between -180 and 180")]
    InvalidLongitude,
    #[error("invalid status transition from {from:?} to {to:?}")]
    InvalidTransition { from: ListingStatus, to: ListingStatus },
}

pub fn validate_new_listing(
    kind: ListingKind,
    title: &str,
    description: &str,
    condition: Option<ItemCondition>,
    service_mode: Option<ServiceMode>,
    latitude: f64,
    longitude: f64,
) -> Result<(), ListingValidationError> {
    let title_len = title.trim().chars().count();
    if !(5..=160).contains(&title_len) {
        return Err(ListingValidationError::InvalidTitle);
    }

    let desc_len = description.trim().chars().count();
    if !(15..=5000).contains(&desc_len) {
        return Err(ListingValidationError::InvalidDescription);
    }

    match kind {
        ListingKind::UserdItem => {
            if condition.is_none() || service_mode.is_some() {
                return Err(ListingValidationError::MissingCondition);
            }
        }

        ListingKind::Service => {
            if service_mode.is_none() || condition.is_some() {
                return Err(ListingValidationError::MissingServiceMode);
            }
        }

        _ => {}
    }

    if !(-90.0..=90.0).contains(&latitude) || latitude.is_nan() {
        return Err(ListingValidationError::InvalidLatitude);
    }

    if !(-180.0..=180.0).contains(&longitude) || longitude.is_nan() {
        return Err(ListingValidationError::InvalidLongitude);
    }

    Ok(())
}

pub fn can_transition_status(from: ListingStatus, to: ListingStatus) -> bool {
    matches!(
        (from, to),
        (ListingStatus::Draft, ListingStatus::PendingReview)
            | (ListingStatus::PendingReview, ListingStatus::Active)
            | (ListingStatus::PendingReview, ListingStatus::Rejected)
            | (ListingStatus::Active, ListingStatus::Sold)
            | (ListingStatus::Active, ListingStatus::Expired)
            | (ListingStatus::Expired, ListingStatus::PendingReview)
    )
}

pub fn validate_status_transition(
    from: ListingStatus,
    to: ListingStatus,
) -> Result<(), ListingValidationError> {
    if !can_transition_status(from, to) {
        return Err(ListingValidationError::InvalidTransition {
            from,
            to,
        });
    }

    Ok(())
}