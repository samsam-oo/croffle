import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { openOptions, pickOption } from "../../test/select";
import { ConsentPage } from "./ConsentPage";

/** Not real credentials; only prove what each request carries. */
const KEY = "fake-device-key-for-tests-only";
const REQUEST = "cd".repeat(32);
const CALLBACK = "https://app.example.com/oauth/callback";
const RETURN = `${CALLBACK}?code=fake-code&state=fake-state`;

const APP = {
  client_name: "Helper",
  redirect_uri: CALLBACK,
  bots: [
    { id: 1, name: "Research" },
    { id: 2, name: "Inbox" },
  ],
  scopes: ["messages:write", "messages:read", "tasks:create"],
};

type Reply = readonly [status: number, body: unknown];

/** The engine: what it answers to each operation, and the answers it got. */
const server = {
  inspect: [200, APP] as Reply,
  answer: [200, { redirect_uri: RETURN }] as Reply,
  /** Every request but `inspect`. */
  answers: [] as unknown[],
};

beforeEach(() => {
  server.inspect = [200, APP];
  server.answer = [200, { redirect_uri: RETURN }];
  server.answers = [];
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    expect(path).toBe("/api/connect/consent");
    expect(new Headers(init.headers).get("Authorization")).toBe(
      `Bearer ${KEY}`,
    );
    const body = JSON.parse(init.body as string) as Record<string, unknown>;
    expect(body["request"]).toBe(REQUEST);
    const inspecting = body["op"] === "inspect";
    if (!inspecting) {
      server.answers.push(body);
    }
    const [status, reply] = inspecting ? server.inspect : server.answer;
    return Promise.resolve(new Response(JSON.stringify(reply), { status }));
  });
});

function open() {
  const onLeave = vi.fn<(url: string) => void>();
  const onClose = vi.fn<() => void>();
  render(
    <StrictMode>
      <ConsentPage
        deviceKey={KEY}
        request={REQUEST}
        onLeave={onLeave}
        onClose={onClose}
      />
    </StrictMode>,
  );
  return { user: userEvent.setup(), onLeave, onClose };
}

const CHAT = "Chat with the bot, with full access";
const allow = () => screen.findByRole("button", { name: "Allow access" });
const botField = () => screen.getByRole("combobox", { name: "Bot to connect" });

