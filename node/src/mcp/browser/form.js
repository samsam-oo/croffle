// Called only in the isolated world. Arguments are CDP values, never source.
// Only discovery may wait for rendering. Dispatch stays synchronous through
// the last DOM write or the start of the detached POST.
async function privateForm(expected, href, reviewed, inputs, submit, framed) {
  "use strict";
  // Chrome keeps the named isolated world across debugger connections.
  // Keep references there, not markers in the site's DOM. A new world,
  // even at an identical URL, cannot satisfy the one-shot binding.
  const slot = Symbol.for("croffle.privateForm");
  // The service pressed Enter where an earlier call left off. The page may
  // have changed its URL since.
  if (submit === "entered") {
    const state = globalThis[slot];
    delete globalThis[slot];
    return state?.binding === reviewed && state.entered
      ? state.entered()
      : false;
  }

  const types = new Set([
    "text",
    "email",
    "search",
    "password",
    "tel",
    "number",
    "url",
  ]);
  function rendered(element) {
    if (
      element.closest("[hidden], [inert], [aria-hidden=true i]") ||
      !element.checkVisibility({
        opacityProperty: true,
        visibilityProperty: true,
      })
    )
      return false;
    const rect = element.getBoundingClientRect();
    return rect.width >= 1 && rect.height >= 1;
  }

  function editable(input) {
    return (
      !input.matches(":disabled, :read-only") &&
      !input.closest("[aria-disabled=true i], [aria-readonly=true i]") &&
      rendered(input)
    );
  }

  // These are rendering hints, never permission to use a field. A loaded
  // page may still mount a form, or reveal a second input on an existing one.
  // Sample layout too: CSS transitions need not cause a DOM mutation.
  function settleTime() {
    if (
      document.readyState !== "complete" ||
      !document.body?.firstChild ||
      document.querySelector('[aria-busy="true"]')
    )
      return 750;
    if (!document.querySelector("form[method=post i]")) return 150;

    let found = false;
    const fields = document.querySelectorAll("form[method=post i] input[name]");
    for (const input of fields) {
      if (!(input instanceof HTMLInputElement) || !types.has(input.type))
        continue;
      if (!editable(input)) return 750;
      found = true;
    }
    return found ? 150 : 750;
  }

  // Plain HTTP is never a secure context. HTTPS must be one, so not framed by
  // an HTTP page.
  const page = new URL(href);
  function samePage() {
    return (
      framed === (window !== window.top) &&
      document.visibilityState === "visible" &&
      (page.protocol === "http:" ||
        (page.protocol === "https:" && window.isSecureContext)) &&
      location.href === href &&
      page.origin === expected &&
      window.origin === expected &&
      !page.username &&
      !page.password
    );
  }

  // One budget inside the service's two-second snapshot timeout. Recheck
  // the document after every yield; build the binding only on the final DOM.
  const start = inputs === null ? performance.now() : 0;
  for (;;) {
    if (!samePage()) return false;
    if (inputs !== null) break;
    const remaining = start + settleTime() - performance.now();
    if (remaining <= 0) break;
    const delay = Math.min(100, remaining);
    await new Promise((resolve) => setTimeout(resolve, delay));
  }

  // Named controls can shadow a form's own members.
  const attribute = (element, name) =>
    Element.prototype.getAttribute.call(element, name);

  function uniqueNames() {
    const named = document.querySelectorAll("[id], [name]");
    if (named.length > 8192) return null;
    const names = new Map();
    for (const element of named) {
      for (const attr of ["id", "name"]) {
        const key = attribute(element, attr);
        if (key && names.get(key) !== element)
          names.set(key, names.has(key) ? null : element);
      }
    }
    return names;
  }

  // Only this very document's own controls, in document order. Never use
  // caller text as a selector, a property name or a script.
  function* visibleFields() {
    let ordinal = 0;
    for (const input of document.querySelectorAll("input, textarea")) {
      if (
        (input instanceof HTMLTextAreaElement ||
          (input instanceof HTMLInputElement && types.has(input.type))) &&
        editable(input)
      ) {
        yield [`@fill:${++ordinal}`, input];
        if (ordinal === 32) break;
      }
    }
  }

  function formContext(form) {
    if (!form) return null;
    return JSON.stringify([
      document.baseURI,
      attribute(form, "action"),
      attribute(form, "method"),
      attribute(form, "target"),
    ]);
  }

  // The first submit button in sight, as people and the Enter key take it.
  // While that one is disabled, a later one would do something else.
  function defaultButton(form) {
    if (!form) return null;
    for (const button of document.querySelectorAll("button, input")) {
      if (
        button.form === form &&
        ["submit", "image"].includes(button.type) &&
        rendered(button)
      )
        return button;
    }
    return null;
  }

  // Sees what becomes of the values, from before the first write. When the
  // page leaves a form to the browser, only a POST to this very site in this
  // tab or frame may go out: never values in a URL, to another site, or in a
  // tab or frame that nothing guards. The page's own handlers always run
  // undisturbed.
  function watchSubmission() {
    const controller = new AbortController();
    const { signal } = controller;
    let wake = null;
    const seen = {
      signal,
      click: null,
      submit: null,
      native: null,
      stop: () => controller.abort(),
      // Until the browser starts on the form, or at most `ms`.
      turn: (ms) =>
        new Promise((resolve) => {
          wake = resolve;
          setTimeout(resolve, ms);
        }),
    };
    const read = ({ target, submitter }, name) =>
      (submitter && attribute(submitter, `form${name}`)) ??
      attribute(target, name);
    // The origin of a blob: URL can be the same.
    const allowed = (url) =>
      url?.protocol === page.protocol && url.origin === expected;
    function block(event) {
      event.preventDefault();
      seen.native = "blocked";
    }
    const on = (target, type, listener, capture) =>
      target.addEventListener(type, listener, { capture, signal });

    on(window, "click", (event) => (seen.click = event), true);
    on(
      window,
      "submit",
      (event) => {
        seen.submit = event;
        const place =
          read(event, "target") ??
          document.querySelector("base[target]")?.target ??
          "";
        // The navigation of another tab or frame is not seen below.
        const own = framed ? ["", "_self"] : ["", "_self", "_top", "_parent"];
        if (!own.includes(place.toLowerCase())) block(event);
      },
      true,
    );
    // Last, so that the page had its chance to take over.
    on(
      window,
      "submit",
      (event) => {
        if (
          !event.defaultPrevented &&
          (read(event, "method")?.toLowerCase() !== "post" ||
            !allowed(
              URL.parse(read(event, "action") || href, document.baseURI),
            ))
        )
          block(event);
      },
      false,
    );
    // What the browser really sends, also after `form.submit()` or when a
    // handler kept the event from getting here.
    on(
      navigation,
      "navigate",
      (event) => {
        const source = event.sourceElement;
        if (!(source instanceof HTMLFormElement || source?.form)) return;
        if (event.formData && allowed(URL.parse(event.destination.url)))
          seen.native = "sent";
        else block(event);
        wake?.();
      },
      true,
    );
    // Whatever becomes of the service.
    setTimeout(seen.stop, 10000);
    return seen;
  }

  if (inputs?.some(([target]) => target.startsWith("@fill:"))) {
    const state = globalThis[slot];
    delete globalThis[slot];
    if (!state || state.binding !== reviewed || state.href !== href)
      return false;

    const writes = new Map();
    let checkNames = false;
    for (const [target, value] of inputs) {
      const field = state.fields.get(target);
      if (!field || writes.has(target)) return false;
      // Chromium reports invalid number assignments, including the value,
      // to the console. Reject before any field sees a value.
      if (
        field.type === "number" &&
        (!/^-?(?:\d+|\d*\.\d+)(?:[eE][+-]?\d+)?$/.test(value) ||
          !Number.isFinite(Number(value)))
      )
        return false;
      checkNames ||= field.named;
      writes.set(target, { field, value, written: false });
    }

    // Focus, input and change all let the site run synchronously. Recheck
    // the whole selection before releasing anything else. Earlier writes
    // are already visible to the site and cannot be rolled back.
    function current() {
      if (!samePage()) return false;
      const names = checkNames ? uniqueNames() : null;
      if (checkNames && !names) return false;
      let matched = 0;
      for (const [target, input] of visibleFields()) {
        const write = writes.get(target);
        if (!write) continue;
        const { field } = write;
        if (
          input !== field.input ||
          input.type !== field.type ||
          input.id !== field.id ||
          input.name !== field.name ||
          (field.named && names.get(input.name) !== input) ||
          input.form !== field.form ||
          formContext(input.form) !== field.context ||
          (write.written && input.value !== write.value)
        )
          return false;
        if (++matched === writes.size) return true;
      }
      return false;
    }

    if (!current()) return false;
    const seen = submit ? watchSubmission() : null;
    for (const write of writes.values()) {
      const { input } = write.field;
      input.focus();
      if (document.activeElement !== input || !current()) return false;
      // The isolated world's native setter also works with page-world
      // value trackers. Don't put the value into the event payload.
      input.value = write.value;
      if (input.value !== write.value) return false;
      write.written = true;
      input.dispatchEvent(
        new InputEvent("input", { bubbles: true, composed: true }),
      );
      if (document.activeElement !== input || !current()) return false;
      input.dispatchEvent(new Event("change", { bubbles: true }));
      if (document.activeElement !== input || !current()) return false;
    }
    if (!seen) return true;

    // The values are in. From here on every way out is an answer.
    const { form, input: last } = [...writes.values()].at(-1).field;
    function answer(submitted) {
      seen.stop();
      return submitted ? "submitted" : "filled";
    }
    // Whether the page itself moved on: another URL, or a field that is gone,
    // locked or empty again.
    const reacted = () =>
      location.href !== href ||
      [...writes.values()].some(
        ({ field: { input } }) => !input.value || !editable(input),
      );
    async function outcome() {
      const taken = () => (seen.submit ?? seen.click)?.defaultPrevented;
      // The browser starts on a form in a later task. Answer right then,
      // before the new page takes this one's place.
      if (seen.native !== "sent")
        await seen.turn(!seen.native && seen.submit && !taken() ? 1000 : 0);
      if (seen.native) return answer(seen.native === "sent" || reacted());
      return answer(taken() || reacted());
    }

    if ([...writes.values()].some(({ field }) => field.form !== form))
      return answer(false);
    // Scripts often enable the button only after their handlers ran.
    let button = null;
    const deadline = performance.now() + 500;
    for (let pause = 0; ; pause = 50) {
      await seen.turn(pause);
      // The page may submit by itself, for example after the last digit.
      if (seen.submit || seen.native) return outcome();
      if (!current()) return answer(false);
      button = defaultButton(form);
      if (
        !button?.matches(":disabled, [aria-disabled=true i]") ||
        performance.now() >= deadline
      )
        break;
    }
    seen.click = null;
    if (button && !button.matches(":disabled, [aria-disabled=true i]")) {
      button.click();
      return outcome();
    }
    // In a textarea, Enter is text. Without the focus of the whole page, the
    // key would reach whatever has it outside this frame.
    if (
      !(last instanceof HTMLInputElement) ||
      document.activeElement !== last ||
      (framed && !document.hasFocus())
    )
      return answer(false);
    window.addEventListener(
      "keydown",
      (event) => {
        if (!event.isTrusted || (event.target === last && current())) return;
        event.preventDefault();
        event.stopImmediatePropagation();
      },
      { capture: true, signal: seen.signal },
    );
    globalThis[slot] = {
      binding: reviewed,
      async entered() {
        const end = performance.now() + 1000;
        while (
          !seen.submit &&
          !seen.native &&
          !reacted() &&
          performance.now() < end
        )
          await seen.turn(50);
        return outcome();
      },
    };
    return "enter";
  }

  // A hint for signing in, only where the page is clear about it. Anything
  // else, above all where an account is made or recovered, has none.
  const words = (...texts) =>
    ` ${texts
      .map((text) => text ?? "")
      .join(" ")
      .slice(0, 1000)
      .replace(/(\p{Ll})(\p{Lu})/gu, "$1 $2")
      .toLowerCase()
      .replace(/[^\p{L}\p{N}]+/gu, " ")
      .trim()} `;
  const otherPurpose =
    / (sign ?up\S*|regist\S*|join|create|new account|enrol\S*|subscri\S*|newsletter|search|forgot\S*|reset\S*|recover\S*|(회원)?가입\S*|구독\S*|검색\S*) /;
  const signIn =
    / ((log|sign) ?[io]n(?!g)\S*|sso|o?auth\d?|authenticat\S*|sessions?|로그인\S*) /;
  const personal =
    / ((first|last|full|given|family) ?name|birth\S*|bday|company|organization|new ?password|(confirm|repeat|retype)\S*) /;
  const otherSecret =
    / (new|confirm\S*|repeat|retype|again|verify|pin|cvc|cvv|card\S*|ssn|key|\S*token|secret) /;
  const oneTime =
    / (otp|otp ?code|totp|mfa|[2t]fa|two ?factor|one ?time ?(code|password|passcode|pin)|verif(y|ication) ?code|auth(entication|enticator)? ?code)( code)? $/;
  const account =
    / (user|user ?name|user ?id|uid|login|login ?(id|name)|e ?mail|e ?mail ?address|account|account ?(id|name)|identifier|member ?id|아이디|이메일) $/;
  const tokens = (input) =>
    (attribute(input, "autocomplete") ?? "").toLowerCase().split(/\s+/);

  // What the form around the fields, or the page without one, is for.
  function purpose(form) {
    const button = defaultButton(form);
    const about = words(
      ...(form
        ? ["id", "name", "class", "action", "role", "aria-label"].map((name) =>
            attribute(form, name),
          )
        : []),
      button && (button.textContent || button.value),
    );
    const place = words(location.pathname);
    const inputs = Array.from(document.querySelectorAll("input")).filter(
      (input) => input.form === form && input.type !== "hidden",
    );
    const passwords = inputs.filter(
      (input) => input.type === "password" && rendered(input),
    ).length;
    return {
      other:
        otherPurpose.test(about) ||
        otherPurpose.test(place) ||
        passwords > 1 ||
        inputs.some(
          (input) =>
            personal.test(words(input.name)) ||
            personal.test(words(input.id)) ||
            tokens(input).some((token) =>
              /^(new-password|name|given-name|family-name|bday)$/.test(token),
            ),
        ),
      signIn:
        passwords === 1 ||
        signIn.test(about) ||
        signIn.test(place) ||
        /^(accounts?|login|signin|auth|sso|id)\./.test(location.hostname),
    };
  }

  function role(input, purposes) {
    const { form, type, maxLength } = input;
    if (
      !["text", "email", "tel", "number", "password"].includes(type) ||
      // One of several boxes for a single code.
      (maxLength >= 0 && maxLength < 4)
    )
      return null;
    if (!purposes.has(form)) purposes.set(form, purpose(form));
    const { other, signIn } = purposes.get(form);
    if (other) return null;
    const hints = tokens(input);
    if (hints.includes("one-time-code")) return "otp";
    if (hints.includes("current-password")) return "password";
    if (type !== "password" && hints.includes("username")) return "username";
    // Cards, addresses, phone numbers and the like.
    if (hints.some((hint) => /^(cc-|tel|address|street|postal|url)/.test(hint)))
      return null;
    const called = [words(input.name), words(input.id)];
    const matches = (pattern) => called.some((name) => pattern.test(name));
    if (type !== "email" && matches(oneTime)) return "otp";
    if (type === "password") return matches(otherSecret) ? null : "password";
    return signIn &&
      type !== "number" &&
      (type === "email" || hints.includes("email") || matches(account))
      ? "username"
      : null;
  }

  const names = uniqueNames();
  if (!names) return false;
  // Only the detached POST needs a page without frames, base URLs or a
  // controlling service worker, which plain HTTP never has. Direct fill never
  // sends a request itself.
  const allowPost =
    !framed &&
    window.length === 0 &&
    !document.querySelector(
      "frame, iframe, fencedframe, object, embed, base, input[type=image]",
    ) &&
    !navigator.serviceWorker?.controller;
  // `crypto.randomUUID` needs a secure context, so HTTPS.
  const random = () =>
    Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) =>
      byte.toString(16).padStart(2, "0"),
    ).join("");
  const encoder = new TextEncoder();
  const validName = (key) =>
    key &&
    !/[\s"\\\x00-\x1f\x7f-\x9f]/u.test(key) &&
    encoder.encode(key).length <= 128;
  const forms = new Map();
  function checkForm(form) {
    // Named controls can shadow the form's DOM properties. Refuse a
    // shadowed property rather than guessing what it meant.
    if (
      form.method !== "post" ||
      typeof form.action !== "string" ||
      typeof form.target !== "string" ||
      !["", "_self"].includes(form.target.toLowerCase()) ||
      !["application/x-www-form-urlencoded", "multipart/form-data"].includes(
        form.enctype,
      ) ||
      !(form.elements instanceof HTMLFormControlsCollection) ||
      form.elements.length > 256
    )
      return null;
    const url = URL.parse(form.action);
    if (
      !url ||
      url.href.length > 4096 ||
      url.protocol !== page.protocol ||
      url.origin !== expected ||
      url.username ||
      url.password
    )
      return null;
    const controls = Array.from(form.elements);
    for (const control of controls) {
      if (
        !Node.prototype.contains.call(form, control) ||
        control.matches(
          "[form], [formaction], [formmethod], [formenctype], [formtarget], [formnovalidate]",
        ) ||
        !control.matches("input, textarea, button, select, fieldset") ||
        (control.name && !validName(control.name)) ||
        control.type === "file"
      )
        return null;
    }
    return { url, controls, enctype: form.enctype, index: forms.size };
  }

  function eligible(input) {
    if (
      !(input instanceof HTMLInputElement) ||
      !types.has(input.type) ||
      !input.form ||
      !input.name ||
      input.name.startsWith("@fill:") ||
      names.get(input.name) !== input ||
      !editable(input)
    )
      return null;
    if (!forms.has(input.form)) forms.set(input.form, checkForm(input.form));
    return forms.get(input.form);
  }

  // The name selected on the card is exactly the key sent to the
  // server. An ID alias could still point to a different outgoing key.
  const targets = [];
  const available = new Map();
  const layout = [];
  const candidates = allowPost ? document.querySelectorAll("input[name]") : [];
  for (const input of candidates) {
    const form = eligible(input);
    if (!form) continue;
    if (!layout[form.index]) {
      layout[form.index] = [
        form.url.href,
        form.enctype,
        form.controls.map((control) => [
          control.name,
          control.type,
          control.id,
          control.matches(":disabled"),
        ]),
      ];
    }
    targets.push({ form: form.index, target: input.name, type: input.type });
    available.set(input.name, { input, form });
    if (targets.length === 32) break;
  }
  // Private to the service. Never include the form URL in the metadata
  // shown to the model, or any control values in this descriptor.
  const signature = JSON.stringify([href, layout, targets]);
  if (inputs === null) {
    const binding = random();
    const fields = new Map();
    const direct = [];
    const purposes = new Map();
    const roles = new Map();
    for (const [target, input] of visibleFields()) {
      const { type, id, name, form } = input;
      // An ID or duplicate name is never evidence for automatic use.
      const named =
        names.get(name) === input &&
        validName(name) &&
        /^[\p{L}\p{M}\p{N}_.:$\[\]-]+$/u.test(name) &&
        name !== input.value;
      fields.set(target, {
        input,
        type,
        id,
        name,
        named,
        form,
        context: formContext(form),
      });
      const entry = named ? { target, type, name } : { target, type };
      direct.push(entry);
      const hint = role(input, purposes);
      if (hint) roles.set(hint, roles.has(hint) ? null : entry);
    }
    // Two candidates, as in two forms, leave it unclear.
    for (const [hint, entry] of roles) if (entry) entry.role = hint;
    // For the service, which finds out what is in them. It needs no more
    // than one too many. A border alone shows nothing.
    const frames = Array.from(document.querySelectorAll("iframe, frame"))
      .filter(
        (frame) =>
          rendered(frame) && frame.clientWidth >= 1 && frame.clientHeight >= 1,
      )
      .slice(0, 9);
    globalThis[slot] = { binding, href, fields, frames };
    return { binding, targets, direct, signature, frames: frames.length };
  }
  if (reviewed !== signature) return false;

  let form;
  const fill = new Map();
  for (const [target, value] of inputs) {
    const entry = available.get(target);
    if (!entry || (form && form !== entry.form) || fill.has(entry.input))
      return false;
    form = entry.form;
    fill.set(entry.input, value);
  }
  if (!form) return false;

  // Fill only a detached entry list. In particular, new FormData(form)
  // would expose that same list to a page's synchronous formdata listener.
  const fields = new FormData();
  for (const input of form.controls) {
    if (!input.name || input.matches(":disabled, button, fieldset")) continue;
    if (input instanceof HTMLSelectElement) {
      for (const option of input.selectedOptions) {
        if (!option.matches(":disabled"))
          fields.append(input.name, option.value);
      }
    } else if (fill.has(input)) {
      fields.append(input.name, fill.get(input));
      fill.delete(input);
    } else if (
      !["submit", "reset", "button"].includes(input.type) &&
      (!["checkbox", "radio"].includes(input.type) || input.checked)
    ) {
      // A pre-populated login or other typed text not on the card must
      // not hitch a ride with the approved fields.
      if (input.value && !["hidden", "checkbox", "radio"].includes(input.type))
        return false;
      fields.append(input.name, input.value);
    }
  }
  if (fill.size) return false;

  // A Blob keeps the bytes out of Chromium's Network.requestWillBeSent
  // postData events, which other debugger clients on this tab can observe.
  let body;
  if (form.enctype === "multipart/form-data") {
    const boundary = random();
    const parts = [];
    for (const [name, value] of fields) {
      parts.push(
        `--${boundary}\r\nContent-Disposition: form-data; name="${name}"\r\n\r\n`,
        value,
        "\r\n",
      );
    }
    parts.push(`--${boundary}--\r\n`);
    body = new Blob(parts, {
      type: `multipart/form-data; boundary=${boundary}`,
    });
  } else {
    body = new Blob([new URLSearchParams(fields).toString()], {
      type: "application/x-www-form-urlencoded",
    });
  }
  // Never navigate to the response or replay the body on a 307/308. Cookies
  // still take effect. Success means submitted, not authenticated.
  if (navigator.serviceWorker?.controller || location.href !== href)
    return false;
  const response = await fetch(form.url, {
    method: "POST",
    body,
    mode: "same-origin",
    credentials: "same-origin",
    redirect: "manual",
    cache: "no-store",
    referrerPolicy: "no-referrer",
    signal: AbortSignal.timeout(12000),
  });
  void response.body?.cancel();
  return response.ok || response.type === "opaqueredirect";
}
