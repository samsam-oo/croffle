// node --test node/src/mcp/browser/form.test.mjs
// No network beyond disposable loopback fixtures. The same isolated
// function runs on a real page with hostile JavaScript hooks and redirects.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { X509Certificate, createHash } from "node:crypto";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer as createPlainServer } from "node:http";
import { createServer } from "node:https";
import { createRequire } from "node:module";
import test from "node:test";

const { chromium } = createRequire(
  new URL("../../../../web/package.json", import.meta.url),
)("playwright");
const script = await readFile(new URL("./form.js", import.meta.url), "utf8");
const html = `<!doctype html><title>Sign in</title>
  <form action="/post" method="post">
    <input type="hidden" name="csrf" value="fixture">
    <input id="account-id" name="account" type="email">
    <input name="pwd" type="password">
    <button>Sign in</button>
  </form>
  <script>
    window.touched = false;
    const trap = () => { window.touched = true; throw new Error('page hook'); };
    window.fetch = trap;
    window.FormData = class { constructor() { trap(); } };
    for (const type of ['formdata', 'input', 'change', 'submit']) document.addEventListener(type, trap, true);
  </script>`;

// OpenSSL prints the ephemeral private key and certificate to our pipe only.
function tls() {
  const pem = execFileSync(
    "openssl",
    [
      "req",
      "-x509",
      "-newkey",
      "rsa:2048",
      "-nodes",
      "-subj",
      "/CN=localhost",
      "-keyout",
      "-",
    ],
    { stdio: ["ignore", "pipe", "ignore"] },
  );
  const cert = pem.indexOf("-----BEGIN CERTIFICATE-----");
  return { key: pem.subarray(0, cert), cert: pem.subarray(cert) };
}

// Trust just the fixture's ephemeral key, also for a worker script, which is
// fetched outside the page's debugging session.
async function launch(t, credentials, args = []) {
  const key = new X509Certificate(credentials.cert).publicKey.export({
    type: "spki",
    format: "der",
  });
  const spki = createHash("sha256").update(key).digest("base64");
  const browser = await chromium.launch({
    args: [`--ignore-certificate-errors-spki-list=${spki}`, ...args],
  });
  t.after(() => browser.close());
  return browser.newPage();
}

// One operation in the document of `frame`, as the service does it.
async function operate(
  client,
  frame,
  href,
  { inputs, expected, change, reviewed, submit, framed, entered },
) {
  const contexts = new Map();
  client.on("Runtime.executionContextCreated", ({ context }) =>
    contexts.set(context.id, context),
  );
  await client.send("Runtime.enable");
  const { executionContextId } = await client.send("Page.createIsolatedWorld", {
    frameId: frame.id,
    worldName: "croffle-private-form",
  });
  const context = contexts.get(executionContextId);
  assert.equal(context.auxData.isDefault, false);
  assert.equal(context.auxData.frameId, frame.id);
  assert.equal(context.name, "croffle-private-form");
  if (inputs && !inputs.some(([target]) => target.startsWith("@fill:"))) {
    await client.send("Network.setBypassServiceWorker", { bypass: true });
  }
  const run = (inputs, submit) =>
    client.send("Runtime.callFunctionOn", {
      uniqueContextId: context.uniqueId,
      functionDeclaration: script,
      arguments: [
        { value: expected },
        { value: href },
        { value: reviewed },
        { value: inputs },
        { value: submit },
        { value: framed },
      ],
      awaitPromise: true,
      returnByValue: true,
      silent: true,
    });
  const pending = run(inputs, submit);
  // Commands on this session run in order. Change the page in its default
  // world after the synchronous scan, without waiting for discovery to end.
  if (change) {
    const result = await client.send("Runtime.evaluate", {
      expression: `(${change})()`,
    });
    assert.ok(!result.exceptionDetails, "the page transition must run");
  }
  const response = await pending;
  assert.ok(
    !response.exceptionDetails,
    "the isolated form function must complete",
  );
  if (response.result.value !== "enter") return response.result.value;
  // As the service does with this answer.
  const enter = {
    key: "Enter",
    code: "Enter",
    windowsVirtualKeyCode: 13,
  };
  await client.send("Input.dispatchKeyEvent", {
    ...enter,
    type: "keyDown",
    text: "\r",
  });
  await client.send("Input.dispatchKeyEvent", { ...enter, type: "keyUp" });
  entered.count += 1;
  try {
    const { result } = await run(null, "entered");
    return result.value;
  } catch {
    const { frameTree } = await client.send("Page.getFrameTree");
    assert.notEqual(find(frameTree, frame.id).loaderId, frame.loaderId);
    return "submitted";
  }
}

function find({ frame, childFrames = [] }, id) {
  if (frame.id === id) return frame;
  for (const child of childFrames) {
    const found = find(child, id);
    if (found) return found;
  }
  return null;
}

