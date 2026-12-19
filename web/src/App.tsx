import { useState } from "react";
import { sampleBots } from "./features/bots/sample-bots";
import { Conversation } from "./features/chat/Conversation";
import { Roster } from "./features/roster/Roster";
import { ScreenPanel } from "./features/screen/ScreenPanel";
import { TopBar } from "./features/shell/TopBar";
import { useTheme } from "./features/theme/useTheme";

export default function App() {
  const { theme, toggleTheme } = useTheme();
  const [selectedId, setSelectedId] = useState(sampleBots[0].id);
  const bot =
    sampleBots.find((candidate) => candidate.id === selectedId) ??
    sampleBots[0];

  return (
    <div
      className="
        flex min-h-screen flex-col bg-background font-sans text-foreground
        lg:h-screen
      "
    >
      <TopBar theme={theme} onToggleTheme={toggleTheme} />
      <main
        className="
          flex flex-1 flex-col
          lg:grid lg:min-h-0 lg:grid-cols-12
        "
      >
        <Roster
          bots={sampleBots}
          selectedId={bot.id}
          onSelect={setSelectedId}
        />
        <Conversation bot={bot} />
        <ScreenPanel bot={bot} />
      </main>
    </div>
  );
}
