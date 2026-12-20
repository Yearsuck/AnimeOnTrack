/** Pure helper to test whether a user agent represents a mobile platform. */
export function detectMobile(userAgent?: string): boolean {
  if (userAgent != null) {
    return /Android/i.test(userAgent);
  }
  return typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);
}

// Single place to tell whether the app runs on a phone (Tauri Android WebView).
export const isMobile: boolean = detectMobile();

/** Settings cards/controls that only work on desktop (window placement, uninstaller, explorer reveal). */
export function showDesktopOnlySettings(mobile: boolean = isMobile): boolean {
  return !mobile;
}

/** Google Drive sign-in uses a desktop OAuth loopback client: there is none on Android. */
export function driveAvailable(mobile: boolean = isMobile): boolean {
  return !mobile;
}

/** The in-app uninstaller runs the NSIS `uninstall.exe`: only Windows installs have one. */
export function uninstallAvailable(
  userAgent: string = typeof navigator !== "undefined" ? navigator.userAgent : "",
): boolean {
  return /Windows/i.test(userAgent);
}
