/** Made by `croffle:emoji` in vite.config.ts. */
declare module "virtual:emoji" {
  /**
   * The emoji in Unicode's order: the emoji, its group and version, its name
   * and search words in English and in Korean, and its skin tones, light to
   * dark. Words and tones are joined by `|`, and empty without any.
   */
  const rows: readonly (readonly [
    emoji: string,
    group: number,
    version: number,
    en: string,
    enWords: string,
    ko: string,
    koWords: string,
    tones: string,
  ])[];
  export default rows;
}
