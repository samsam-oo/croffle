import type { Catalog } from "../messages";
import accounts from "./accounts";
import ai from "./ai";
import app from "./app";
import bots from "./bots";
import browser from "./browser";
import channelRules from "./channelRules";
import channels from "./channels";
import chat from "./chat";
import chatAsking from "./chatAsking";
import chatManage from "./chatManage";
import chatTools from "./chatTools";
import common from "./common";
import composer from "./composer";
import connect from "./connect";
import connection from "./connection";
import inbox from "./inbox";
import integrations from "./integrations";
import jobs from "./jobs";
import mcp from "./mcp";
import menu from "./menu";
import nodes from "./nodes";
import notifications from "./notifications";
import pairing from "./pairing";
import people from "./people";
import policies from "./policies";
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
import work from "./work";

/** Loaded only for Korean; see ../locale.ts. */
export const ko = {
  ...accounts,
  ...ai,
  ...app,
  ...bots,
  ...browser,
  ...channelRules,
  ...channels,
  ...chat,
  ...chatAsking,
  ...chatManage,
  ...chatTools,
  ...common,
  ...composer,
  ...connect,
  ...connection,
  ...inbox,
  ...integrations,
  ...jobs,
  ...mcp,
  ...menu,
  ...nodes,
  ...notifications,
  ...pairing,
  ...people,
  ...policies,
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
  ...work,
} satisfies Catalog;
