// Called only in the isolated world. Arguments are CDP values, never source.
// Only discovery may wait for rendering. Submission stays synchronous from
// the origin check through construction and dispatch of the POST.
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
      input.matches(":disabled, :read-only, [hidden]") ||
      input.closest("[inert], [aria-hidden=true]") ||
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
    if (!document.querySelector("form[method=post i]"))
      return document.querySelector("input") ? 0 : 150;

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

  // One budget inside the service's two-second snapshot timeout. Recheck
  // the document after every yield; build the binding only on the final DOM.
  const start = inputs === null ? performance.now() : 0;
  let named;
  for (;;) {
    const page = new URL(location.href);
    if (
      window !== window.top ||
      window.length !== 0 ||
      document.querySelector(
        "frame, iframe, fencedframe, object, embed, base, input[type=image]",
      ) ||
      document.visibilityState !== "visible" ||
      !window.isSecureContext ||
      page.protocol !== "https:" ||
      page.href !== href ||
      page.origin !== expected ||
      window.origin !== expected ||
      page.username ||
      page.password ||
      navigator.serviceWorker?.controller !== null
    )
      return false;

    named = document.querySelectorAll("[id], [name]");
    if (named.length > 8192) return false;
    if (inputs !== null) break;
    const remaining = start + settleTime() - performance.now();
    if (remaining <= 0) break;
    const delay = Math.min(100, remaining);
    await new Promise((resolve) => setTimeout(resolve, delay));
  }

  const names = new Map();
  for (const element of named) {
    for (const attr of ["id", "name"]) {
      const key = Element.prototype.getAttribute.call(element, attr);
      if (key && names.get(key) !== element)
        names.set(key, names.has(key) ? null : element);
    }
  }

  const forms = new Map();
  const encoder = new TextEncoder();
  const validName = (key) =>
    key &&
    !/[\s"\\\x00-\x1f\x7f-\x9f]/u.test(key) &&
    encoder.encode(key).length <= 128;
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
  for (const input of document.querySelectorAll("input[name]")) {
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
    return {
      binding: crypto.randomUUID().replaceAll("-", ""),
      targets,
      signature,
    };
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
