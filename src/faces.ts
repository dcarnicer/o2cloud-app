// People's faces, cut out of their cover as O2's website shows them.

/** Where a face is in its picture, in fractions of it. */
export interface FaceBox {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** The square to show around a face in a picture `width`×`height`, in
 * fractions of it: 2.4 times the face, kept inside the picture. */
export function faceSquare(face: FaceBox, width: number, height: number): FaceBox {
  const side = Math.min(Math.max(face.w * width, face.h * height) * 2.4, width, height);
  const centerX = (face.x + face.w / 2) * width;
  const centerY = (face.y + face.h / 2) * height;
  const left = Math.min(Math.max(centerX - side / 2, 0), width - side);
  const top = Math.min(Math.max(centerY - side / 2, 0), height - side);
  return { x: left / width, y: top / height, w: side / width, h: side / height };
}

/** A URL inside CSS `url("…")`, as it is: only what would end the string
 * is escaped (encodeURI would change a signed link's `%XX` and break it). */
export function cssUrl(url: string): string {
  return `url("${url.replace(/["\\]/g, "\\$&").replace(/[\n\r]/g, "")}")`;
}
