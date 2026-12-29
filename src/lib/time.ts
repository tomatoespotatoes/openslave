/** Relative time for the "Seen" receipt: Just Now, N Minutes Ago, N Hours Ago, N Days Ago. */
export function relativeTime(seenAt: number, now: number): string {
  const diff = Math.max(0, now - seenAt);
  const minutes = Math.floor(diff / 60_000);
  if (minutes < 1) return "Just Now";
  if (minutes < 60) return `${minutes} ${minutes === 1 ? "Minute" : "Minutes"} Ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} ${hours === 1 ? "Hour" : "Hours"} Ago`;
  const days = Math.floor(hours / 24);
  return `${days} ${days === 1 ? "Day" : "Days"} Ago`;
}

/** 24h clock label shown when the relative time has aged out. */
export function clockTime(ts: number): string {
  const d = new Date(ts);
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
}
