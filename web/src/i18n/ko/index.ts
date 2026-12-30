import type { Catalog } from "../messages";
import ai from "./ai";
import app from "./app";
import bots from "./bots";
import browser from "./browser";
import channels from "./channels";
import chat from "./chat";
import common from "./common";
import composer from "./composer";
import connection from "./connection";
import inbox from "./inbox";
import integrations from "./integrations";
import jobs from "./jobs";
import menu from "./menu";
import nodes from "./nodes";
import notifications from "./notifications";
import pairing from "./pairing";
import people from "./people";
import profile from "./profile";
import roster from "./roster";
import schedules from "./schedules";
import screen from "./screen";
import settings from "./settings";
import shell from "./shell";
import shortcuts from "./shortcuts";
import skills from "./skills";
import ui from "./ui";
import usage from "./usage";
import vault from "./vault";

/** Loaded only for Korean; see ../locale.ts. */
export const ko = {
  ...ai,
  ...app,
  ...bots,
  ...browser,
  ...channels,
  ...chat,
  ...common,
  ...composer,
  ...connection,
  ...inbox,
  ...integrations,
  ...jobs,
  ...menu,
  ...nodes,
  ...notifications,
  ...pairing,
  ...people,
  ...profile,
  ...roster,
  ...schedules,
  ...screen,
  ...settings,
  ...shell,
  ...shortcuts,
  ...skills,
  ...ui,
  ...usage,
  ...vault,
} satisfies Catalog;
