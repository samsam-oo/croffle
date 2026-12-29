// Gives a program `page`, `sleep`, and `console.log`, over the three functions
// of the process around it. Its own functions stay out of the program's reach.
(call, log, nap) => {
  const { parse, stringify } = JSON;
  const { freeze, getPrototypeOf } = Object;

  // Text of a page must never run as code, also when a program tries to.
  for (const made of [
    function () {},
    async function () {},
    function* () {},
    async function* () {},
  ]) {
    delete getPrototypeOf(made).constructor;
  }
  delete globalThis.Function;
  delete globalThis.eval;

  const ask = (type, fields) => {
    const answer = parse(call(stringify({ ...fields, type })));
    if ("Err" in answer) throw new Error(answer.Err);
    return answer.Ok;
  };
  // An element that `find` answered, or its ref alone.
  const at = (element) => element?.ref ?? element ?? null;

  // Async, so that a failure also reaches `.catch`. Each one is done when it
  // returns, so calls run in the order they are written.
  globalThis.page = freeze({
    open: async (url) => ask("open", { url }),
    new_tab: async (url) => ask("new_tab", { url }),
    tabs: async () => ask("tabs"),
    tab: async (index) => ask("tab", { index }),
    close_tab: async () => ask("close_tab"),
    back: async () => ask("back"),
    forward: async () => ask("forward"),
    reload: async () => ask("reload"),
    find: async (query) => ask("find", query),
    find_all: async (query) => ask("find_all", query),
    snapshot: async (options) => ask("snapshot", options),
    read: async (options) => ask("read", options),
    url: async () => ask("url"),
    title: async () => ask("title"),
    click: async (element) => ask("click", { ref: at(element) }),
    hover: async (element) => ask("hover", { ref: at(element) }),
    check: async (element) => ask("check", { ref: at(element) }),
    uncheck: async (element) => ask("uncheck", { ref: at(element) }),
    fill: async (element, text) => ask("fill", { ref: at(element), text }),
    select: async (element, value) => ask("select", { ref: at(element), value }),
    type: async (text) => ask("type", { text }),
    press: async (key) => ask("press", { key }),
    scroll: async (delta) => ask("scroll", { delta }),
    wait: async (what) =>
      ask("wait", what?.ref === undefined ? what : { ...what, ref: at(what.ref) }),
  });
  globalThis.sleep = async (ms) => nap(Number(ms));

  const shown = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return `${value.name}: ${value.message}`;
    return stringify(value) ?? String(value);
  };
  globalThis.console = freeze({
    log: (...values) => log(values.map(shown).join(" ")),
  });
};
