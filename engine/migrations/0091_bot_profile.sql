-- Identity text and the profile revision live on the existing SOUL document.
-- Keep the validated base64 JPEG out of documents, history and model context.
-- Only an explicit rename makes the roster name authoritative in a direct chat;
-- an untouched bot may already have an identity in its SOUL.
ALTER TABLE croffle.bots
    ADD COLUMN profile_photo text NOT NULL DEFAULT ''
        CHECK (octet_length(profile_photo) <= 43692),
    ADD COLUMN profile_named boolean NOT NULL DEFAULT false;
