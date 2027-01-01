import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { changed } from "../connection/changes";
import { BotBrowserProxy } from "./BotBrowserProxy";

/** Not a real key; only proves which device a request is from. */
const KEY = "fake-device-key-for-tests-only";
const SERVER = "http://proxy.example.com:8080";
const SECRET = "fake-proxy-password";

type Body = Record<string, unknown>;

/** An in-memory engine for the proxy of bot 2. */
const engine = {
  proxy: { server: "", username: "", has_password: false },
  saves: [] as Body[],
};

beforeEach(() => {
  engine.proxy = { server: "", username: "", has_password: false };
  engine.saves = [];
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    const body = JSON.parse(init.body as string) as Body;
    if (path !== "/api/bots/profile" || body["bot_id"] !== 2) {
      return Promise.resolve(Response.json({}, { status: 400 }));
    }
    if (body["op"] === "save_proxy") {
      engine.saves.push(body);
      const password = body["password"];
      engine.proxy = {
        server: body["server"] as string,
        username: body["username"] as string,
        has_password:
          password === undefined ? engine.proxy.has_password : password !== "",
      };
    }
    return Promise.resolve(Response.json(engine.proxy));
  });
});

async function open() {
  const user = userEvent.setup();
  render(<BotBrowserProxy engineKey={KEY} botId={2} />);
  return {
    user,
    address: await screen.findByLabelText("Address"),
    username: screen.getByLabelText("Username (optional)"),
    password: screen.getByLabelText("Password (optional)"),
    save: screen.getByRole("button", { name: "Save" }),
  };
}

function saved(has_password = true) {
  engine.proxy = { server: SERVER, username: "scout", has_password };
}

const sent = (fields: Body) => ({ op: "save_proxy", bot_id: 2, ...fields });

describe("a bot's browser proxy", () => {
  it("saves a canonical address and forgets the password it sent", async () => {
    const { user, address, username, password, save } = await open();
    expect(save).toBeDisabled();
    await user.type(address, " PROXY.Example.com:080/ ");
    await user.type(username, "scout");
    await user.type(password, SECRET);
    await user.click(save);

    expect(await screen.findByText("Saved")).toBeVisible();
    expect(engine.saves).toEqual([
      sent({
        server: "http://proxy.example.com:80",
        username: "scout",
        password: SECRET,
      }),
    ]);
    expect(address).toHaveValue("http://proxy.example.com:80");
    expect(password).toHaveValue("");
    expect(document.documentElement.outerHTML).not.toContain(SECRET);
    expect(password).toHaveAccessibleDescription(/A password is saved/u);
  });

  it.each([
    ["proxy.example.com", /with a host and port/u],
    ["ftp://proxy.example.com:21", /http, https or socks5/u],
    ["http://proxy.example.com:65536", /with a host and port/u],
    ["http://a.example.com,b.example.com:80", /with a host and port/u],
    ["http://user:pass@proxy.example.com:80", /Leave out/u],
    ["http://proxy.example.com:80/path", /Leave out/u],
    ["http://proxy.example.com:80?q", /Leave out/u],
    ["localhost.:8080", /localhost/u],
    ["socks5://127.1:1080", /localhost/u],
    ["http://169.254.1.1:80", /localhost/u],
    ["http://0.0.0.0:80", /localhost/u],
    ["http://[::1]:80", /localhost/u],
    ["http://[fe80::1]:80", /localhost/u],
    ["http://[::ffff:127.0.0.1]:80", /localhost/u],
  ])("refuses %s without sending it", async (value, reason) => {
    const { user, address, save } = await open();
    await user.click(address);
    await user.paste(value);
    await user.click(save);
    expect(address).toHaveAccessibleDescription(reason);
    expect(address).toHaveFocus();
    expect(engine.saves).toEqual([]);
  });

  it.each([
    ["socks5://proxy.example.com:1080", "scout", SECRET, /SOCKS5/u],
    [SERVER, "sc:out", "", /can’t contain/u],
    [SERVER, "", SECRET, /Enter the username/u],
  ])(
    "refuses credentials that do not fit: %s %s",
    async (server, name, secret, reason) => {
      const { user, address, username, password, save } = await open();
      await user.type(address, server);
      if (name !== "") await user.type(username, name);
      if (secret !== "") await user.type(password, secret);
      await user.click(save);
      expect(username).toHaveAccessibleDescription(reason);
      expect(engine.saves).toEqual([]);
    },
  );

  it("keeps the saved password for the same proxy spelled otherwise", async () => {
    saved();
    const { user, address, password, save } = await open();
    expect(password).toHaveValue("");
    await user.clear(address);
    await user.type(address, "proxy.example.com:8080");
    expect(password).toHaveAccessibleDescription(/A password is saved/u);
    await user.click(save);
    expect(await screen.findByText("Saved")).toBeVisible();
    expect(engine.saves).toEqual([sent({ server: SERVER, username: "scout" })]);
  });

  it("drops the saved password with another address, and says so", async () => {
    saved();
    const { user, address, password, save } = await open();
    await user.clear(address);
    await user.type(address, "https://other.example.com:8443");
    expect(password).toHaveAccessibleDescription(/isn’t kept/u);
    await user.click(save);
    expect(await screen.findByText("Saved")).toBeVisible();
    expect(engine.saves).toEqual([
      sent({
        server: "https://other.example.com:8443",
        username: "scout",
        password: "",
      }),
    ]);
  });

  it("removes the proxy with its credentials when the address is emptied", async () => {
    saved();
    const { user, address, username, save } = await open();
    await user.clear(address);
    expect(address).toHaveAccessibleDescription(/removes the proxy/u);
    await user.click(save);
    expect(await screen.findByText("Saved")).toBeVisible();
    expect(engine.saves).toEqual([
      sent({ server: "", username: "", password: "" }),
    ]);
    expect(username).toHaveValue("");
  });

  it("follows a change from another device, but never over what was typed", async () => {
    const { user, address, save } = await open();
    saved(false);
    act(() => {
      changed(KEY, [RpcMethod.BOT_PROFILE]);
    });
    await waitFor(() => {
      expect(address).toHaveValue(SERVER);
    });

    await user.type(address, "1");
    engine.proxy = { ...engine.proxy, username: "other" };
    act(() => {
      changed(KEY, [RpcMethod.BOT_PROFILE]);
    });
    const reload = await screen.findByRole("button", {
      name: "Discard and reload",
    });
    expect(address).toHaveValue(`${SERVER}1`);
    expect(save).toBeDisabled();
    await user.click(reload);
    expect(address).toHaveValue(SERVER);
    expect(screen.getByLabelText("Username (optional)")).toHaveValue("other");
    expect(engine.saves).toEqual([]);
  });
});