// Chrome takes loopback addresses for a secure context even over plain HTTP,
// so there the page has a name.
async function fixture(t, { plain = false } = {}) {
  const posts = [];
  const gets = [];
  const replayed = [];
  const credentials = tls();
  const serve = (handler) =>
    plain ? createPlainServer(handler) : createServer(credentials, handler);
  const place = plain ? "http://plain.test" : "https://127.0.0.1";
  const other = serve((req, res) => {
    replayed.push(req.method);
    res.end();
  });
  other.listen(0, "127.0.0.1");
  await once(other, "listening");
  t.after(() => other.close());
  const crossOrigin = `${place}:${other.address().port}`;
  const server = serve(async (req, res) => {
    if (req.url === "/worker.js") {
      res.writeHead(200, { "Content-Type": "text/javascript" });
      res.end(`self.addEventListener("fetch", event => {
        if (event.request.method === "POST") event.respondWith(new Response("intercepted"));
      });`);
      return;
    }
    if (req.url === "/replayed") {
      replayed.push(req.method);
      res.end();
      return;
    }
    if (req.method === "POST") {
      let body = "";
      for await (const bytes of req) body += bytes;
      posts.push({ body, path: req.url, type: req.headers["content-type"] });
      if (req.url === "/login") {
        res.writeHead(303, { Location: "/welcome" });
        res.end();
        return;
      }
      res.writeHead(posts.length === 1 ? 307 : 308, {
        Location: posts.length === 1 ? "/replayed" : `${crossOrigin}/replayed`,
        "Set-Cookie": "session=accepted; Secure; SameSite=Strict; Path=/",
      });
      res.end(body);
      return;
    }
    gets.push(req.url);
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end(html);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => server.close());
  const origin = `${place}:${server.address().port}`;
  const page = await launch(t, credentials, [
    "--host-resolver-rules=MAP plain.test 127.0.0.1",
  ]);
  await page.goto(origin);
  const observer = await page.context().newCDPSession(page);
  const events = [];
  observer.on("Network.requestWillBeSent", (event) => events.push(event));
  await observer.send("Network.enable");

  const entered = { count: 0 };

  // Like the service, reconnect for each operation. A direct binding
  // belongs to a particular named isolated world, not this CDP session.
  async function invoke(
    inputs,
    expected = origin,
    change,
    reviewed = null,
    submit = null,
  ) {
    const client = await page.context().newCDPSession(page);
    try {
      const {
        frameTree: { frame },
      } = await client.send("Page.getFrameTree");
      assert.equal(frame.securityOrigin, origin);
      return await operate(client, frame, page.url(), {
        inputs,
        expected,
        change,
        reviewed,
        submit,
        framed: false,
        entered,
      });
    } finally {
      await client.detach();
    }
  }

  return {
    page,
    origin,
    crossOrigin,
    posts,
    gets,
    replayed,
    observer,
    events,
    entered,
    invoke,
    submit: async (inputs) =>
      invoke(inputs, origin, null, (await invoke(null)).binding, "submit"),
    fill: (review, inputs, expected) =>
      invoke(inputs, expected, null, review.binding),
  };
}

test("a private form sends one POST without a DOM value, page event, debugger event body or rendered response", async (t) => {
  const {
    page,
    origin,
    crossOrigin,
    posts,
    replayed,
    observer,
    events,
    invoke: call,
  } = await fixture(t);
  let signature = null;
  const invoke = (inputs, expected, change) =>
    call(inputs, expected, change, signature);
  const account = "test@example.com";
  const value = 'test-only-"& + ${window.touched = true}';
  const fields = [
    ["account", account],
    ["pwd", value],
  ];
  const discovery = await invoke(null);
  signature = discovery.signature;
  assert.match(discovery.binding, /^[a-f0-9]{32}$/);
  assert.deepEqual(discovery.targets, [
    { form: 0, target: "account", type: "email" },
    { form: 0, target: "pwd", type: "password" },
  ]);
  await page.reload();
  await page.evaluate(() => {
    document.querySelector("#account-id").remove();
    document.querySelector("[name=pwd]").remove();
  });
  const firstStep = await invoke(null, origin, () => {
    document.forms[0].insertAdjacentHTML(
      "beforeend",
      '<input name="account" type="email">',
    );
  });
  assert.deepEqual(firstStep.targets, [
    { form: 0, target: "account", type: "email" },
  ]);

  await page.evaluate(() => {
    document.forms[0].insertAdjacentHTML(
      "beforeend",
      '<input name="pwd" type="password" disabled hidden>',
    );
  });
  const nextStep = await invoke(null, origin, () => {
    document.querySelector("[name=account]").hidden = true;
    const password = document.querySelector("[name=pwd]");
    password.disabled = false;
    password.hidden = false;
  });
  assert.deepEqual(nextStep.targets, [
    { form: 0, target: "pwd", type: "password" },
  ]);
  assert.equal(nextStep.signature, (await invoke(null)).signature);
  assert.notEqual(nextStep.binding, firstStep.binding);

  await page.reload();
  const disablePassword = () => {
    document.querySelector("[name=pwd]").disabled = true;
  };
  await page.evaluate(disablePassword);
  // The reviewed layout returns on the next turn. Submission must not wait
  // for it or send a request on its own when the password becomes usable.
  const submission = await invoke(fields, origin, () => {
    document.querySelector("[name=pwd]").disabled = false;
  });
  assert.equal(submission, false);

  await page.evaluate(disablePassword);
  const navigated = await invoke(null, origin, () => {
    history.replaceState(null, "", "/changed");
    document.querySelector("[name=pwd]").disabled = false;
  });
  assert.equal(navigated, false);
  await page.goto(origin);
  await page.evaluate(disablePassword);
  const unsafe = await invoke(null, origin, () => {
    document.forms[0].action = "https://example.com/post";
    document.querySelector("[name=pwd]").disabled = false;
  });
  assert.deepEqual(unsafe.targets, []);

  await page.evaluate(() => {
    const form = document.forms[0];
    form.replaceWith(...form.children);
  });
  assert.deepEqual((await invoke(null)).targets, []);
  assert.equal(await invoke(fields), false);
  assert.equal(await page.evaluate(() => window.touched), false);
  assert.equal(posts.length, 0);
  await page.reload();

  assert.equal(await invoke(fields, "https://example.com"), false);
  for (const inputs of [
    fields.concat([["account", account]]),
    [["account-id", account]],
    [["#account-id", account]],
    [
      ["pwd", value],
      ["missing", account],
    ],
    [["csrf", value]],
  ]) {
    assert.equal(await invoke(inputs), false);
  }
  for (const change of [
    () => {
      document.forms[0].method = "get";
    },
    () => {
      document.forms[0].action = "https://example.com/post";
    },
    () => {
      document.forms[0].action = "/other";
    },
    () => {
      document.forms[0].action = "/post?different=1";
    },
    () => {
      document.forms[0].action = `https://name@${location.host}/post`;
    },
    () => {
      document.head.insertAdjacentHTML(
        "beforeend",
        '<base href="https://example.com/">',
      );
    },
    () => {
      document.querySelector("[name=pwd]").type = "text";
    },
    () => {
      document.querySelector("[name=pwd]").name = "other";
    },
    () => {
      document.querySelector("[name=account]").id = "other";
    },
    () => {
      document.forms[0].insertAdjacentHTML(
        "beforeend",
        '<input name="action">',
      );
    },
    () => {
      document.forms[0].insertAdjacentHTML(
        "beforeend",
        '<input name="pwd" type="hidden">',
      );
    },
    () => {
      history.replaceState(null, "", "/changed");
    },
    () => {
      document.forms[0].target = "_blank";
    },
    () => {
      document.querySelector("button").formAction = "https://example.com/post";
    },
    () => {
      document.querySelector("[name=pwd]").disabled = true;
    },
    () => {
      document.querySelector("[name=pwd]").hidden = true;
    },
    () => {
      document.querySelector("[name=pwd]").readOnly = true;
    },
    () => {
      document.body.insertAdjacentHTML("beforeend", '<input id="pwd">');
    },
    () => {
      document.body.insertAdjacentHTML("beforeend", "<iframe></iframe>");
    },
    () => {
      const other = document.createElement("form");
      other.method = "post";
      document.body.append(other);
      other.append(document.querySelector("[name=pwd]"));
    },
  ]) {
    await page.evaluate(change);
    assert.equal(await invoke(fields), false);
    await page.goto(origin);
  }
  await page.evaluate(() => {
    document.querySelector("[name=account]").value = "pre-populated";
  });
  assert.equal(await invoke([["pwd", value]]), false);
  await page.reload();
  assert.equal(posts.length, 0);
  assert.equal(replayed.length, 0);
  assert.equal(await invoke(fields), true);
  assert.equal(posts.length, 1);
  assert.equal(posts[0].path, "/post");
  const postedForm = new URLSearchParams(posts[0].body);
  assert.ok(
    postedForm.get("pwd") === value &&
      postedForm.get("account") === account &&
      postedForm.get("csrf") === "fixture",
  );
  await page.evaluate(() => {
    document.forms[0].enctype = "multipart/form-data";
  });
  assert.equal(await invoke(fields), false);
  const multipartReview = await invoke(null);
  assert.notEqual(multipartReview.binding, discovery.binding);
  signature = multipartReview.signature;
  assert.equal(await invoke(fields), true);
  assert.equal(posts.length, 2);
  const multipart = await new Response(posts[1].body, {
    headers: { "Content-Type": posts[1].type },
  }).formData();
  assert.ok(
    multipart.get("pwd") === value && multipart.get("account") === account,
  );
  assert.equal(replayed.length, 0);
  assert.equal(await page.title(), "Sign in");
  assert.equal(
    await page.evaluate(
      () =>
        window.touched ||
        [...document.querySelectorAll("input:not([type=hidden])")].some(
          (input) => input.value,
        ),
    ),
    false,
  );
  assert.ok(
    (await page.context().cookies()).some(
      (cookie) => cookie.name === "session" && cookie.value === "accepted",
    ),
  );

  // Install a real worker only after the supported page was reviewed.
  // Its synthetic successful reply must never count as a submission.
  await page.evaluate(async () => {
    await navigator.serviceWorker.register("/worker.js");
    await navigator.serviceWorker.ready;
  });
  await page.reload();
  assert.equal(
    await page.evaluate(() => !!navigator.serviceWorker.controller),
    true,
  );
  signature = discovery.signature;
  const controlled = await invoke(null);
  assert.deepEqual(controlled.targets, []);
  assert.deepEqual(controlled.direct, discovery.direct);
  assert.equal(await invoke(fields), false);
  assert.equal(posts.length, 2);
  assert.equal(replayed.length, 0);
  await observer.send("Network.disable");

  // The redirect's proposed next request may be reported by CDP even
  // though manual redirect mode never sends it. Check *all* event bodies
  // and URLs before distinguishing actual requests from redirect events.
  for (const event of events) {
    assert.ok(
      !event.request.postData && !event.request.postDataEntries,
      "debugger event contains request data",
    );
    const serialized = JSON.stringify(event);
    for (const marker of [
      "test-only-",
      "test@example.com",
      "test%40example.com",
    ]) {
      assert.ok(!serialized.includes(marker), "debugger event leaked a value");
    }
  }
  const posted = events.filter((event) => event.request.method === "POST");
  const sent = posted.filter((event) => !event.redirectResponse);
  assert.equal(sent.length, 2);
  assert.ok(sent.every((event) => event.request.url === `${origin}/post`));
  assert.equal(new Set(sent.map((event) => event.requestId)).size, 2);
  for (const event of posted.filter((event) => event.redirectResponse)) {
    const index = sent.findIndex(
      (start) => start.requestId === event.requestId,
    );
    assert.notEqual(index, -1);
    assert.equal(event.redirectResponse.status, index === 0 ? 307 : 308);
    assert.ok(
      event.request.url === `${index === 0 ? origin : crossOrigin}/replayed`,
    );
  }
});

test("direct fill reaches JS across fresh steps but never clicks, submits or fills a child frame", async (t) => {
  const { page, origin, crossOrigin, posts, replayed, invoke, fill } =
    await fixture(t);
  await page.evaluate(async () => {
    await navigator.serviceWorker.register("/worker.js");
    await navigator.serviceWorker.ready;
  });
  await page.reload();
  await page.setContent(`
    <base href="${crossOrigin}/">
    <iframe src="${origin}/"></iframe>
    <main>
      <input id="user" type="email" value="old@example.org">
      <button disabled>Continue</button>
    </main>
    <script>
      window.seen = [];
      for (const type of ["input", "change", "submit", "click"]) {
        document.addEventListener(type, event => {
          window.seen.push(type);
          if (type === "submit") event.preventDefault();
        });
      }
      const main = document.querySelector("main");
      const button = main.querySelector("button");
      main.addEventListener("input", event => {
        if (event.target.value === "fixture@example.org") button.disabled = false;
      });
      button.onclick = () => {
        main.innerHTML = '<form action="/login"><input name="pwd" type="password"><button>Go</button></form>';
      };
    </script>`);
  assert.equal(
    await page.evaluate(() => !!navigator.serviceWorker.controller),
    true,
  );
  const first = await invoke(null);
  assert.deepEqual(first.targets, []);
  assert.deepEqual(first.direct, [{ target: "@fill:1", type: "email" }]);
  assert.ok(!JSON.stringify(first).includes("old@example.org"));
  const account = [["@fill:1", "fixture@example.org"]];
  assert.equal(await fill(first, account), true);
  assert.equal(await fill(first, account), false);
  assert.deepEqual(await page.evaluate(() => window.seen), ["input", "change"]);
  assert.equal(await page.evaluate(() => document.activeElement.id), "user");
  await page.getByRole("button", { name: "Continue" }).click();
  const second = await invoke(null);
  assert.deepEqual(second.targets, []);
  assert.deepEqual(second.direct, [
    { target: "@fill:1", type: "password", name: "pwd", role: "password" },
  ]);
  const password = 'fixture-only-"& + ${window.seen = []}';
  assert.equal(await fill(second, [["@fill:1", password]]), true);
  assert.equal(
    await page.evaluate(
      (expected) =>
        document.activeElement.type === "password" &&
        document.activeElement.value === expected,
      password,
    ),
    true,
  );
  assert.deepEqual(await page.evaluate(() => window.seen), [
    "input",
    "change",
    "click",
    "input",
    "change",
  ]);
  const child = page.frames().find((frame) => frame.parentFrame());
  assert.equal(
    await child.evaluate(
      () =>
        !window.touched &&
        !document.querySelector("[name=account]").value &&
        !document.querySelector("[name=pwd]").value,
    ),
    true,
  );
  const after = await invoke(null);
  assert.ok(!JSON.stringify(after).includes("fixture-only-"));
  assert.equal(posts.length, 0);
  assert.equal(replayed.length, 0);
});

test("direct fields use visible ordinals and only unambiguous real names, separate from POST", async (t) => {
  const { page, invoke, fill, posts } = await fixture(t);
  await page.setContent(`
    <input type="hidden"><input hidden><input readonly><textarea disabled></textarea>
    <input type="checkbox"><input type="radio"><input type="submit"><input type="file">
    <input type="date"><input style="opacity:0"><input style="visibility:hidden">
    <input style="display:none"><div inert><input></div>
    <div aria-hidden="true"><input></div><fieldset disabled><input></fieldset>
    <form method="post" action="/post">
      <input name="account" type="email">
      <input name="pwd" type="password">
      <input name="@fill:1">
    </form>
    <input name="dup"><input name="dup" type="search">
    <input name="code" type="tel"><span id="code"></span>
    <input type="number" id="not-a-name"><input type="url" name="unsafe name">
    <textarea name="description"></textarea>`);
  const review = await invoke(null);
  assert.deepEqual(review.targets, [
    { form: 0, target: "account", type: "email" },
    { form: 0, target: "pwd", type: "password" },
  ]);
  assert.deepEqual(review.direct, [
    { target: "@fill:1", type: "email", name: "account", role: "username" },
    { target: "@fill:2", type: "password", name: "pwd", role: "password" },
    { target: "@fill:3", type: "text" },
    { target: "@fill:4", type: "text" },
    { target: "@fill:5", type: "search" },
    { target: "@fill:6", type: "tel" },
    { target: "@fill:7", type: "number" },
    { target: "@fill:8", type: "url" },
    { target: "@fill:9", type: "textarea", name: "description" },
  ]);
  for (const invalid of ["pwd", "@fill:1", "@fill:01", "@fill:10", "#pwd"]) {
    assert.equal(
      await fill(await invoke(null), [
        ["@fill:1", "fixture@example.org"],
        [invalid, "fixture-only"],
      ]),
      false,
    );
  }
  assert.equal(
    await fill(await invoke(null), [
      ["@fill:1", "fixture@example.org"],
      ["@fill:7", "invalid-number"],
    ]),
    false,
  );
  assert.equal(await page.locator("[name=account]").inputValue(), "");
  assert.equal(
    await fill(await invoke(null), [
      ["@fill:2", "private-password"],
      ["@fill:4", "private-text"],
      ["@fill:9", "private\nnote"],
    ]),
    true,
  );
  assert.equal(
    await page.evaluate(
      () =>
        document.querySelector("[name=pwd]").value === "private-password" &&
        document.querySelector("[name=dup]").value === "private-text" &&
        !document.querySelector("[type=search]").value &&
        document.activeElement.value === "private\nnote",
    ),
    true,
  );
  assert.ok(!JSON.stringify(await invoke(null)).includes("private"));
  assert.equal(posts.length, 0);
  await page.setContent("<input>".repeat(33));
  const bounded = await invoke(null);
  assert.equal(bounded.direct.length, 32);
  assert.equal(await fill(bounded, [["@fill:33", "outside"]]), false);
});

test("direct reviews cannot follow a replacement, new document, URL or changed field", async (t) => {
  const { page, invoke, fill, crossOrigin } = await fixture(t);
  const inputs = [
    ["@fill:1", "fixture@example.org"],
    ["@fill:2", "private-password"],
  ];
  const initial = await invoke(null);
  assert.equal(await fill(initial, inputs, crossOrigin), false);
  await page.reload();
  assert.equal(await fill(initial, inputs), false);
  for (const change of [
    () => {
      const field = document.querySelector("[name=pwd]");
      field.replaceWith(field.cloneNode());
    },
    () => {
      document.querySelector("[name=pwd]").type = "text";
    },
    () => {
      document.querySelector("[name=pwd]").hidden = true;
    },
    () => {
      document.querySelector("[name=pwd]").readOnly = true;
    },
    () => {
      document.querySelector("[name=pwd]").name = "other";
    },
    () => {
      document.querySelector("[name=pwd]").disabled = true;
    },
    () => {
      document.querySelector("#account-id").id = "other";
    },
    () => {
      document.forms[0].action = "/another";
    },
    () => {
      document.forms[0].inert = true;
    },
    () => {
      document.body.insertAdjacentHTML("beforeend", "<input name=pwd>");
    },
    () => {
      history.replaceState(null, "", "/changed");
    },
  ]) {
    const review = await invoke(null);
    await page.evaluate(change);
    assert.equal(await fill(review, inputs), false);
    assert.equal(await page.evaluate(() => window.touched), false);
    await page.reload();
  }
});

test("synchronous handlers cannot redirect the next direct value or fake success", async (t) => {
  const { page, invoke, fill } = await fixture(t);
  const inputs = [
    ["@fill:1", "fixture-account"],
    ["@fill:2", "private-password"],
  ];
  for (const listener of [
    () => {
      document.querySelector("input").onfocus = (event) => {
        event.target.readOnly = true;
      };
    },
    () => {
      document.querySelector("input").oninput = () => {
        const password = document.querySelector("[type=password]");
        password.replaceWith(password.cloneNode());
      };
    },
    () => {
      document.querySelector("input").onchange = () => {
        history.replaceState(null, "", "#changed");
      };
    },
    () => {
      document.querySelector("[type=password]").onfocus = (event) => {
        event.target.type = "text";
      };
    },
    () => {
      document.querySelector("input").onchange = (event) => {
        event.target.value = "";
      };
    },
  ]) {
    await page.setContent("<input><input type=password>");
    await page.evaluate(listener);
    assert.equal(await fill(await invoke(null), inputs), false);
    assert.equal(await page.locator("input").last().inputValue(), "");
  }
});

test("a field has a sign-in role only where the page is clear about it", async (t) => {
  const { page, origin, invoke } = await fixture(t);
  const roles = async (body, path = "/") => {
    if (page.url() !== origin + path) await page.goto(origin + path);
    await page.setContent(body);
    const { direct } = await invoke(null);
    return direct.map(({ role }) => role ?? null);
  };
  const signIn = "<button>Sign in</button>";
  for (const [body, expected, path] of [
    // By autocomplete, also with other tokens around it.
    [
      `<form><input autocomplete="section-a username webauthn">
       <input type="password" autocomplete="current-password"></form>`,
      ["username", "password"],
    ],
    [`<input autocomplete="one-time-code">`, ["otp"]],
    // By type and name, with a sign-in around it.
    [
      `<form><input name="session[username_or_email]"><input type="password"></form>`,
      ["username", "password"],
    ],
    [`<form><input type="email">${signIn}</form>`, ["username"]],
    [`<form id="loginForm"><input id="userId"></form>`, ["username"]],
    [`<input name="identifier">`, ["username"], "/signin/v2"],
    [`<form><input name="아이디"><button>로그인</button></form>`, ["username"]],
    [`<form><input name="otpCode" type="tel"></form>`, ["otp"]],
    [`<form><input id="verification_code"></form>`, ["otp"]],
    // Not for signing in, or not clear.
    [
      `<form role="search"><input name="user"><input type="search"></form>`,
      [null, null],
    ],
    [`<form><input type="email"><button>Subscribe</button></form>`, [null]],
    [`<form><input type="email" autocomplete="email"></form>`, [null]],
    [
      `<form><input name="code"><input name="zip">${signIn}</form>`,
      [null, null],
    ],
    [
      `<form><input type="email"><input type="password" autocomplete="new-password">${signIn}</form>`,
      [null, null],
    ],
    [
      `<form><input autocomplete="username"><input type="password"><button>Create account</button></form>`,
      [null, null],
    ],
    [
      `<form><input type="email"><input type="password"></form>`,
      [null, null],
      "/users/sign_up",
    ],
    [
      `<form><input type="email"><input type="password"><input type="password"></form>`,
      [null, null, null],
    ],
    [
      `<form><input name="firstName"><input type="email"><input type="password"></form>`,
      [null, null, null],
    ],
    [`<form><input type="password" name="cvc"></form>`, [null]],
    [`<form><input type="email"></form>`, [null], "/login/forgot-password"],
    [
      `<form>${'<input autocomplete="one-time-code" maxlength="1">'.repeat(2)}</form>`,
      [null, null],
    ],
    [
      `<form><input type="password"></form><form><input type="password"></form>`,
      [null, null],
    ],
  ])
    assert.deepEqual(await roles(body, path), expected, body);
});

// Each page keeps what its own scripts did in `window.log`.
const values = [
  ["@fill:1", "fixture@example.org"],
  ["@fill:2", "private-password"],
];
const form = (attributes, rest = "<button>Sign in</button>") => `
  <script>window.log = [];</script>
  <form ${attributes}>
    <input name="account" type="email"><input name="pwd" type="password">
    ${rest}
  </form>`;

test("a direct fill submits the form once, by its button or the Enter key, and still answers", async (t) => {
  const { page, origin, posts, gets, entered, submit } = await fixture(t);
  const log = () => page.evaluate(() => window.log);
  const post = 'method="post" action="/login"';

  for (const [body, enters] of [
    [form(post), 0],
    [form(post, '<button type="button">Show</button><input type="submit">'), 0],
    // The Enter key uses a button that is out of sight.
    [form(post, "<button hidden>Go</button>"), 1],
  ]) {
    posts.length = entered.count = 0;
    await page.goto(origin);
    await page.setContent(body);
    assert.equal(await submit(values), "submitted");
    await page.waitForURL(`${origin}/welcome`);
    assert.equal(entered.count, enters);
    assert.equal(posts.length, 1);
    const sent = new URLSearchParams(posts[0].body);
    assert.equal(sent.get("account"), values[0][1]);
    assert.equal(sent.get("pwd"), values[1][1]);
  }
  await page.setContent(
    `<form ${post}><input name="pwd" type="password"></form>`,
  );
  posts.length = 0;
  assert.equal(await submit([["@fill:1", "private"]]), "submitted");
  await page.waitForURL(`${origin}/welcome`);
  assert.equal(posts.length, 1);

  // Scripts take over forms that must not go out as they are.
  posts.length = gets.length = entered.count = 0;
  const own = "event.preventDefault(); window.log.push('own')";
  for (const [body, expected] of [
    [form(`onsubmit="${own}"`), ["own"]],
    [form(`onsubmit="event.stopPropagation(); ${own}"`), ["own"]],
    [form("", `<button onclick="${own}">Go</button>`), ["own"]],
    [form(`action="javascript:throw 1" onsubmit="${own}"`), ["own"]],
    // Frameworks leave an event alone that somebody already prevented.
    [
      `${form("")}<script>document.addEventListener("submit", (event) => {
        window.log.push(event.defaultPrevented, event.isTrusted);
        event.preventDefault();
      });</script>`,
      [false, true],
    ],
    // Enabled only in a later task.
    [
      `${form(`onsubmit="${own}"`, "<button disabled>Go</button>")}<script>
        document.querySelector("[name=pwd]").addEventListener("input", () =>
          setTimeout(() => (document.querySelector("button").disabled = false), 100));
      </script>`,
      ["own"],
    ],
    // The page was faster.
    [
      `${form(`onsubmit="${own}"`)}<script>
        document.querySelector("[name=pwd]").addEventListener("input", () =>
          document.forms[0].requestSubmit());
      </script>`,
      ["own"],
    ],
  ]) {
    await page.setContent(body);
    assert.equal(await submit(values), "submitted", body);
    assert.deepEqual(await log(), expected, body);
  }
  assert.equal(entered.count, 0);

  // Without a form there is no button to be sure of.
  await page.setContent(`<script>window.log = [];</script>
    <input type="email"><input type="password"><button>Sign in</button>
    <script>document.querySelector("[type=password]").onkeydown = (event) => {
      if (event.key !== "Enter") return;
      window.log.push(event.isTrusted);
      setTimeout(() => document.body.replaceChildren("Welcome"), 100);
    };</script>`);
  assert.equal(await submit(values), "submitted");
  assert.deepEqual(await log(), [true]);
  assert.equal(entered.count, 1);
  assert.equal(posts.length, 0);
  assert.equal(gets.length, 0);
});

test("a form the browser itself would send in a URL, elsewhere or to another tab stays unsent", async (t) => {
  const { page, origin, crossOrigin, posts, gets, replayed, submit } =
    await fixture(t);
  const post = 'method="post" action="/login"';
  gets.length = 0;
  for (const [body, before = () => {}] of [
    [form("")],
    [form('action="/login"', "")],
    [form(`method="post" action="${crossOrigin}/login"`)],
    [form('method="post" action="http://127.0.0.1:9/login"')],
    [form('method="post" action="javascript:window.log.push(1)"')],
    [form(`${post} target="_blank"`)],
    [form(post, `<button formaction="${crossOrigin}/login">Go</button>`)],
    [form(post, '<button formmethod="get">Go</button>')],
    [form(post, '<button formtarget="_blank">Go</button>')],
    // By a script, past every submit handler, or changed on the way.
    [form('onsubmit="event.preventDefault(); this.submit()"')],
    [
      form(""),
      () => {
        document.forms[0].addEventListener("submit", (event) =>
          event.stopImmediatePropagation(),
        );
      },
    ],
    [form(`${post} onsubmit="event.stopPropagation(); this.method = 'get'"`)],
    [form(`${post} onsubmit="this.action = '${crossOrigin}/login'"`)],
    // Nothing to submit.
    [form(post, "<input required><button>Sign in</button>")],
    [form(post, "<button disabled>Sign in</button>")],
    [
      `${form(post)}<input name="second">`
        .replace("</form>", "")
        .replace('<input name="pwd"', '</form><input name="pwd"'),
    ],
    ['<input type="email"><textarea></textarea>'],
    ['<input type="email"><input type="password">'],
  ]) {
    await page.setContent(body);
    await page.evaluate(before);
    assert.equal(await submit(values), "filled", body);
    await page.waitForTimeout(50);
    assert.equal(page.url(), `${origin}/`, body);
    assert.equal(
      await page.evaluate(() => document.querySelector("input").value),
      values[0][1],
    );
  }
  assert.equal(page.context().pages().length, 1);
  assert.equal(posts.length, 0);
  assert.equal(gets.length, 0);
  assert.equal(replayed.length, 0);

  // The guards are gone with the answer.
  await page.setContent(form(""));
  assert.equal(await submit(values), "filled");
  await page.evaluate(() => document.querySelector("button").click());
  await page.waitForURL(/pwd=/);
  assert.equal(gets.length, 1);
});

test("submitting keeps the checks of a direct fill and never lets Enter reach another field", async (t) => {
  const { page, entered, submit, invoke, origin, posts } = await fixture(t);
  await page.setContent(form('method="post" action="/login"'));
  await page.evaluate(() => {
    document.querySelector("[name=account]").onchange = () => {
      document.querySelector("[name=pwd]").type = "text";
    };
  });
  assert.equal(await submit(values), false);
  assert.equal(await submit([["pwd", "private"]]), false);

  // One review, one submission.
  await page.setContent(form('onsubmit="return false"'));
  const { binding } = await invoke(null);
  const once = () => invoke(values, origin, null, binding, "submit");
  assert.equal(await once(), "submitted");
  assert.equal(await once(), false);
  assert.equal(await invoke(null, origin, null, binding, "entered"), false);

  // The focus moves on after the last write.
  await page.setContent(`<script>window.log = [];</script>
    <input type="email"><input type="password"><input id="other">
    <script>
      document.querySelector("#other").onkeydown = () => window.log.push("other");
      const password = document.querySelector("[type=password]");
      password.onchange = () =>
        setTimeout(() => document.querySelector("#other").focus(), 5);
      password.addEventListener("focus", () => {});
    </script>`);
  assert.equal(await submit(values), "filled");
  assert.deepEqual(await page.evaluate(() => window.log), []);
  assert.ok(entered.count <= 1);
  assert.equal(posts.length, 0);
});

test("a plain HTTP page works the same without the APIs of a secure context", async (t) => {
  const { page, origin, crossOrigin, posts, replayed, invoke, fill, submit } =
    await fixture(t, { plain: true });
  assert.deepEqual(
    await page.evaluate(() => [
      window.isSecureContext,
      typeof crypto.randomUUID,
      typeof navigator.serviceWorker,
    ]),
    [false, "undefined", "undefined"],
  );
  const https = origin.replace("http:", "https:");
  const fields = [
    ["account", "test@example.com"],
    ["pwd", "test-only"],
  ];
  const first = await invoke(null);
  const second = await invoke(null);
  assert.match(first.binding, /^[a-f0-9]{32}$/);
  assert.match(second.binding, /^[a-f0-9]{32}$/);
  assert.notEqual(first.binding, second.binding);
  assert.deepEqual(first.targets, [
    { form: 0, target: "account", type: "email" },
    { form: 0, target: "pwd", type: "password" },
  ]);

  // The private POST, in both encodings, never for the HTTPS site.
  const send = (signature, expected) =>
    invoke(fields, expected, null, signature);
  assert.equal(await send(first.signature, https), false);
  assert.equal(await send(first.signature), true);
  assert.equal(new URLSearchParams(posts[0].body).get("pwd"), "test-only");
  await page.evaluate(() => {
    document.forms[0].enctype = "multipart/form-data";
  });
  assert.equal(await send((await invoke(null)).signature), true);
  const multipart = await new Response(posts[1].body, {
    headers: { "Content-Type": posts[1].type },
  }).formData();
  assert.equal(multipart.get("pwd"), "test-only");
  assert.deepEqual(replayed, []);
  assert.equal(await page.evaluate(() => window.touched), false);

  // A direct fill, then with a submission.
  await page.setContent(form('method="post" action="/login"'));
  const review = await invoke(null);
  assert.deepEqual(
    review.direct.map(({ role }) => role),
    ["username", "password"],
  );
  assert.equal(await fill(review, values, https), false);
  assert.equal(await fill(await invoke(null), values), true);
  assert.equal(
    await page.evaluate(() => document.querySelector("[name=pwd]").value),
    values[1][1],
  );
  assert.equal(posts.length, 2);
  assert.equal(await submit(values), "submitted");
  await page.waitForURL(`${origin}/welcome`);
  assert.equal(posts.length, 3);

  // Elsewhere is also the same host over HTTPS, or on another port.
  for (const site of [https, crossOrigin]) {
    await page.setContent(form(`method="post" action="${site}/login"`));
    assert.deepEqual((await invoke(null)).targets, []);
    assert.equal(await submit(values), "filled");
    await page.waitForTimeout(50);
    assert.equal(page.url(), `${origin}/welcome`);
  }
  assert.equal(posts.length, 3);
  assert.deepEqual(replayed, []);
});

test("an HTTPS page never takes values for HTTP or sends them there", async (t) => {
  const { page, origin, posts, invoke, fill, submit } = await fixture(t);
  const http = origin.replace("https:", "http:");
  assert.equal(await invoke(null, http), false);
  await page.setContent(form(`method="post" action="${http}/login"`));
  const review = await invoke(null);
  assert.deepEqual(review.targets, []);
  assert.equal(await fill(review, values, http), false);
  assert.equal(await submit(values), "filled");
  await page.waitForTimeout(50);
  assert.equal(page.url(), `${origin}/`);
  assert.equal(posts.length, 0);
});

// A page that shows sign-in pages of `idp.sign.test` in frames. `documents`
// has a body for each host and path, over HTTPS and HTTP.
async function framing(t, documents) {
  const credentials = tls();
  const requests = [];
  const answer = async (req, res) => {
    let body = "";
    for await (const bytes of req) body += bytes;
    const [host] = req.headers.host.split(":");
    requests.push({ method: req.method, url: host + req.url, body });
    if (req.method === "POST") {
      res.writeHead(303, { Location: "/welcome" });
      res.end();
      return;
    }
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end(`<!doctype html>${documents[host + req.url] ?? "Hello"}`);
  };
  const rules = [];
  for (const [port, server] of [
    [443, createServer(credentials, answer)],
    [80, createPlainServer(answer)],
  ]) {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    t.after(() => server.close());
    rules.push(`MAP *.test:${port} 127.0.0.1:${server.address().port}`);
  }
  const page = await launch(t, credentials, [
    "--site-per-process",
    `--host-resolver-rules=${rules.join(",")}`,
  ]);
  const entered = { count: 0 };
  return {
    page,
    requests,
    entered,
    frame: () => page.frames().find((frame) => /idp/.test(frame.url())),
    // Whether that frame has a process of its own, and the operation there.
    async invoke(inputs = null, options = {}) {
      const frame = this.frame();
      const url = new URL(frame.url());
      let own = true;
      const client = await page
        .context()
        .newCDPSession(frame)
        .catch(() => {
          own = false;
          return page.context().newCDPSession(page);
        });
      this.own = own;
      try {
        const { frameTree } = await client.send("Page.getFrameTree");
        const places = own
          ? [frameTree]
          : frameTree.childFrames.filter(({ frame }) => frame.url === url.href);
        assert.equal(places.length, 1);
        return await operate(client, places[0].frame, url.href, {
          inputs,
          expected: url.origin,
          reviewed: null,
          submit: null,
          framed: true,
          entered,
          ...options,
        });
      } finally {
        await client.detach();
      }
    },
    async submit(inputs) {
      const { binding } = await this.invoke();
      return this.invoke(inputs, { reviewed: binding, submit: "submit" });
    },
  };
}

const embed = (path = "/", attributes = "") =>
  `<iframe src="https://idp.sign.test${path}" ${attributes}></iframe>`;
const around = `<input id="top"><script>
  window.keys = 0;
  addEventListener("keydown", () => (window.keys += 1));
  addEventListener("message", () => document.querySelector("#top").focus());
</script>`;

test("both steps of a sign-in work in a frame, whichever process it is in", async (t) => {
  const steps = `<form method="post" action="/login">
      <input name="account" type="email"><button type="button">Continue</button>
    </form>
    <script>
      const form = document.forms[0];
      document.querySelector("button").onclick = () => {
        form.innerHTML = '<input name="pwd" type="password">';
      };
    </script>`;
  const documents = {
    "idp.sign.test/": steps,
    "www.page.test/": around + embed(),
    "account.sign.test/": around + embed(),
  };
  const place = await framing(t, documents);
  const { page, requests, entered } = place;
  for (const [host, own] of [
    ["www.page.test", true],
    ["account.sign.test", false],
  ]) {
    requests.length = entered.count = 0;
    await page.goto(`https://${host}/`);
    const first = await place.invoke();
    assert.equal(place.own, own, host);
    assert.deepEqual(first.targets, []);
    assert.deepEqual(first.direct, [
      { target: "@fill:1", type: "email", name: "account", role: "username" },
    ]);
    // It must be told where it is, and never sends a POST itself from there.
    assert.equal(await place.invoke(null, { framed: false }), false);
    const inputs = [["account", "fixture@example.org"]];
    const { signature } = first;
    assert.equal(await place.invoke(inputs, { reviewed: signature }), false);

    const { binding } = await place.invoke();
    const account = [["@fill:1", "fixture@example.org"]];
    assert.equal(await place.invoke(account, { reviewed: binding }), true);
    await place.frame().click("button");
    const second = await place.invoke();
    assert.equal(second.direct[0].role, "password");
    // Without a button, so by the Enter key.
    assert.equal(await place.submit([["@fill:1", "private"]]), "submitted");
    assert.equal(entered.count, 1);
    await place.frame().waitForURL("https://idp.sign.test/welcome");
    const posts = requests.filter(({ method }) => method === "POST");
    assert.deepEqual(posts, [
      { method: "POST", url: "idp.sign.test/login", body: "pwd=private" },
    ]);
    assert.equal(page.url(), `https://${host}/`);
    assert.equal(await page.evaluate(() => window.keys), 0);
  }
});

test("a plain HTTP page takes a sign-in frame over HTTP, not one over HTTPS", async (t) => {
  const post = form('method="post" action="/login"');
  const documents = { "idp.sign.test/": post };
  const place = await framing(t, documents);
  const { page, requests } = place;
  documents["www.page.test/"] = embed().replace("https:", "http:");
  await page.goto("http://www.page.test/");
  assert.equal(await page.evaluate(() => window.isSecureContext), false);
  assert.equal((await place.invoke()).direct[1].role, "password");
  assert.equal(await place.submit(values), "submitted");
  await place.frame().waitForURL("http://idp.sign.test/welcome");
  assert.equal(requests.filter(({ method }) => method === "POST").length, 1);

  documents["www.page.test/"] = embed();
  await page.goto("http://www.page.test/");
  assert.equal(place.frame().url(), "https://idp.sign.test/");
  assert.equal(await place.invoke(), false);
});

test("a page counts only the frames in sight", async (t) => {
  const { page, invoke } = await fixture(t);
  await page.setContent(`<iframe hidden></iframe><iframe width="0"></iframe>
    <iframe style="visibility:hidden"></iframe><div inert><iframe></iframe></div>
    <iframe style="border:0;height:0"></iframe><iframe style="opacity:0"></iframe>`);
  assert.equal((await invoke(null)).frames, 0);
  await page.setContent("<iframe></iframe>".repeat(20));
  assert.equal((await invoke(null)).frames, 9);
  await page.setContent("<input>");
  assert.equal((await invoke(null)).frames, 0);
});

test("a frame that navigated, sends elsewhere or lost the focus never submits", async (t) => {
  const post = 'method="post" action="/login"';
  const documents = {
    "idp.sign.test/": form(post),
    "www.page.test/": around + embed(),
    "account.sign.test/": around + embed(),
  };
  const place = await framing(t, documents);
  const { page, requests, entered } = place;
  for (const host of ["www.page.test", "account.sign.test"]) {
    const top = `https://${host}/`;
    await page.goto(top);
    const { binding } = await place.invoke();
    await place.frame().goto("https://idp.sign.test/");
    assert.equal(await place.invoke(values, { reviewed: binding }), false);

    for (const body of [
      form(`${post} target="_top"`),
      form(`${post} target="_parent"`),
      `<base target="_top">${form(post)}`,
      form(post, '<button formtarget="_top">Go</button>'),
      form(`method="post" action="${top}login"`),
      form('action="/login"'),
      // The page around takes the focus before the key.
      `${form(post, "<button disabled>Go</button>")}<script>
        document.querySelector("[name=pwd]").onchange = () =>
          parent.postMessage("", "*");
      </script>`,
    ]) {
      documents["idp.sign.test/"] = body;
      await page.goto(top);
      requests.length = 0;
      assert.equal(await place.submit(values), "filled", body);
      await page.waitForTimeout(100);
      assert.equal(page.url(), top, body);
      assert.deepEqual(requests, [], body);
    }
    documents["idp.sign.test/"] = form(post);
    assert.equal(await page.evaluate(() => window.keys), 0);
  }
  assert.equal(entered.count, 0);
});