describe("ConsentPage", () => {
  it("allows only the bot and permissions the owner picked, once", async () => {
    const { user, onLeave } = open();
    const button = await allow();
    expect(
      screen.getByRole("heading", { name: "Connect Helper?" }),
    ).toHaveFocus();
    expect(screen.getByText("Not verified")).toBeInTheDocument();
    expect(screen.getByText("Returns to app.example.com")).toBeInTheDocument();
    expect(screen.getByText(CALLBACK)).toBeInTheDocument();

    // No bot is assumed, not even the first.
    await user.click(button);
    expect(screen.getByRole("alert")).toHaveTextContent("Choose a bot first.");
    expect(botField()).toHaveFocus();
    expect(server.answers).toEqual([]);

    await pickOption(user, botField(), "Inbox");
    expect(botField().textContent).toBe("Inbox");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("checkbox", { name: "Read the messages you send it" }),
    );
    await user.dblClick(button);

    expect(
      await screen.findByRole("heading", { name: "Returning to Helper" }),
    ).toBeInTheDocument();
    expect(server.answers).toEqual([
      {
        op: "allow",
        request: REQUEST,
        bot_id: 2,
        scopes: ["messages:write", "tasks:create"],
      },
    ]);
    expect(onLeave).toHaveBeenCalledExactlyOnceWith(RETURN);
  });

  it("leaves full chat off until the owner turns it on, saying what it gives", async () => {
    server.inspect = [
      200,
      { ...APP, scopes: ["messages:read", "questions:ask", "tasks:read"] },
    ];
    server.answer = [503, { error: "unavailable" }];
    const { user } = open();
    const button = await allow();
    const [first] = screen.getAllByRole("checkbox");
    const chat = screen.getByRole("checkbox", { name: CHAT });
    expect(chat).toBe(first);
    expect(chat).not.toBeChecked();
    expect(chat).toHaveAccessibleDescription(
      /Auto runs actions without asking.*Private data may reach the app/u,
    );
    expect(screen.getByText(/^Chat is off/u)).toBeInTheDocument();
    expect(screen.getByText(/reconnect the app/u)).toBeInTheDocument();
    await pickOption(user, botField(), "Inbox");
    await user.click(button);
    await screen.findByRole("alert");

    server.answer = [200, { redirect_uri: RETURN }];
    await user.click(chat);
    expect(screen.queryByText(/^Chat is off/u)).not.toBeInTheDocument();
    await user.click(button);
    await screen.findByRole("heading", { name: "Returning to Helper" });
    const choice = { op: "allow", request: REQUEST, bot_id: 2 };
    expect(server.answers).toEqual([
      { ...choice, scopes: ["messages:read", "tasks:read"] },
      {
        ...choice,
        scopes: ["messages:read", "questions:ask", "tasks:read"],
        enable_chat: true,
      },
    ]);
  });

  it("says that searching knowledge is separate from chat, and lets it be refused", async () => {
    server.inspect = [
      200,
      { ...APP, scopes: ["messages:read", "knowledge:read"] },
    ];
    const { user } = open();
    const button = await allow();
    const knowledge = screen.getByRole("checkbox", {
      name: "Search the bot's memory and knowledge documents",
    });
    expect(knowledge).toBeChecked();
    expect(knowledge).toHaveAccessibleDescription(/doesn't limit chat/u);
    await user.click(knowledge);
    await pickOption(user, botField(), "Inbox");
    await user.click(button);
    await screen.findByRole("heading", { name: "Returning to Helper" });
    expect(server.answers).toEqual([
      { op: "allow", request: REQUEST, bot_id: 2, scopes: ["messages:read"] },
    ]);
  });

  it("explains no permission an app did not ask for", async () => {
    open();
    await allow();
    expect(
      screen.queryByText(/Private data may reach|doesn't limit chat/u),
    ).not.toBeInTheDocument();
  });

  it("connects an app that asks for nothing, which reads only the bot's name", async () => {
    server.inspect = [200, { ...APP, scopes: [] }];
    const { user } = open();
    const button = await allow();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    expect(
      screen.getByText(/^The app can always read the bot's name\./u),
    ).toBeInTheDocument();
    await pickOption(user, botField(), "Inbox");
    await user.click(button);
    await screen.findByRole("heading", { name: "Returning to Helper" });
    expect(server.answers).toEqual([
      { op: "allow", request: REQUEST, bot_id: 2, scopes: [] },
    ]);
  });

  it("denies without a bot and tells the app", async () => {
    const denied = `${CALLBACK}?error=access_denied`;
    server.answer = [200, { redirect_uri: denied }];
    const { user, onLeave } = open();
    await user.click(await screen.findByRole("button", { name: "Deny" }));

    await screen.findByRole("heading", { name: "Returning to Helper" });
    expect(server.answers).toEqual([{ op: "deny", request: REQUEST }]);
    expect(onLeave).toHaveBeenCalledExactlyOnceWith(denied);
  });

  it.each([
    "https://other.example.com/oauth/callback?code=fake-code",
    "https://app.example.com/elsewhere?code=fake-code",
    "https://app.example.com@other.example.com/oauth/callback",
    "javascript:alert(1)",
  ])("never opens %s instead of the address shown", async (address) => {
    server.answer = [200, { redirect_uri: address }];
    const { user, onLeave } = open();
    await user.click(await screen.findByRole("button", { name: "Deny" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "different address",
    );
    expect(onLeave).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "Allow access" }),
    ).not.toBeInTheDocument();
  });

  it.each([
    { redirect_uri: "http://app.example.com/callback" },
    { redirect_uri: "https://user@app.example.com/callback" },
    { redirect_uri: "javascript:alert(1)" },
    { scopes: ["messages:write", "unknown:scope"] },
  ])("offers no choice for a request it cannot show: %o", async (patch) => {
    server.inspect = [200, { ...APP, ...patch }];
    open();
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Allow access" }),
    ).not.toBeInTheDocument();
  });

  it("strips characters that could disguise the app's name", async () => {
    server.inspect = [
      200,
      {
        ...APP,
        client_name: "\u202eHel\u200bper\n",
        redirect_uri: "http://127.0.0.1:43123/callback",
      },
    ];
    open();
    await allow();
    expect(screen.getByRole("heading").textContent).toBe("Connect Helper?");
    expect(
      screen.getByText("Returns to an app on this device"),
    ).toBeInTheDocument();
  });

  it("tells bots of the same name apart", async () => {
    server.inspect = [
      200,
      {
        ...APP,
        bots: [
          { id: 1, name: "Research" },
          { id: 5, name: "Research" },
        ],
      },
    ];
    const { user } = open();
    await allow();
    const options = await openOptions(user, botField());
    expect(options.map((option) => option.textContent)).toEqual([
      "Choose a bot",
      "Research (1)",
      "Research (2)",
    ]);
    await pickOption(user, botField(), "Research (2)");
    await user.click(await allow());
    await screen.findByRole("heading", { name: "Returning to Helper" });
    expect(server.answers).toEqual([expect.objectContaining({ bot_id: 5 })]);
  });

  it("ends with a used or expired request", async () => {
    server.inspect = [409, { error: "conflict" }];
    const { user, onClose } = open();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Start again from the app.",
    );
    expect(
      screen.queryByRole("button", { name: "Try again" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open croffle" }));
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("keeps the choices when an answer fails for now", async () => {
    server.answer = [503, { error: "unavailable" }];
    const { user, onLeave } = open();
    const button = await allow();
    await pickOption(user, botField(), "Inbox");
    await user.click(
      screen.getByRole("checkbox", { name: "Request tasks for you to accept" }),
    );
    await user.click(button);
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(onLeave).not.toHaveBeenCalled();

    server.answer = [200, { redirect_uri: RETURN }];
    await user.click(button);
    await screen.findByRole("heading", { name: "Returning to Helper" });
    const choice = {
      op: "allow",
      request: REQUEST,
      bot_id: 2,
      scopes: ["messages:write", "messages:read"],
    };
    expect(server.answers).toEqual([choice, choice]);
  });
});
