CREATE EXTENSION IF NOT EXISTS "uuid-ossp";
CREATE EXTENSION IF NOT EXISTS "postgis";

CREATE TYPE user_status AS ENUM ('active', 'shadowbanned', 'suspended');
CREATE TYPE listing_kind AS ENUM ('user_item', 'service');
CREATE TYPE item_condition AS ENUM ('brand_new', 'like_new', 'good', 'fair');
CREATE TYPE service_mode AS ENUM ('in_person', 'remote', 'at_provider');
CREATE TYPE listing_status AS ENUM ('draft', 'pending_review', 'active', 'sold', 'expired', 'rejected');
CREATE TYPE message_type AS ENUM ('text', 'offer', 'image', 'location_pin', 'system_notice');
CREATE TYPE offer_status AS ENUM ('pending', 'accepted', 'declined');
CREATE TYPE report_target_type AS ENUM ('listing', 'user', 'message');
CREATE TYPE report_status AS ENUM ('open', 'reviewing', 'resolved', 'dismissed');


CREATE TABLE users (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    phone VARCHAR(32) UNIQUE NOT NULL,
    phone_verified_at TIMESTAMPTZ,
    email VARCHAR(255) UNIQUE,
    email_verified_at TIMESTAMPTZ,
    display_name VARCHAR(120) NOT NULL,
    kyc_verified BOOLEAN NOT NULL DEFAULT FALSE,
    show_phone_publicly BOOLEAN NOT NULL DEFAULT FALSE,
    status user_status NOT NULL DEFAULT 'active',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
);

CREATE TABLE listings (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    seller_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind listing_kind NOT NULL,
    category_slug VARCHAR(80) NOT NULL,
    title VARCHAR(160) NOT NULL,
    slug VARCHAR(200) UNIQUE NOT NULL,
    description TEXT NOT NULL,
    price_minor BIGINT,
    currency VARCHAR(8) NOT NULL DEFAULT 'NPR',
    is_negotiable BOOLEAN NOT NULL DEFAULT TRUE,
    condition item_condition,
    service_mode service_mode,
    service_area_km INTEGER,
    city VARCHAR(100) NOT NULL,
    district VARCHAR(100),
    location GEOGRAPHY(Point, 4326) NOT NULL,
    status listing_status NOT NULL DEFAULT 'pending_review',
    is_featured BOOLEAN NOT NULL DEFAULT FALSE,
    featured_until TIMESTAMPTZ,
    views_count BIGINT NOT NULL DEFAULT 0 CHECK (views_count >= 0),
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),

    CONSTRAINT chk_price_non_negative CHECK (price_minor IS NULL OR price_minor >= 0),
    CONSTRAINT chk_service_area_positive CHECK (service_area_km IS NULL OR service_area_km >= 0),
    CONSTRAINT chk_kind_attributes CHECK (
        (kind = 'used_item' AND condition IS NOT NULL) OR
        (kind = 'service' AND service_mode IS NOT NULL)
    ),
);

CREATE INDEX idx_listing_active_feed
    ON listings (is_featured DESC, created_at DESC)
    WHERE status = 'active';

CREATE INDEX idx_listings_category_status
    ON listings (category_slug, status, created_at DESC);

CREATE INDEX idx_listings_seller
    ON listings (seller_id, created_at DESC);

CREATE INDEX idx_listings_location_gist
    ON listings USING GIST (location);

CREATE TABLE conversations (
    id UUID PRIMARY KEY DEFAULT REFERENCES listings(id) ON DELETE CASCADE,
    listing_id UUID NOT NULL REFERENCES listings(id) ON DELETE CASCADE,
    buyer_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    seller_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    last_message_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    buyer_unread_count INTEGER NOT NULL DEFAULT 0 CHECK (buyer_unread_count >= 0),
    seller_unread_count INTEGER NOT NULL DEFAULT 0 CHECK (seller_unread_count >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),

    CONSTRAINT uq_conversation_listing_buyer UNIQUE (listing_id, buyer_id),
    CONSTRAINT chk_distinct_participants CHECK (buyer_id <> seller_id),
);

CREATE TABLE messages (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    sender_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    msg_type message_type NOT NULL DEFAULT 'text',
    body TEXT NOT NULL,
    offer_amount_minor BIGINT CHECK (offer_amount_minor IS NULL OR offer_amount_minor >= 0),
    offer_status offer_status,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
);

CREATE INDEX idx_messages_conversation_time
    ON messages (conversation_id, created_at DESC);

CREATE TABLE phone_reveal_logs (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    listing_id UUID NOT NULL REFERENCES listings(id) ON DELETE CASCADE,
    viewer_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    seller_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    ip_hash VARCHAR(128) NOT NULL,
    revealed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
);

CREATE INDEX idx_phone_reveals_viewer_time
    ON phone_reveal_logs (viewer_id, revealed_at DESC);

CREATE TABLE abuse_reports (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    reporter_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    target_type report_target_type NOT NULL,
    target_id UUID NOT NULL,
    reason VARCHAR(80) NOT NULL,
    details TEXT,
    status report_status NOT NULL DEFAULT 'open',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
);

