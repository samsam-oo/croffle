// node --test node/src/mcp/browser/form.test.mjs
// No network beyond a disposable loopback TLS fixture. The same isolated
// function runs on a real page with hostile JavaScript hooks and redirects.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { X509Certificate, createHash } from "node:crypto";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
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

async function fixture(t) {
  const posts = [];
  const replayed = [];
  const credentials = tls();
  const other = createServer(credentials, (req, res) => {
    replayed.push(req.method);
    res.end();
  });
  other.listen(0, "127.0.0.1");
  await once(other, "listening");
  t.after(() => other.close());
  const crossOrigin = `https://127.0.0.1:${other.address().port}`;
  const server = createServer(credentials, async (req, res) => {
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
      res.writeHead(posts.length === 1 ? 307 : 308, {
        Location: posts.length === 1 ? "/replayed" : `${crossOrigin}/replayed`,
        "Set-Cookie": "session=accepted; Secure; SameSite=Strict; Path=/",
      });
      res.end(body);
      return;
    }
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end(html);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => server.close());
  const origin = `https://127.0.0.1:${server.address().port}`;
  // Trust just this fixture's ephemeral key, also for the worker script
  // which is fetched outside the page's debugging session.
  const key = new X509Certificate(credentials.cert).publicKey.export({
    type: "spki",
    format: "der",
  });
  const spki = createHash("sha256").update(key).digest("base64");
  const browser = await chromium.launch({
    args: [`--ignore-certificate-errors-spki-list=${spki}`],
  });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await page.goto(origin);
  const observer = await page.context().newCDPSession(page);
  const events = [];
  observer.on("Network.requestWillBeSent", (event) => events.push(event));
  await observer.send("Network.enable");

  // Like the service, reconnect for each operation. A direct binding
  // belongs to a particular named isolated world, not this CDP session.
  async function invoke(inputs, expected = origin, change, reviewed = null) {
    const client = await page.context().newCDPSession(page);
    try {
      const {
        frameTree: { frame },
      } = await client.send("Page.getFrameTree");
      assert.equal(frame.securityOrigin, origin);
      const contexts = new Map();
      client.on("Runtime.executionContextCreated", ({ context }) =>
        contexts.set(context.id, context),
      );
      await client.send("Runtime.enable");
      const { executionContextId } = await client.send(
        "Page.createIsolatedWorld",
        { frameId: frame.id, worldName: "croffle-private-form" },
      );
      const context = contexts.get(executionContextId);
      assert.equal(context.auxData.isDefault, false);
      assert.equal(context.auxData.frameId, frame.id);
      assert.equal(context.name, "croffle-private-form");
      if (inputs && !inputs.some(([target]) => target.startsWith("@fill:"))) {
        await client.send("Network.setBypassServiceWorker", { bypass: true });
      }
      const pending = client.send("Runtime.callFunctionOn", {
        uniqueContextId: context.uniqueId,
        functionDeclaration: script,
        arguments: [
          { value: expected },
          { value: page.url() },
          { value: reviewed },
          { value: inputs },
        ],
        awaitPromise: true,
        returnByValue: true,
        silent: true,
      });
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
      return response.result.value;
    } finally {
      await client.detach();
    }
  }

  return {
    page,
    origin,
    crossOrigin,
    posts,
    replayed,
    observer,
    events,
    invoke,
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
    { target: "@fill:1", type: "password", name: "pwd" },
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
    { target: "@fill:1", type: "email", name: "account" },
    { target: "@fill:2", type: "password", name: "pwd" },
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
