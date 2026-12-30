import type { en } from "./en";

/** A text with `{name}` for each parameter, or one per plural form of `{count}`. */
export type Message = string | Plural;

export type Plural = Readonly<
  Partial<Record<Intl.LDMLPluralRule, string>> & { other: string }
>;

/** The texts of one area in one language; every key starts with its name. */
export type Area<Name extends string> = Readonly<
  Record<`${Name}.${string}`, Message>
>;

type English = typeof en;
export type Key = keyof English;
/** Every key, in a language that may need other plural forms. */
export type Catalog = Readonly<Record<Key, Message>>;

type Texts<M> = M extends string ? M : M[keyof M];
type Names<Text> = Text extends `${string}{${infer Name}}${infer Rest}`
  ? Name | Names<Rest>
  : never;
type ParamNames<K extends Key> = K extends Key
  ? Names<Texts<English[K]>> | (English[K] extends string ? never : "count")
  : never;

/** What `K` takes; `count`, which picks the plural form, is a number. */
type Params<K extends Key, Value> = Readonly<{
  [Name in ParamNames<K>]: Name extends "count" ? number : Value;
}>;

/** The arguments after the key: none for a text without parameters. */
export type Args<K extends Key, Value> = [ParamNames<K>] extends [never]
  ? []
  : [params: Params<K, Value>];

/** The keys of texts without parameters, for tables of keys. */
export type PlainKey = {
  [K in Key]: [ParamNames<K>] extends [never] ? K : never;
}[Key];
