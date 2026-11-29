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
    )
);