import { locale } from "./locale";

const HANGUL_FIRST = 0xac00;
const HANGUL_LAST = 0xd7a3;
/** Hangul syllables per vowel: one without a final consonant, 27 with one. */
const FINALS = 28;

/**
 * `name` for a parameter that a particle follows in Korean, which depends on
 * the last sound: `particle(name, "이", "가")` is "모카가" or "유진이", and in
 * English just `name`. After a letter that is not Hangul both are given, as is
 * usual in writing: "Mocha이(가)".
 */
export function particle(
  name: string,
  afterConsonant: string,
  afterVowel: string,
): string {
  if (locale() !== "ko") {
    return name;
  }
  const last = name.trimEnd().codePointAt(name.trimEnd().length - 1) ?? 0;
  if (last < HANGUL_FIRST || last > HANGUL_LAST) {
    return `${name}${afterConsonant}(${afterVowel})`;
  }
  return (last - HANGUL_FIRST) % FINALS === 0
    ? `${name}${afterVowel}`
    : `${name}${afterConsonant}`;
}
