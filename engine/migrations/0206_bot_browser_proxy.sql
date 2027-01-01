-- The proxy of a bot's browser (engine/crates/services/src/nodes/browser/proxy.rs).
-- Empty: the browser connects directly.
--
-- browser_proxy: the canonical address, `<scheme>://<host>:<port>`.
-- browser_proxy_generation: names the sealed file of the password in the AI
-- home; null without one. The password itself is never here.
--
-- croffle.bots stays without them: only the code above names these columns, on
-- the table, whose policy and grants cover new columns. The constant defaults
-- fill existing bots without rewriting the table.
ALTER TABLE croffle.bot_records
    ADD COLUMN browser_proxy text NOT NULL DEFAULT '' CONSTRAINT browser_proxy_valid CHECK (
        browser_proxy = '' OR (
            octet_length(browser_proxy) <= 300
            AND browser_proxy ~
                '^(http|https|socks5)://([a-z0-9._-]+|\[[0-9a-f:]+\]):[1-9][0-9]{0,4}$'
        )
    ),
    ADD COLUMN browser_proxy_username text NOT NULL DEFAULT ''
        CONSTRAINT browser_proxy_username_valid CHECK (
            octet_length(browser_proxy_username) <= 255
            AND browser_proxy_username !~ '[\u0001-\u001f\u007f:]'
        ),
    ADD COLUMN browser_proxy_generation text CONSTRAINT browser_proxy_generation_valid CHECK (
        browser_proxy_generation ~ '^[0-9a-f]{64}$'
    ),
    -- Chromium signs in to no SOCKS proxy, and a password needs a username.
    ADD CONSTRAINT browser_proxy_sign_in CHECK (
        (browser_proxy_username = '' OR browser_proxy ~ '^https?:')
        AND (browser_proxy_generation IS NULL OR browser_proxy_username <> '')
    );
