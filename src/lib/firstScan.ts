/**
 * Opens the first of `sites` that works. `open` is told whether another site follows, so a failure
 * that will be retried elsewhere is not reported as the end of the scan.
 */
export async function openFirst<T>(sites: T[], open: (site: T, hasFallback: boolean) => Promise<void>): Promise<boolean> {
  for (const [i, site] of sites.entries()) {
    try {
      await open(site, i < sites.length - 1);
      return true;
    } catch (e) {
      console.error("first scan failed", site, e);
    }
  }
  return false;
}
