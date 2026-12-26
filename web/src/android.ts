/** Set by the Android app before page scripts run, never by a browser. */
export function inAndroidApp(): boolean {
  return document.documentElement.dataset["croffleAndroid"] === "true";
}
