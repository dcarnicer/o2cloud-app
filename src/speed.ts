// The speed limits typed in Ajustes, in MB/s (from PR #4).

/** What a speed limit's box keeps of what is typed or pasted in it: the
 * digits and one decimal separator (a point is taken as the comma, as the
 * limits are shown), at most five digits before it and two after. The
 * rest goes as it comes. */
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

/** Where the caret goes in `cleanSpeedText(text)` when it was at `caret`
 * in `text`: after what was kept of what came before it. */
export function cleanSpeedCaret(text: string, caret: number): number {
  return Math.min(cleanSpeedText(text.slice(0, caret)).length, cleanSpeedText(text).length);
}
