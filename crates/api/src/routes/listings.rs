use crate::error::ApiError;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, Utc};
use domain::ids::{ListingId, UserId};
use domain::listing::{
    ItemCondition, ListingKind, ListingStatus, ServiceMode, can_transition_status,
    validate_new_listing,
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
        Self {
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
        return Err(ApiError::Validation(
            "category_slug cannot be empty".to_string(),
        ));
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

    let row = sqlx::query_as::<_, ListingRow>(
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

    let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
        r#"
        SELECT
            id, seller_id, kind, category_slug, title, description,
            price_minor, currency, is_negotiable, condition, service_mode,
            service_area_km, city, status, views_count, expires_at
        FROM listings
        WHERE status = 'active'
          AND expires_at > NOW()
        "#,
    );

    if let Some(cat) = query.category.as_deref() {
        let trimmed = cat.trim().to_ascii_lowercase();
        if !trimmed.is_empty() {
            qb.push(" AND category_slug = ");
            qb.push_bind(trimmed);
        }
    }

    if let Some(search) = query.q.as_deref() {
        let trimmed = search.trim();
        if !trimmed.is_empty() {
            let pattern = format!("%{}%", trimmed);
            qb.push(" AND (title ILIKE ");
            qb.push_bind(pattern.clone());
            qb.push("  OR description ILIKE ");
            qb.push_bind(pattern);
            qb.push(")");
        }
    }

    match (query.lat, query.lng) {
        (Some(lat), Some(lng)) => {
            if !(-90.0..=90.0).contains(&lat) || lat.is_nan() {
                return Err(ApiError::Validation("invalid lat".to_string()));
            }
            if !(-180.0..=180.0).contains(&lng) || lng.is_nan() {
                return Err(ApiError::Validation("invalid lng".to_string()));
            }
            let radius_km = query.radius_km.unwrap_or(10.0).clamp(1.0, 100.0);
            let radius_meters = radius_km * 1000.0;

            qb.push(" AND ST_DWithin(location, ST_SetSRID(ST_MakePoint(");
            qb.push_bind(lng);
            qb.push(", ");
            qb.push_bind(lat);
            qb.push("), 4326)::geography, ");
            qb.push_bind(radius_meters);
            qb.push(")");
        }

        (None, None) => {}

        _ => {
            return Err(ApiError::Validation(
                "both lat and lng must be provided together for radius serach".to_string(),
            ));
        }
    }
    qb.push(" ORDER BY is_featured DESC, created_at DESC LIMIT ");
    qb.push_bind(limit);

    let rows = qb
        .build_query_as::<ListingRow>()
        .fetch_all(&db)
        .await
        .map_err(|e| ApiError::Internal(e.into()))?;

    let items = rows.into_iter().map(ListingResponse::from).collect();
    Ok(Json(items))
}

pub async fn get_listing(
    State(db): State<PgPool>,
    Path(listing_id): Path<Uuid>,
) -> Result<Json<ListingResponse>, ApiError> {
    let row = sqlx::query_as::<_, ListingRow>(
        r#"
        UPDATE listings
        SET views_count = views_count + 1
        WHERE id = $1
          AND status = 'active'
          AND expires_at > NOW()
        RETURNING
            id, seller_id, kind, category_slug, title, description,
            price_minor, currency, is_negotiable, condition, service_mode,
            service_area_km, city, status, views_count, expires_at
        "#,
    )
    .bind(listing_id)
    .fetch_optional(&db)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?;

    match row {
        Some(r) => Ok(Json(ListingResponse::from(r))),
        None => Err(ApiError::NotFound),
    }
}

pub async fn mark_listing_sold(
    State(db): State<PgPool>,
    Path(listing_id): Path<Uuid>,
    Json(payload): Json<MarkSoldRequest>,
) -> Result<Json<ListingResponse>, ApiError> {
    let existing = sqlx::query_as::<_, ListingRow>(
        r#"
        SELECT
            id, seller_id, kind, category_slug, title, description,
            price_minor, currency, is_negotiable, condition, service_mode,
            service_area_km, city, status, views_count, expires_at
        FROM listings
        WHERE id = $1
        "#,
    )
    .bind(listing_id)
    .fetch_optional(&db)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?
    .ok_or(ApiError::NotFound)?;

    if existing.seller_id != payload.seller_id {
        return Err(ApiError::Forbidden);
    }

    if !can_transition_status(existing.status, ListingStatus::Sold) {
        return Err(ApiError::Validation(format!(
            "cannot mark listing as sold from status {:?}",
            existing.status
        )));
    }

    let updated = sqlx::query_as::<_, ListingRow>(
        r#"
        UPDATE listings
        SET status = 'sold', updated_at = NOW()
        WHERE id = $1 AND seller_id = $2
        RETURNING
            id, seller_id, kind, category_slug, title, description,
            price_minor, currency, is_negotiable, condition, service_mode,
            service_area_km, city, status, views_count, expires_at
        "#,
    )
    .bind(listing_id)
    .bind(payload.seller_id)
    .fetch_one(&db)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?;

    Ok(Json(ListingResponse::from(updated)))
}
