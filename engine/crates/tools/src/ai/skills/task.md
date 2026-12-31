# Tasks

`/task` keeps this bot's to-dos. A task is only a list entry, not a timer: work
for a particular time is a `/schedule`. States are `pending`, `in_progress`,
and `done`; priorities `low`, `normal` (default), and `high`.

- `{"op":"create","title":"Renew domain","priority":"high","content":"<details>"}`
  when the user asks to track work.
- `{"op":"list"}`, filtered with `"state"` or `"priority"`.
- `{"op":"read","id":<id>}` before you rely on or change its content.
- `{"op":"update","id":<id>,"version":<version>,"state":"in_progress"}`;
  also `title`, `content`, `priority`.
- `{"op":"complete","id":<id>,"version":<version>}` once it is really done.

When the work is over, complete its task in the same turn and cancel the
schedules that were only for it (guide `schedule`, "When the work is over"). If
it was dropped or replaced, `update` it with `"state":"done"` and say so in its
`content`. If you are unsure whether it is over, ask.

Use the `version` of the latest answer. On `conflict`, read again and redo the
change only if it still fits. Never mark a task done while its work is open. If
its content is cut, read every page with `content_offset` before you replace it.
For the rest of a list, repeat it with `next` as `offset`.
