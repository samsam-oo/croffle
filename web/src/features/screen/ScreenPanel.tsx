import { Hand, MonitorOff } from "lucide-react";
import type { ReactNode } from "react";
import { stateLabels, type SampleBot } from "../bots/sample-bots";
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "../../ui";

function StatusRow({
  label,
  children,
}: {
  readonly label: string;
  readonly children: ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-3 py-2">
      <dt className="text-sm text-muted-foreground">{label}</dt>
      <dd className="min-w-0 truncate text-sm text-foreground">{children}</dd>
    </div>
  );
}

export function ScreenPanel({ bot }: { readonly bot: SampleBot }) {
  return (
    <aside
      aria-labelledby="screen-heading"
      className="
        flex min-w-0 flex-col gap-3 border-t border-border p-3
        lg:col-span-3 lg:min-h-0 lg:overflow-y-auto lg:border-t-0 lg:border-l
      "
    >
      <div className="flex items-center justify-between gap-2 px-2">
        <h2
          id="screen-heading"
          className="text-sm font-semibold text-foreground"
        >
          Screen
        </h2>
        <span className="truncate text-xs text-muted-foreground">
          {bot.name}
        </span>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Status</CardTitle>
          <CardDescription>
            What {bot.name} is doing, and where.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <dl className="flex flex-col divide-y divide-border">
            <StatusRow label="Bot">
              <Badge variant={bot.state} dot>
                {stateLabels[bot.state]}
              </Badge>
            </StatusRow>
            <StatusRow label="Session">{bot.session}</StatusRow>
            <StatusRow label="Node">
              <span className="text-muted-foreground">Not connected</span>
            </StatusRow>
          </dl>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Preview</CardTitle>
          <CardDescription>
            A live view of the bot’s browser or screen.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <div
            className="
              flex aspect-video flex-col items-center justify-center gap-2
              rounded-md border border-dashed border-border bg-muted p-4
              text-center
            "
          >
            <MonitorOff
              aria-hidden="true"
              className="size-5 text-muted-foreground"
            />
            <p className="text-xs text-muted-foreground">
              No screen to show. Nothing is connected in this preview.
            </p>
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Takeover</CardTitle>
          <CardDescription>
            Control the session yourself while the bot pauses.
          </CardDescription>
        </CardHeader>
        <CardFooter className="flex-col items-stretch gap-2">
          <Button variant="outline" disabled>
            <Hand aria-hidden="true" className="size-4" />
            Take over
          </Button>
          <p className="text-xs text-muted-foreground">
            Not available in this preview.
          </p>
        </CardFooter>
      </Card>
    </aside>
  );
}
