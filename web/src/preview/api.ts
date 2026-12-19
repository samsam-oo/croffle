/**
 * Static stand-in for the engine's JSON API inside the DEV design preview
 * frame: Settings reads fixed AI and OLLO answers; every other request is
 * refused with `503 {"error":"unavailable"}`. Never calls the real `fetch`.
 */
const AI = {
  accounts: [
    {
      id: 1,
      provider: "codex",
      label: "Work",
      status: "signed_in",
      last_check: 1_797_638_400,
      account_label: "designer@example.com",
    },
    {
      id: 2,
      provider: "claude",
      label: "Personal",
      status: "signed_out",
      last_check: null,
      account_label: null,
    },
  ],
  bots: [1, 2, 3, 4, 5].map((id) => ({
    bot_id: id,
    provider: id === 1 ? "codex" : id === 2 ? "claude" : "echo",
    model: "",
    accounts: id <= 2 ? [id] : [],
  })),
};
const STATIC: Readonly<Record<string, unknown>> = {
  "/api/ai": AI,
  "/api/hosted": { configured: false, logged_in: false },
};

/** Replaces `fetch` in this frame; call before any app UI. */
export function installFixtureApi(): void {
  window.fetch = (input, init) => {
    const url = new URL(
      input instanceof Request ? input.url : input,
      window.location.href,
    );
    const found =
      (init?.method ?? "GET") === "GET" && url.origin === window.location.origin
        ? STATIC[url.pathname]
        : undefined;
    return Promise.resolve(
      new Response(JSON.stringify(found ?? { error: "unavailable" }), {
        status: found === undefined ? 503 : 200,
        headers: { "Content-Type": "application/json" },
      }),
    );
  };
}
