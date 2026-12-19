const commands: readonly {
  readonly usage: string;
  readonly description: string;
}[] = [
  {
    usage: "/run <command>",
    description: "Runs a shell command on a node with shell scope.",
  },
  {
    usage: "/read <path>",
    description: "Shows a file from a node with files scope.",
  },
  {
    usage: "/write <path>",
    description:
      "Writes the lines after the first one to the file. Use Shift+Enter for new lines.",
  },
  {
    usage: "/run@<node-id> …",
    description:
      "Targets one node, for example /read@2 notes.txt. Without it, any online node with the scope runs the action.",
  },
  {
    usage: "/say <platform> <text>",
    description:
      "Sends the text to the room linked for slack, discord, or telegram. Text that looks sensitive waits for approval.",
  },
  {
    usage: "/react <platform> <message-id> <emoji>",
    description:
      "Reacts to a message received from that room; its ID is shown under the message.",
  },
];

/** How to act on nodes from chat; everything else is chat with the bot. */
export function CommandHelp({ botName }: { readonly botName: string }) {
  return (
    <div className="flex flex-col gap-3 text-sm">
      <dl className="flex flex-col gap-2">
        {commands.map((command) => (
          <div
            key={command.usage}
            className="
              flex flex-col gap-1
              sm:flex-row sm:gap-3
            "
          >
            <dt
              className="
                shrink-0 font-mono text-foreground
                sm:w-1/3
              "
            >
              {command.usage}
            </dt>
            <dd className="text-muted-foreground">{command.description}</dd>
          </div>
        ))}
      </dl>
      <p className="text-muted-foreground">
        Risky actions wait until a paired device approves them. Anything else is
        a message to {botName}. Messages from linked rooms are shown as external
        text and never run or reach {botName} on their own.
      </p>
    </div>
  );
}
