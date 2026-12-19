import { Check, Info, Minus } from "lucide-react";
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

const available = [
  "Browse the sample bots and their conversations",
  "Switch between the light and dark theme",
];

const notYet = [
  "Chatting with a bot",
  "Connecting nodes and watching their screens",
  "Taking over a bot’s session",
];

export function AboutDialog() {
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="About this preview">
          <Info aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>About this preview</DialogTitle>
          <DialogDescription>
            croffle is an open-source bot platform: one engine you talk to, and
            nodes it operates through Computer Use. This build is a static
            interface foundation. It is not connected to an engine or a node,
            and every bot and message shown is a sample.
          </DialogDescription>
        </DialogHeader>
        <div className="flex flex-col gap-4">
          <section
            aria-labelledby="about-available"
            className="flex flex-col gap-2"
          >
            <h3
              id="about-available"
              className="
                text-xs font-medium tracking-wide text-muted-foreground
                uppercase
              "
            >
              In this preview
            </h3>
            <ul className="flex flex-col gap-2">
              {available.map((item) => (
                <li key={item} className="flex gap-2 text-sm text-foreground">
                  <Check
                    aria-hidden="true"
                    className="size-4 shrink-0 text-success"
                  />
                  {item}
                </li>
              ))}
            </ul>
          </section>
          <section
            aria-labelledby="about-not-yet"
            className="flex flex-col gap-2"
          >
            <h3
              id="about-not-yet"
              className="
                text-xs font-medium tracking-wide text-muted-foreground
                uppercase
              "
            >
              Not available yet
            </h3>
            <ul className="flex flex-col gap-2">
              {notYet.map((item) => (
                <li
                  key={item}
                  className="flex gap-2 text-sm text-muted-foreground"
                >
                  <Minus aria-hidden="true" className="size-4 shrink-0" />
                  {item}
                </li>
              ))}
            </ul>
          </section>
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
