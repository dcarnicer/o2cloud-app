// Speeds typed in Ajustes, in MB/s.

/** What can be typed as a speed in MB/s: digits and one decimal
 * separator (a comma or a point), two decimals at most, five digits
 * before it. Letters and the rest go as they are typed or pasted. */
export function cleanSpeedText(text: string): string {
  let whole = "";
  let decimals: string | null = null;
  for (const character of text) {
    if (character >= "0" && character <= "9") {
      if (decimals === null) {
        if (whole.length < 5) whole += character;
      } else if (decimals.length < 2) decimals += character;
    } else if ((character === "," || character === ".") && decimals === null) {
      decimals = "";
    }
  }
  if (decimals === null) return whole;
  return `${whole || "0"},${decimals}`;
}
