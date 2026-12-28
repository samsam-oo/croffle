// Called only in the isolated world. Arguments are CDP values, never source.
// Only discovery may wait for rendering. Dispatch stays synchronous through
// the last DOM write or the start of the detached POST.
async function privateForm(expected, href, reviewed, inputs) {
  "use strict";
  const types = new Set([
    "text",
    "email",
    "search",
    "password",
    "tel",
    "number",
    "url",
  ]);
  function editable(input) {
    if (
      input.matches(":disabled, :read-only") ||
      input.closest(
        "[hidden], [inert], [aria-hidden=true i], [aria-disabled=true i], [aria-readonly=true i]",
      ) ||
      !input.checkVisibility({
        opacityProperty: true,
        visibilityProperty: true,
      })
    )
      return false;
    const rect = input.getBoundingClientRect();
    return rect.width >= 1 && rect.height >= 1;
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

  const page = new URL(href);
  function samePage() {
    return (
      window === window.top &&
      document.visibilityState === "visible" &&
      window.isSecureContext &&
      page.protocol === "https:" &&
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

  function uniqueNames() {
    const named = document.querySelectorAll("[id], [name]");
    if (named.length > 8192) return null;
    const names = new Map();
    for (const element of named) {
      for (const attr of ["id", "name"]) {
        const key = Element.prototype.getAttribute.call(element, attr);
        if (key && names.get(key) !== element)
          names.set(key, names.has(key) ? null : element);
      }
    }
    return names;
  }

  // Only the top document's own controls, in document order. Never use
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
      Element.prototype.getAttribute.call(form, "action"),
      Element.prototype.getAttribute.call(form, "method"),
      Element.prototype.getAttribute.call(form, "target"),
    ]);
  }

  // Chrome keeps the named isolated world across debugger connections.
  // Keep references there, not markers in the site's DOM. A new world,
  // even at an identical URL, cannot satisfy the one-shot binding.
  const slot = Symbol.for("croffle.privateForm");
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
    return true;
  }

  const names = uniqueNames();
  if (!names) return false;
  // Only the detached POST needs a page without frames, base URLs or a
  // controlling service worker. Direct fill never sends a request itself.
  const allowPost =
    window.length === 0 &&
    !document.querySelector(
      "frame, iframe, fencedframe, object, embed, base, input[type=image]",
    ) &&
    navigator.serviceWorker?.controller === null;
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
      url.protocol !== "https:" ||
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
    const binding = crypto.randomUUID().replaceAll("-", "");
    const fields = new Map();
    const direct = [];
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
      direct.push(named ? { target, type, name } : { target, type });
    }
    globalThis[slot] = { binding, href, fields };
    return { binding, targets, direct, signature };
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
    const boundary = crypto.randomUUID();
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
  if (navigator.serviceWorker.controller || location.href !== href)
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
