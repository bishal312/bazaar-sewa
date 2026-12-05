use crate::error::ApiError;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use domain::ids::{ListingId, UserId};
use domain::listing::{
    can_transition_status, validate_new_listing, ItemCondition, ListingKind, ListingStatus, ServiceMode,
};
use domain::money::{CurrencyCode, MoneyMinor};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct CreateListingRequest {
    pub seller_id: Uuid,
    pub kind: ListingKind,
    pub category_slug: String,
    pub title: String,
    pub description: String,
    pub price_minor: Option<i64>,
    pub currency: Option<String>,
    pub is_negotiable: Option<bool>,
    pub condition: Option<ItemCondition>,
    pub service_mode: Option<ServiceMode>,
    pub service_area_km: Option<i32>,
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Deserialize)]
pub struct MarkSoldRequest {
    pub seller_id: Uuid,
}

#[derive(Debug, Serialize)]
pub struct ListingResponse {
    pub id: ListingId,
    pub seller_id: UserId,
    pub kind: ListingKind,
    pub category_slug: String,
    pub title: String,
    pub description: String,
    pub price_minor: Option<MoneyMinor>,
    pub currency: String,
    pub is_negotiable: bool,
    pub condition: Option<ItemCondition>,
    pub service_mode: Option<ServiceMode>,
    pub service_area_km: Option<i32>,
    pub city: String,
    pub status: ListingStatus,
    pub views_count: i64,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct ListingRow {
    id: Uuid,
    seller_id: Uuid,
    kind: ListingKind,
    category_slug: String,
    title: String,
    description: String,
    price_minor: Option<i64>,
    currency: String,
    is_negotiable: bool,
    condition: Option<ItemCondition>,
    service_mode: Option<ServiceMode>,
    service_area_km: Option<i32>,
    city: String,
    status: ListingStatus,
    views_count: i64,
    expires_at: DateTime<Utc>,
}

impl From<ListingRow> for ListingResponse {
    fn from(row: ListingRow) -> Self {
        Self{
            id: ListingId(row.id),
            seller_id: UserId(row.seller_id),
            kind: row.kind,
            category_slug: row.category_slug,
            title: row.title,
            description: row.description,
            price_minor: row.price_minor.map(MoneyMinor),
            currency: row.currency,
            is_negotiable: row.is_negotiable,
            condition: row.condition,
            service_mode: row.service_mode,
            service_area_km: row.service_area_km,
            city: row.city,
            status: row.status,
            views_count: row.views_count,
            expires_at: row.expires_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListListingsQuery {
    pub category: Option<String>,
    pub q: Option<String>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub radius_km: Option<f64>,
    pub limit: Option<i64>,
}

pub async fn create_listing(
    State(db): State<PgPool>,
    Json(payload): Json<CreateListingRequest>,
) -> Result<(StatusCode, Json<ListingResponse>), ApiError> {
    validate_new_listing(
        payload.kind,
        &payload.title,
        &payload.description,
        payload.condition,
        payload.service_mode,
        payload.latitude,
        payload.longitude,
    )?;

    let validated_price = match payload.price_minor {
        Some(amt) => Some(MoneyMinor::try_from_minor(amt)?),
        None => None,
    };

    let currency = match payload.currency.as_deref() {
        Some(c) => CurrencyCode::parse(c)?,
        None => CurrencyCode::parse("NPR")?,
    };

    let category_slug = payload.category_slug.trim().to_ascii_lowercase();
    if category_slug.is_empty() {
        return Err(ApiError::Validation("category_slug cannot be empty".to_string()));
    }

    let city = payload.city.trim().to_string();
    if city.is_empty() {
        return Err(ApiError::Validation("city cannot be empty".to_string()));
    }

    let id = Uuid::new_v4();
    let slug_base: String = payload
        .title
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    
    let slug = format!("{}-{}", slug_base.trim_matches('-'), &id.to_string()[..8]);
    let expires_at = Utc::now() + Duration::days(30);
    let is_negotiable = payload.is_negotiable.unwrap_or(true);

    let row = sqlx::query_as::<_, ListingRow> (
        r#"INSERT INTO listings (
            id, seller_id, kind, category_slug, title, slug, description,
            price_minor, currency, is_negotiable, condition, service_mode,
            service_area_km, city, location, status, expires_at
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7,
            $8, $9, $10, $11, $12,
            $13, $14,
            ST_SetSRID(ST_MakePoint($15, $16), 4326)::geography,
            'active', $17
        )
        RETURNING
            id, seller_id, kind, category_slug, title, description,
            price_minor, currency, is_negotiable, condition, service_mode,
            service_area_km, city, status, expires_at
        "#,
    )
    .bind(id)
    .bind(payload.seller_id)
    .bind(payload.kind)
    .bind(&category_slug)
    .bind(payload.title.trim())
    .bind(&slug)
    .bind(payload.description.trim())
    .bind(validated_price.map(|m| m.0))
    .bind(currency.as_str())
    .bind(is_negotiable)
    .bind(payload.condition)
    .bind(payload.service_mode)
    .bind(payload.service_area_km)
    .bind(&city)
    .bind(payload.longitude)
    .bind(payload.latitude)
    .bind(expires_at)
    .fetch_one(&db)
    .await
    .map_err(|e| {
        if let sqlx::Error::Database(db_err) = &e
            && db_err.is_foreign_key_violation()
        
        {
            return ApiError::Validation("seller_id does not exist".to_string());
        }
        ApiError::Internal(e.into())
    })?;

    Ok((StatusCode::CREATED, Json(ListingResponse::from(row))))
}

pub async fn list_listings(
    State(db): State<PgPool>,
    Query(query): Query<ListListingsQuery>,
) -> Result<Json<Vec<ListingResponse>>, ApiError> {
    let limit = query.limit.unwrap_or(20).clamp(1, 100);

    let rows = match query.category.as_deref() {
        Some(cat) if !cat.trim().is_empty() => {
            sqlx::query_as::<_, ListingRow>(
                r#"
                SELECT
                    id, seller_id, kind, category_slug, title, description,
                    price_minor, currency, is_negotiable, condition, service_mode,
                    service_area_km, city, status, expires_at
                FROM listings
                WHERE status = 'active'
                  AND category_slug = $1
                  AND expires_at > NOW()
                ORDER BY is_featured DESC, created_at DESC
                LIMIT $2
                "#,
            )
            .bind(cat.trim().to_ascii_lowercase())
            .bind(limit)
            .fetch_all(&db)
            .await
        }
        _ => {
            sqlx::query_as::<_, ListingRow>(
                r#"
                SELECT
                    id, seller_id, kind, category_slug, title, description,
                    price_minor, currency, is_negotiable, condition, service_mode,
                    service_area_km, city, status, expires_at
                FROM listings
                WHERE status = 'active'
                  AND expires_at > NOW()
                ORDER BY is_featured DESC, created_at DESC
                LIMIT $1
                "#,
            )
            .bind(limit)
            .fetch_all(&db)
            .await
        }
    }
    .map_err(|e| ApiError::Internal(e.into()))?;

    let items = rows.into_iter().map(ListingResponse::from).collect();
    Ok(Json(items))
}