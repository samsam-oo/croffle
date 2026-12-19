import { CircleHelp } from "lucide-react";
import type { ReactNode } from "react";
import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";

function Section({
  id,
  title,
  children,
}: {
  readonly id: string;
  readonly title: string;
  readonly children: ReactNode;
}) {
  return (
    <section aria-labelledby={id} className="flex flex-col gap-2">
      <h3
        id={id}
        className="
          text-xs font-medium tracking-wide text-muted-foreground uppercase
        "
      >
        {title}
      </h3>
      {children}
    </section>
  );
}

function Command({ children }: { readonly children: ReactNode }) {
  return (
    <code
      className="
        rounded-sm bg-muted px-1 font-mono text-sm break-all text-foreground
      "
    >
      {children}
    </code>
  );
}

const commands: readonly { readonly usage: string; readonly what: string }[] = [
  { usage: "/run <command>", what: "runs a shell command on a node" },
  {
    usage: "/write <path>",
    what: "writes the lines that follow to a file",
  },
  { usage: "/read <path>", what: "reads a file" },
  { usage: "/run@2 <command>", what: "picks node 2 explicitly" },
  {
    usage: "/say <platform> <text>",
    what: "sends to the linked slack, discord, or telegram room",
  },
  {
    usage: "/react <platform> <message-id> <emoji>",
    what: "reacts to a message from that room",
  },
];

export function HelpDialog() {
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Help">
          <CircleHelp aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Help</DialogTitle>
          <DialogDescription>
            croffle is a self-hosted bot platform: you talk to one engine, and
            it works on your nodes.
          </DialogDescription>
        </DialogHeader>
        <div className="flex flex-col gap-5 text-sm text-foreground">
          <Section id="help-chat" title="Chat">
            <p>
              Pick a bot on the left and write to it. Risky actions wait until a
              paired device approves them.
            </p>
            <ul className="flex flex-col gap-1">
              {commands.map((command) => (
                <li key={command.usage}>
                  <Command>{command.usage}</Command>{" "}
                  <span className="text-muted-foreground">{command.what}</span>
                </li>
              ))}
            </ul>
          </Section>
          <Section id="help-channels" title="Linked rooms">
            <p>
              The engine operator can link one Slack, Discord, or Telegram room
              per platform. Its messages appear in the conversation marked as
              external and untrusted; they never run commands or reach a bot on
              their own. Replies and reactions go only to that room, and text
              that looks sensitive waits for approval.
            </p>
          </Section>
          <Section id="help-nodes" title="Nodes and screens">
            <p>
              Create a node link with{" "}
              <Command>{"croffle-engine pair node <engine-origin>"}</Command>{" "}
              and pass it to <Command>croffle-node pair</Command>. Approve the
              node and choose its scopes in the Screen panel, where you can also
              watch or take over its screen.
            </p>
          </Section>
          <Section id="help-devices" title="Devices">
            <p>
              Pair another device with a new link from{" "}
              <Command>{"croffle-engine pair device <engine-origin>"}</Command>.
              Revoke a lost device under Devices. Disconnect only forgets the
              key in this browser.
            </p>
            <p className="text-muted-foreground">
              {"<engine-origin>"} is the address you use to open croffle, with
              the same scheme, host, and port.
            </p>
            <p className="text-muted-foreground">
              This browser stores its device key so it stays paired after a
              restart. Over plain HTTP, others on the network can read the
              traffic; use HTTPS beyond a trusted network.
            </p>
          </Section>
        </div>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">Done</Button>
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
