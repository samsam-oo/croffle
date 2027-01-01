// RuleTester tests for croffle/settings-structure: headings, the immediate
// parent and children of the Settings containers, and style overrides.
import { test } from "node:test";

import { RuleTester } from "eslint";
import tseslint from "typescript-eslint";

import plugin from "./plugin.js";

const rule = plugin.rules?.["settings-structure"];
if (!rule) {
  throw new Error("croffle/settings-structure missing");
}

const ruleTester = new RuleTester({
  languageOptions: {
    parser: tseslint.parser,
    parserOptions: { ecmaFeatures: { jsx: true } },
  },
});

const IMPORTS = `import { Button, DetailPage, Dialog, DialogContent, SettingsGroup, SettingsPage, SettingsRow, SettingsSection, SettingsSelect, SettingsShell, Switch } from "../../ui";\n`;

/** @param {string} body */
const sample = (body) =>
  `${IMPORTS}export function Sample() {\n  return (\n${body}\n  );\n}\n`;

test("croffle/settings-structure", () => {
  ruleTester.run("settings-structure", rule, {
    valid: [
      {
        name: "a shell is a top-level non-modal surface",
        code: sample(
          `<SettingsShell sections={sections}>{render}</SettingsShell>`,
        ),
      },
      {
        name: "a page built from the containers, with conditionals and select props",
        code: sample(`
<SettingsPage title="Appearance" description="How croffle looks." action={<Button>Reset</Button>}>
  <SettingsSection title="Theme" description={<span>Light or dark.</span>}>
    <SettingsGroup id="theme">
      {rows.map((row) => (
        <SettingsRow
          key={row}
          label={row}
          control={
            <SettingsSelect aria-label="Bot" value={bot} options={bots} onValueChange={choose} disabled={saving} {...selectProps} />
          }
        />
      ))}
      {open ? <SettingsRow label="Dark" control={<Switch label="Dark" checked={dark} onCheckedChange={setDark} />} /> : null}
      {failed && <p role="alert">Could not save.</p>}
    </SettingsGroup>
    <Problem />
  </SettingsSection>
  {loaded ? <SettingsSection title="More"><SettingsGroup>{rest}</SettingsGroup></SettingsSection> : <Loading />}
</SettingsPage>`),
      },
      {
        name: "a section at the root of a component, with a bespoke list in its group",
        code: sample(`
<SettingsSection title="Accounts">
  <SettingsGroup>
    <ul className="flex flex-col">{accounts.map((account) => <li key={account}>{account}</li>)}</ul>
  </SettingsGroup>
</SettingsSection>`),
      },
      {
        name: "rows in list markup inside their group",
        code: sample(`
<SettingsGroup id="devices">
  <ul aria-label="Paired devices" className="contents">
    {devices.map((device) => <li key={device} className="contents"><SettingsRow label={device} control={null} /></li>)}
  </ul>
</SettingsGroup>`),
      },
      {
        name: "sections and bespoke content in a page opened over another one",
        code: sample(`
<DetailPage title="Skill" returnFocus={row} onClose={close}>
  <SettingsSection><SettingsGroup>{rows}</SettingsGroup></SettingsSection>
  <form>{fields}</form>
</DetailPage>`),
      },
      {
        name: "a page beside its confirmation dialog, and pages rendered by SettingsShell",
        code: sample(`
<>
  <SettingsPage title="AI Accounts" description="Sign in.">
    <SettingsSection title="Accounts"><SettingsGroup>{list}</SettingsGroup></SettingsSection>
  </SettingsPage>
  <Dialog open={open}><DialogContent>Confirm</DialogContent></Dialog>
  <SettingsShell sections={sections}>
    {(id) => <SettingsPage title={id} description="Details."><Pages id={id} /></SettingsPage>}
  </SettingsShell>
</>`),
      },
      {
        name: "headings in files without Settings imports (unrelated dialogs)",
        code: `import { Dialog, DialogContent } from "../../ui";
export function Help() {
  return <Dialog><DialogContent><h2>Help</h2><div role="heading">Keys</div></DialogContent></Dialog>;
}`,
      },
      {
        name: "type-only Settings imports do not apply the rule",
        code: `import type { SettingsRowProps } from "../../ui";
export function Card(props: SettingsRowProps) {
  return <h3>{props.id}</h3>;
}`,
      },
    ],
    invalid: [
      {
        name: "a settings shell nested in a dialog",
        code: sample(
          `<Dialog open={open}><SettingsShell sections={sections}>{render}</SettingsShell></Dialog>`,
        ),
        errors: [{ messageId: "surface" }],
      },
      {
        name: "a settings shell nested in a wrapper",
        code: sample(
          `<main><SettingsShell sections={sections}>{render}</SettingsShell></main>`,
        ),
        errors: [{ messageId: "surface" }],
      },
      {
        name: "className on a container",
        code: sample(
          `<SettingsPage className="gap-8" title="t" description="d" />`,
        ),
        errors: [{ messageId: "override" }],
      },
      {
        name: "spread props on a container, also when imported under another name",
        code: `import { SettingsGroup as Group, SettingsRow } from "../../ui";
export const Sample = () => <Group {...props}><SettingsRow {...row} /></Group>;
`,
        errors: [{ messageId: "override" }, { messageId: "override" }],
      },
      {
        name: "a spacing wrapper between page and sections",
        code: sample(`
<SettingsPage title="t" description="d">
  <div className="flex flex-col gap-6">
    <SettingsSection title="s"><SettingsGroup>{rows}</SettingsGroup></SettingsSection>
  </div>
</SettingsPage>`),
        errors: [{ messageId: "domChild" }, { messageId: "parent" }],
      },
      {
        name: "a group directly in a page, behind a conditional",
        code: sample(
          `<SettingsPage title="t" description="d">{open && <SettingsGroup>{rows}</SettingsGroup>}</SettingsPage>`,
        ),
        errors: [{ messageId: "parent" }],
      },
      {
        name: "a row directly in a section",
        code: sample(
          `<SettingsSection title="s">{rows.map((row) => <SettingsRow key={row} label={row} control={null} />)}</SettingsSection>`,
        ),
        errors: [{ messageId: "parent" }],
      },
      {
        name: "a row in a styled wrapper inside its group",
        code: sample(
          `<SettingsGroup><div className="p-4"><SettingsRow label="Theme" control={null} /></div></SettingsGroup>`,
        ),
        errors: [{ messageId: "parent" }],
      },
      {
        name: "a section passed through a prop",
        code: sample(
          `<SettingsPage title="t" description="d" action={<SettingsSection title="s"><SettingsGroup>{rows}</SettingsGroup></SettingsSection>} />`,
        ),
        errors: [{ messageId: "parent" }],
      },
      {
        name: "a page wrapped in a styled container",
        code: sample(
          `<div className="p-4"><SettingsPage title="t" description="d" /></div>`,
        ),
        errors: [{ messageId: "parent" }],
      },
      {
        name: "a page in its own dialog, and SettingsShell inside DialogContent",
        code: sample(`
<>
  <Dialog><DialogContent><SettingsPage title="t" description="d" /></DialogContent></Dialog>
  <Dialog><DialogContent><SettingsShell sections={sections}>{render}</SettingsShell></DialogContent></Dialog>
</>`),
        errors: [{ messageId: "parent" }, { messageId: "surface" }],
      },
      {
        name: "raw text and a paragraph directly in a section",
        code: sample(
          `<SettingsSection title="s">Shown to everyone.<p>Note</p>{"More"}</SettingsSection>`,
        ),
        errors: [
          { messageId: "textChild" },
          { messageId: "domChild" },
          { messageId: "textChild" },
        ],
      },
      {
        name: "raw headings in a settings file",
        code: sample(`
<SettingsSection title="s">
  <SettingsGroup>
    <h3>Custom heading</h3>
    <div role="heading" aria-level={4}>Another</div>
  </SettingsGroup>
</SettingsSection>`),
        errors: [{ messageId: "rawHeading" }, { messageId: "rawHeading" }],
      },
    ],
  });
});
