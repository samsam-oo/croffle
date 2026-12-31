import { createContext } from "react";

import type { AskingView } from "./useAsking";

/**
 * The questions and cards of the engine for the chats below, bot chats and
 * those with people alike; null where there is no engine to ask.
 */
export const AskingContext = createContext<AskingView | null>(null);
