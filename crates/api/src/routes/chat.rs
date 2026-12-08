use crate::error::ApiError;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use chrono::{DateTime, Utc};
use domain::ids::{ConversationId, ListingId, MessageId, UserId};
use domain::money::MoneyMinor;
use serde::{Serialize, Deserialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(type_name = "message_type", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum MessageType {
    Text,
    Offer,
    Image,
    LocationPin,
    SystemNotice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(type_name = "offer_status", rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum OfferStatus {
    Pending,
    Accepted,
    Declined,
}

#[derive(Debug, Serialize)]
pub struct ConversationResponse {
    pub id: ConversationId,
    pub listing_id: ListingId,
    pub buyer_id: UserId,
    pub seller_id: UserId,
    pub last_message_at: DateTime<Utc>,
    pub buyer_unread_count: i32,
    pub seller_unread_count: i32,
}

#[derive(Debug, FromRow)]
struct ConversationRow {
    id: Uuid,
    listing_id: Uuid,
    buyer_id: Uuid,
    seller_id: Uuid,
    last_message_at: DateTime<Utc>,
    buyer_unread_count: i32,
    seller_unread_count: i32,
}

impl From<ConversationRow> for ConversationResponse {
    fn from(r: ConversationRow) -> Self {
        Self {
            id: ConversationId(r.id),
            listing_id: ListingId(r.listing_id),
            buyer_id: UserId(r.buyer_id),
            seller_id: UserId(r.seller_id),
            last_message_at: r.last_message_at,
            buyer_unread_count:r.buyer_unread_count,
            seller_unread_count: r.seller_unread_count,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SendMessageRequest {
    pub msg_type: Option<MessageType>,
    pub body: String,
    pub offer_amount_minor: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct MessageResponse {
    pub id: MessageId,
    pub conversation_id: ConversationId,
    pub sender_id: UserId,
    pub msg_type: MessageType,
    pub body: String,
    pub offer_amount_minor: Option<MoneyMinor>,
    pub offer_status: Option<OfferStatus>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, FromRow)]
struct MessageRow {
    id: Uuid,
    conversation_id: Uuid,
    sender_id: Uuid,
    msg_type: MessageType,
    body: String,
    offer_amount_minor: Option<i64>,
    offer_status: Option<OfferStatus>,
    created_at: DateTime<Utc>,
}

impl From<MessageRow> for MessageResponse {
    fn from(r: MessageRow) -> Self {
        Self {
            id: MessageId(r.id),
            conversation_id: ConversationId(r.conversation_id),
            sender_id: UserId(r.sender_id),
            msg_type: r.msg_type,
            body: r.body,
            offer_amount_minor: r.offer_amount_minor.map(MoneyMinor),
            offer_status: r.offer_status,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListMessagesQuery {
    pub limit: Option<i64>,
}

fn extract_caller_id(headers: &HeaderMap) -> Result<Uuid, ApiError> {
    let raw = headers
        .get("x-user-id")
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthorized)?;

    Uuid::parse_str(raw.trim()).map_err(|_| ApiError::Unauthorized)
}

pub async fn start_or_get_conversation(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Path(listing_id): Path<Uuid>,
) -> Result<(StatusCode, Json<ConversationResponse>), ApiError> {
    let buyer_id = extract_caller_id(&headers)?;

    let seller_id: Option<Uuid> = sqlx::query_scalar(
        r#"
        SELECT seller_id
        FROM listings
        WHERE id = $1
          AND status = 'active'
          AND expires_at > NOW()
        "#,
    )
    .bind(listing_id)
    .fetch_optional(&db)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?;

    let seller_id = seller_id.ok_or(ApiError::NotFound)?;
    if seller_id == buyer_id {
        return Err(ApiError::Validation(
            "seller cannot start a buy conversation on their own listing".to_string(),
        ));
    }

    let conv_id = Uuid::new_v4();
    let row = sqlx::query_as::<_, ConversationRow>(
        r#"
        INSERT INTO conversations (id, listing_id, buyer_id, seller_id)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (listing_id, buyer_id)
        DO UPDATE SET listing_id = EXCLUDED.listing_id
        RETURNING
            id, listing_id, buyer_id, seller_id,
            last_message_at, buyer_unread_count, seller_unread_count
        "#,
    )
    .bind(conv_id)
    .bind(listing_id)
    .bind(buyer_id)
    .bind(seller_id)
    .fetch_one(&db)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?;

    Ok((StatusCode::CREATED, Json(ConversationResponse::from(row))))
}

pub async fn list_conversations(
    State(db): State<PgPool>,
    headers: HeaderMap,
) -> Result<Json<Vec<ConversationResponse>>, ApiError> {
    let user_id = extract_caller_id(&headers)?;

    let rows = sqlx::query_as::<_, ConversationRow>(
        r#"
        SELECT
            id, listing_id, buyer_id, seller_id,
            last_message_at, buyer_unread_count, seller_unread_count
        FROM conversations
        WHERE buyer_id = $1 OR seller_id = $1
        ORDER BY last_message_at DESC
        LIMIT 50
        "#,
    )
    .bind(user_id)
    .fetch_all(&db)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?;

    Ok(Json(rows.into_iter().map(ConversationResponse::from).collect()))
}

pub async fn send_message(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Path(conversation_id): Path<Uuid>,
    Json(payload): Json<SendMessageRequest>,
) -> Result<(StatusCode, Json<MessageResponse>), ApiError> {
    let sender_id = extract_caller_id(&headers)?;
    let msg_type = payload.msg_type.unwrap_or(MessageType::Text);
    let body = payload.body.to_string();

    if body.is_empty() || body.chars().count() > 2000 {
        return Err(ApiError::Validation(
            "message body must be between 1 and 2000 characters".to_string(),
        ));
    }

    let (offer_amount_minor, offer_status) = match msg_type {
        MessageType::Offer => {
            let amt = payload
                .offer_amount_minor
                .ok_or_else(|| ApiError::Validation("offer_amount_minor is required for offer message".to_string()))?;
            let validated = MoneyMinor::try_from_minor(amt)?;
            (Some(validated.0), Some(OfferStatus::Pending))
        }

        _=> {
            if payload.offer_amount_minor.is_some() {
                return Err(ApiError::Validation(
                    "offer_amount_minor is only allowed when msg_type is 'offer'".to_string(),
                ));
            }
            (None, None)
        }
    };

    let mut tx = db.begin().await.map_err(|e| ApiError::Internal(e.into()))?;

    let conv = sqlx::query_as::<_, ConversationRow>(
        r#"
        SELECT
            id, listing_id, buyer_id, seller_id,
            last_message_at, buyer_unread_count, seller_unread_count
        FROM conversations
        WHERE id = $1
        FOR UPDATE
        "#,
    )
    .bind(conversation_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?
    .ok_or(ApiError::NotFound)?;

    if conv.buyer_id != sender_id && conv.seller_id != sender_id {
        return Err(ApiError::Forbidden);
    }

    let msg_id = Uuid::new_v4();
    let msg = sqlx::query_as::<_, MessageRow>(
        r#"
        INSERT INTO messages (
            id, conversation_id, sender_id, msg_type, body, offer_amount_minor, offer_status
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING
            id, conversation_id, sender_id, msg_type, body,
            offer_amount_minor, offer_status, created_at
        "#,
    )
    .bind(msg_id)
    .bind(conversation_id)
    .bind(sender_id)
    .bind(msg_type)
    .bind(&body)
    .bind(offer_amount_minor)
    .bind(offer_status)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?;

    let is_buyer = conv.buyer_id == sender_id;
    sqlx::query(
        r#"
        UPDATE conversations
        SET
            last_message_at = $2,
            seller_unread_count = CASE WHEN $3 THEN seller_unread_count + 1 ELSE seller_unread_count END,
            buyer_unread_count  = CASE WHEN NOT $3 THEN buyer_unread_count + 1 ELSE buyer_unread_count END
        WHERE id = $1
        "#,
    )
    .bind(conversation_id)
    .bind(msg.created_at)
    .bind(is_buyer)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?;

    tx.commit().await.map_err(|e| ApiError::Internal(e.into()))?;
    Ok((StatusCode::CREATED, Json(MessageResponse::from(msg))))
}

pub async fn list_messages(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Path(conversation_id): Path<Uuid>,
    Query(query): Query<ListMessagesQuery>,
) -> Result<Json<Vec<MessageResponse>>, ApiError> {
    let caller_id = extract_caller_id(&headers)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);

    let conv = sqlx::query_as::<_, ConversationRow>(
        r#"
        SELECT
            id, listing_id, buyer_id, seller_id,
            last_message_at, buyer_unread_count, seller_unread_count
        FROM conversations
        WHERE id = $1
        "#,
    )
    .bind(conversation_id)
    .fetch_optional(&db)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?
    .ok_or(ApiError::NotFound)?;

    if conv.buyer_id != caller_id && conv.seller_id != caller_id {
        return Err(ApiError::Forbidden);
    }
    
    let rows = sqlx::query_as::<_, MessageRow>(
        r#"
        SELECT
            id, conversation_id, sender_id, msg_type, body,
            offer_amount_minor, offer_status, created_at
        FROM messages
        WHERE conversation_id = $1
        ORDER BY created_at DESC
        LIMIT $2
        "#,
    )
    .bind(conversation_id)
    .bind(limit)
    .fetch_all(&db)
    .await
    .map_err(|e| ApiError::Internal(e.into()))?;

    Ok(Json(rows.into_iter().map(MessageResponse::from).collect()))
}