// Maidenhead locators (the grid hams use): the centre of a locator as a
// latitude and longitude, and the grid lines for a view. Pure, so node tests it
// (scripts/maidenhead.test.mjs).

export interface LatLon {
  lat: number;
  lon: number;
}

/** A locator of 4, 6 or 8 characters: field A to R, square 0 to 9, subsquare a to x, extended 0 to 9. */
export function validLocator(l: string): boolean {
  return /^[A-Ra-r]{2}[0-9]{2}([A-Xa-x]{2}([0-9]{2})?)?$/.test(l);
}

/** The centre of the locator's square, or null when it is not a locator. */
export function locatorToLatLon(locator: string): LatLon | null {
  const l = locator.trim();
  if (!validLocator(l)) return null;
  const up = l.toUpperCase();
  let lon = (up.charCodeAt(0) - 65) * 20 - 180;
  let lat = (up.charCodeAt(1) - 65) * 10 - 90;
  lon += Number(up[2]) * 2;
  lat += Number(up[3]);
  let w = 2, h = 1;
  if (up.length >= 6) {
    w = 2 / 24;
    h = 1 / 24;
    lon += (up.charCodeAt(4) - 65) * w;
    lat += (up.charCodeAt(5) - 65) * h;
  }
  if (up.length === 8) {
    w /= 10;
    h /= 10;
    lon += Number(up[6]) * w;
    lat += Number(up[7]) * h;
  }
  return { lat: lat + h / 2, lon: lon + w / 2 };
}

/** The 4-character locator that holds a point. */
export function latLonToLocator(lat: number, lon: number): string {
  const x = Math.min(359.999999, Math.max(0, lon + 180));
  const y = Math.min(179.999999, Math.max(0, lat + 90));
  const f = (n: number) => String.fromCharCode(65 + n);
  return f(Math.floor(x / 20)) + f(Math.floor(y / 10)) + Math.floor((x % 20) / 2) + Math.floor(y % 10);
}

export interface GridLine {
  /** Degrees. */
  at: number;
  /** A field boundary (every 20 by 10 degrees) is drawn stronger than a square's. */
  major: boolean;
}

/** The lines to draw between the given bounds: fields always, squares once the view is narrow enough. */
export function gridLines(minLon: number, maxLon: number, minLat: number, maxLat: number): { lon: GridLine[]; lat: GridLine[] } {
  const squares = maxLon - minLon <= 90;
  const lon: GridLine[] = [];
  const lat: GridLine[] = [];
  const stepLon = squares ? 2 : 20;
  const stepLat = squares ? 1 : 10;
  for (let x = Math.ceil((minLon + 180) / stepLon) * stepLon - 180; x <= maxLon; x += stepLon) lon.push({ at: x, major: (x + 180) % 20 === 0 });
  for (let y = Math.ceil((minLat + 90) / stepLat) * stepLat - 90; y <= maxLat; y += stepLat) lat.push({ at: y, major: (y + 90) % 10 === 0 });
  return { lon, lat };
}

/** Field and square labels, drawn at the centre of each cell the view holds. */
export function gridLabels(minLon: number, maxLon: number, minLat: number, maxLat: number): { text: string; lat: number; lon: number }[] {
  const squares = maxLon - minLon <= 90;
  const out: { text: string; lat: number; lon: number }[] = [];
  const w = squares ? 2 : 20, h = squares ? 1 : 10;
  if (squares && maxLon - minLon > 30) return out; // too crowded to read
  for (let x = Math.floor((minLon + 180) / w) * w - 180; x < maxLon; x += w) {
    for (let y = Math.floor((minLat + 90) / h) * h - 90; y < maxLat; y += h) {
      const lon = x + w / 2, lat = y + h / 2;
      if (lon < -180 || lon > 180 || lat < -90 || lat > 90) continue;
      const loc = latLonToLocator(lat, lon);
      out.push({ text: squares ? loc : loc.slice(0, 2), lat, lon });
    }
  }
  return out;
}
